use crate::commands::clients::{
    ClientConfigLocations, ManagedClientConfigBatch, plan_provider_publication_cleanup,
    prepare_managed_client_config_batch,
};
use crate::storage::config_store::ConfigStore;
use crate::storage::credential_store::CredentialStore;

pub(crate) fn delete_provider_cascade<Reload>(
    provider_id: &str,
    store: &ConfigStore,
    credentials: &dyn CredentialStore,
    locations: &ClientConfigLocations,
    reload_runtime: Reload,
) -> Result<(), String>
where
    Reload: FnOnce(&ConfigStore),
{
    delete_provider_cascade_with_commit(
        provider_id,
        store,
        credentials,
        locations,
        |store, provider_id, publications| {
            store
                .delete_provider_and_replace_publications(provider_id, publications)
                .map_err(|error| error.to_string())
        },
        reload_runtime,
    )
}

fn delete_provider_cascade_with_commit<Commit, Reload>(
    provider_id: &str,
    store: &ConfigStore,
    credentials: &dyn CredentialStore,
    locations: &ClientConfigLocations,
    commit: Commit,
    reload_runtime: Reload,
) -> Result<(), String>
where
    Commit: FnOnce(&ConfigStore, &str, &[(String, Vec<String>)]) -> Result<bool, String>,
    Reload: FnOnce(&ConfigStore),
{
    let deleted_provider = store
        .get_provider(provider_id)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "供应商不存在或已删除".to_string())?;
    let previous_credential = credentials
        .get(provider_id)
        .map_err(|error| format!("读取供应商凭据失败: {error}"))?;
    let cleanup = plan_provider_publication_cleanup(store, &deleted_provider)?;
    let publications = cleanup
        .iter()
        .map(|item| (item.client_id.clone(), item.retained_model_ids.clone()))
        .collect::<Vec<_>>();
    let mut config_batch = prepare_managed_client_config_batch(&cleanup, locations)?;

    config_batch.apply()?;
    if let Err(error) = credentials.delete(provider_id) {
        let primary_error = format!("删除供应商凭据失败: {error}");
        return Err(restore_client_files(primary_error, &mut config_batch));
    }

    let commit_result = commit(store, provider_id, &publications);
    match commit_result {
        Ok(true) => {
            reload_runtime(store);
            Ok(())
        }
        Ok(false) => Err(restore_after_commit_failure(
            "供应商不存在或已删除".to_string(),
            provider_id,
            previous_credential.as_deref(),
            credentials,
            &mut config_batch,
        )),
        Err(error) => Err(restore_after_commit_failure(
            error,
            provider_id,
            previous_credential.as_deref(),
            credentials,
            &mut config_batch,
        )),
    }
}

fn restore_after_commit_failure(
    primary_error: String,
    provider_id: &str,
    previous_credential: Option<&str>,
    credentials: &dyn CredentialStore,
    config_batch: &mut ManagedClientConfigBatch,
) -> String {
    let mut error = primary_error;
    if let Some(previous_credential) = previous_credential {
        if let Err(restore_error) = credentials.put(provider_id, previous_credential) {
            error.push_str(&format!("；恢复供应商凭据失败: {restore_error}"));
        }
    }
    restore_client_files(error, config_batch)
}

fn restore_client_files(
    mut primary_error: String,
    config_batch: &mut ManagedClientConfigBatch,
) -> String {
    if let Err(restore_error) = config_batch.restore() {
        primary_error.push_str(&format!("；{restore_error}"));
    }
    primary_error
}

#[cfg(test)]
mod tests {
    use super::{delete_provider_cascade, delete_provider_cascade_with_commit};
    use crate::commands::clients::ClientConfigLocations;
    use crate::domain::capability::{ApiCapability, ProbeStatus};
    use crate::domain::provider::{
        ModelSource, Protocol, ProviderDraft, ProviderEndpointDraft, ProviderModelDraft,
    };
    use crate::storage::config_store::{ConfigStore, StoredProbeResult};
    use crate::storage::credential_store::{
        CredentialError, CredentialStore, MemoryCredentialStore,
    };
    use std::cell::Cell;

    fn provider(name: &str, models: &[&str]) -> ProviderDraft {
        ProviderDraft {
            name: name.into(),
            website_url: String::new(),
            base_url: String::new(),
            full_url: false,
            use_system_proxy: false,
            endpoints: vec![ProviderEndpointDraft {
                protocol: Protocol::OpenAi,
                base_url: format!("https://{}.example.com/v1", name.to_lowercase()),
                priority: 1,
                enabled: true,
            }],
            models: models
                .iter()
                .map(|model_id| ProviderModelDraft {
                    protocol: Protocol::OpenAi,
                    id: (*model_id).into(),
                    source: ModelSource::Discovered,
                })
                .collect(),
        }
    }

    fn verify_model(
        store: &ConfigStore,
        provider_id: &str,
        capability: ApiCapability,
        model_id: &str,
    ) {
        store
            .save_endpoint_probe(&StoredProbeResult {
                provider_id: provider_id.into(),
                capability,
                model_id: None,
                status: ProbeStatus::Success,
                verified_at: 1,
                detail: None,
            })
            .unwrap();
        store
            .save_model_probe(&StoredProbeResult {
                provider_id: provider_id.into(),
                capability,
                model_id: Some(model_id.into()),
                status: ProbeStatus::Success,
                verified_at: 1,
                detail: None,
            })
            .unwrap();
    }

    fn seed_store() -> ConfigStore {
        let store = ConfigStore::open_in_memory().unwrap();
        store
            .save_provider(
                "provider-a",
                &provider("Provider-A", &["Shared-ID", "Only-A"]),
            )
            .unwrap();
        store
            .save_provider("provider-b", &provider("Provider-B", &["Shared-ID"]))
            .unwrap();
        for capability in [
            ApiCapability::OpenAiResponses,
            ApiCapability::OpenAiChatCompletions,
        ] {
            verify_model(&store, "provider-a", capability, "Shared-ID");
            verify_model(&store, "provider-a", capability, "Only-A");
        }
        verify_model(
            &store,
            "provider-b",
            ApiCapability::OpenAiChatCompletions,
            "Shared-ID",
        );
        let openai_models = vec!["Shared-ID".to_string(), "Only-A".to_string()];
        store
            .replace_client_publications("codex", &openai_models)
            .unwrap();
        store
            .replace_client_publications("opencode", &openai_models)
            .unwrap();
        store
            .replace_client_publications("claude", &["Claude-Keep".into()])
            .unwrap();
        store
    }

    fn managed_client_files(
        directory: &tempfile::TempDir,
    ) -> (ClientConfigLocations, std::path::PathBuf, Vec<u8>) {
        let codex_path = directory.path().join("codex/config.toml");
        let claude_path = directory.path().join("claude/settings.json");
        let opencode_path = directory.path().join("opencode/opencode.json");
        for path in [&codex_path, &claude_path, &opencode_path] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        }
        let catalog_path = crate::clients::codex::localgate_catalog_path(&codex_path).unwrap();
        let codex_config = format!(
            "model = \"Shared-ID\"\nmodel_provider = \"localgate\"\nmodel_catalog_json = {:?}\n[model_providers.localgate]\nbase_url = \"http://127.0.0.1:8317/v1\"\n",
            catalog_path.to_string_lossy(),
        );
        std::fs::write(&codex_path, codex_config).unwrap();
        std::fs::write(
            &catalog_path,
            br#"{"models":[{"slug":"Shared-ID"},{"slug":"Only-A"}]}"#,
        )
        .unwrap();
        let claude_before = br#"{"env":{"ANTHROPIC_BASE_URL":"http://127.0.0.1:8318","ANTHROPIC_MODEL":"Claude-Keep"}}"#.to_vec();
        std::fs::write(&claude_path, &claude_before).unwrap();
        std::fs::write(
            &opencode_path,
            br#"{"provider":{"localgate":{"options":{"baseURL":"http://127.0.0.1:8317/v1"},"models":{"Shared-ID":{},"Only-A":{}}}}}"#,
        )
        .unwrap();
        (
            ClientConfigLocations {
                codex: codex_path,
                claude: claude_path.clone(),
                claude_desktop: claude_path,
                opencode: opencode_path,
            },
            catalog_path,
            claude_before,
        )
    }

    fn snapshot_files(
        locations: &ClientConfigLocations,
        catalog_path: &std::path::Path,
    ) -> Vec<(std::path::PathBuf, Vec<u8>)> {
        [
            locations.codex.clone(),
            catalog_path.to_path_buf(),
            locations.claude.clone(),
            locations.opencode.clone(),
        ]
        .into_iter()
        .map(|path| {
            let contents = std::fs::read(&path).unwrap();
            (path, contents)
        })
        .collect()
    }

    fn assert_files_equal(snapshot: &[(std::path::PathBuf, Vec<u8>)]) {
        for (path, expected) in snapshot {
            assert_eq!(&std::fs::read(path).unwrap(), expected);
        }
    }

    #[test]
    fn cascade_delete_prunes_last_sources_updates_managed_clients_and_reloads_once() {
        let store = seed_store();
        let directory = tempfile::tempdir().unwrap();
        let (locations, catalog_path, claude_before) = managed_client_files(&directory);
        let credentials = MemoryCredentialStore::default();
        credentials.put("provider-a", "secret-a").unwrap();
        credentials.put("provider-b", "secret-b").unwrap();
        let reload_count = Cell::new(0);

        delete_provider_cascade("provider-a", &store, &credentials, &locations, |_| {
            reload_count.set(reload_count.get() + 1)
        })
        .unwrap();

        assert!(store.get_provider("provider-a").unwrap().is_none());
        assert_eq!(credentials.get("provider-a").unwrap(), None);
        assert!(store.list_client_publications("codex").unwrap().is_empty());
        assert_eq!(
            store.list_client_publications("opencode").unwrap(),
            vec!["Shared-ID"]
        );
        assert_eq!(
            store.list_client_publications("claude").unwrap(),
            vec!["Claude-Keep"]
        );
        let codex_catalog: serde_json::Value =
            serde_json::from_slice(&std::fs::read(catalog_path).unwrap()).unwrap();
        assert_eq!(codex_catalog["models"], serde_json::json!([]));
        let opencode: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&locations.opencode).unwrap()).unwrap();
        assert!(
            opencode
                .pointer("/provider/localgate/models/Shared-ID")
                .is_some()
        );
        assert!(
            opencode
                .pointer("/provider/localgate/models/Only-A")
                .is_none()
        );
        assert_eq!(std::fs::read(&locations.claude).unwrap(), claude_before);
        assert_eq!(reload_count.get(), 1);
    }

    struct FailingDeleteCredentialStore {
        current: MemoryCredentialStore,
    }

    impl CredentialStore for FailingDeleteCredentialStore {
        fn put(&self, provider_id: &str, secret: &str) -> Result<(), CredentialError> {
            self.current.put(provider_id, secret)
        }

        fn get(&self, provider_id: &str) -> Result<Option<String>, CredentialError> {
            self.current.get(provider_id)
        }

        fn delete(&self, _provider_id: &str) -> Result<(), CredentialError> {
            Err(CredentialError::Unavailable)
        }
    }

    #[test]
    fn credential_failure_restores_all_client_files_and_keeps_database() {
        let store = seed_store();
        let directory = tempfile::tempdir().unwrap();
        let (locations, catalog_path, _) = managed_client_files(&directory);
        let files_before = snapshot_files(&locations, &catalog_path);
        let current = MemoryCredentialStore::default();
        current.put("provider-a", "secret-a").unwrap();
        let credentials = FailingDeleteCredentialStore { current };
        let reload_count = Cell::new(0);

        let error = delete_provider_cascade("provider-a", &store, &credentials, &locations, |_| {
            reload_count.set(reload_count.get() + 1)
        })
        .unwrap_err();

        assert!(error.contains("凭据"));
        assert!(!error.contains("secret-a"));
        assert!(store.get_provider("provider-a").unwrap().is_some());
        assert_eq!(
            store.list_client_publications("codex").unwrap(),
            vec!["Shared-ID", "Only-A"]
        );
        assert_eq!(
            credentials.get("provider-a").unwrap().as_deref(),
            Some("secret-a")
        );
        assert_files_equal(&files_before);
        assert_eq!(reload_count.get(), 0);
    }

    #[test]
    fn database_failure_restores_credential_and_all_client_files() {
        let store = seed_store();
        let directory = tempfile::tempdir().unwrap();
        let (locations, catalog_path, _) = managed_client_files(&directory);
        let files_before = snapshot_files(&locations, &catalog_path);
        let credentials = MemoryCredentialStore::default();
        credentials.put("provider-a", "secret-a").unwrap();
        let reload_count = Cell::new(0);

        let error = delete_provider_cascade_with_commit(
            "provider-a",
            &store,
            &credentials,
            &locations,
            |_, _, _| Err("数据库写入失败".to_string()),
            |_| reload_count.set(reload_count.get() + 1),
        )
        .unwrap_err();

        assert!(error.contains("数据库写入失败"));
        assert!(!error.contains("secret-a"));
        assert!(store.get_provider("provider-a").unwrap().is_some());
        assert_eq!(
            store.list_client_publications("opencode").unwrap(),
            vec!["Shared-ID", "Only-A"]
        );
        assert_eq!(
            credentials.get("provider-a").unwrap().as_deref(),
            Some("secret-a")
        );
        assert_files_equal(&files_before);
        assert_eq!(reload_count.get(), 0);
    }
}
