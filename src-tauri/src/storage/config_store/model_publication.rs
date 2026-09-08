use super::ConfigStore;
use crate::domain::capability::{ApiCapability, ProbeStatus};
use crate::domain::provider::Protocol;
use rusqlite::{Transaction, params};
use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredProbeResult {
    pub provider_id: String,
    pub capability: ApiCapability,
    pub model_id: Option<String>,
    pub status: ProbeStatus,
    pub verified_at: i64,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredClientModelMapping {
    pub role: String,
    pub model_id: String,
}

impl ConfigStore {
    pub fn save_endpoint_probe(&self, result: &StoredProbeResult) -> rusqlite::Result<()> {
        self.connection.execute(
            "INSERT INTO endpoint_capability_validations (provider_id, capability, status, verified_at, detail)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(provider_id, capability) DO UPDATE SET
                status = excluded.status,
                verified_at = excluded.verified_at,
                detail = excluded.detail",
            params![
                result.provider_id,
                capability_name(result.capability),
                probe_status_name(result.status),
                result.verified_at,
                result.detail,
            ],
        )?;
        Ok(())
    }

    pub fn save_model_probe(&self, result: &StoredProbeResult) -> rusqlite::Result<()> {
        let model_id = result
            .model_id
            .as_deref()
            .ok_or_else(|| rusqlite::Error::InvalidParameterName("model_id".into()))?;
        self.connection.execute(
            "INSERT INTO model_capability_validations (provider_id, capability, model_id, status, verified_at, detail)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(provider_id, capability, model_id) DO UPDATE SET
                status = excluded.status,
                verified_at = excluded.verified_at,
                detail = excluded.detail",
            params![
                result.provider_id,
                capability_name(result.capability),
                model_id,
                probe_status_name(result.status),
                result.verified_at,
                result.detail,
            ],
        )?;
        Ok(())
    }

    pub fn list_endpoint_probes(
        &self,
        provider_id: &str,
    ) -> rusqlite::Result<Vec<StoredProbeResult>> {
        let mut statement = self.connection.prepare(
            "SELECT capability, status, verified_at, detail
             FROM endpoint_capability_validations
             WHERE provider_id = ?1
             ORDER BY capability",
        )?;
        statement
            .query_map(params![provider_id], |row| {
                Ok(StoredProbeResult {
                    provider_id: provider_id.to_string(),
                    capability: parse_capability(&row.get::<_, String>(0)?)?,
                    model_id: None,
                    status: parse_probe_status(&row.get::<_, String>(1)?)?,
                    verified_at: row.get(2)?,
                    detail: row.get(3)?,
                })
            })?
            .collect()
    }

    pub fn list_model_probes(&self, provider_id: &str) -> rusqlite::Result<Vec<StoredProbeResult>> {
        let mut statement = self.connection.prepare(
            "SELECT capability, model_id, status, verified_at, detail
             FROM model_capability_validations
             WHERE provider_id = ?1
             ORDER BY capability, model_id",
        )?;
        statement
            .query_map(params![provider_id], |row| {
                Ok(StoredProbeResult {
                    provider_id: provider_id.to_string(),
                    capability: parse_capability(&row.get::<_, String>(0)?)?,
                    model_id: Some(row.get(1)?),
                    status: parse_probe_status(&row.get::<_, String>(2)?)?,
                    verified_at: row.get(3)?,
                    detail: row.get(4)?,
                })
            })?
            .collect()
    }

    pub fn list_client_publications(&self, client_id: &str) -> rusqlite::Result<Vec<String>> {
        let mut statement = self.connection.prepare(
            "SELECT model_id FROM client_model_publications
             WHERE client_id = ?1
             ORDER BY selected_at, rowid",
        )?;
        statement
            .query_map(params![client_id], |row| row.get(0))?
            .collect()
    }

    pub fn replace_client_publications(
        &self,
        client_id: &str,
        model_ids: &[String],
    ) -> rusqlite::Result<()> {
        let transaction = self.connection.unchecked_transaction()?;
        replace_client_publications_in_transaction(&transaction, client_id, model_ids)?;
        transaction.commit()
    }

    pub fn list_client_model_mappings(
        &self,
        client_id: &str,
    ) -> rusqlite::Result<Vec<StoredClientModelMapping>> {
        let mut statement = self.connection.prepare(
            "SELECT role, model_id FROM client_claude_model_mappings
             WHERE client_id = ?1
             ORDER BY selected_at, rowid",
        )?;
        statement
            .query_map(params![client_id], |row| {
                Ok(StoredClientModelMapping {
                    role: row.get(0)?,
                    model_id: row.get(1)?,
                })
            })?
            .collect()
    }

    pub fn replace_client_model_mappings(
        &self,
        client_id: &str,
        mappings: &[StoredClientModelMapping],
    ) -> rusqlite::Result<()> {
        let transaction = self.connection.unchecked_transaction()?;
        transaction.execute(
            "DELETE FROM client_claude_model_mappings WHERE client_id = ?1",
            params![client_id],
        )?;
        let selected_at = unix_timestamp()?;
        for mapping in mappings {
            if mapping.model_id.is_empty() {
                continue;
            }
            transaction.execute(
                "INSERT INTO client_claude_model_mappings (client_id, role, model_id, selected_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(client_id, role) DO UPDATE SET
                    model_id = excluded.model_id,
                    selected_at = excluded.selected_at",
                params![client_id, mapping.role, mapping.model_id, selected_at],
            )?;
        }
        transaction.commit()
    }

    pub fn client_default_model_role(&self, client_id: &str) -> rusqlite::Result<Option<String>> {
        self.connection
            .query_row(
                "SELECT role FROM client_claude_default_roles WHERE client_id = ?1",
                params![client_id],
                |row| row.get(0),
            )
            .or_else(|error| match error {
                rusqlite::Error::QueryReturnedNoRows => Ok(None),
                other => Err(other),
            })
    }

    pub fn set_client_default_model_role(
        &self,
        client_id: &str,
        role: &str,
    ) -> rusqlite::Result<()> {
        self.connection.execute(
            "INSERT INTO client_claude_default_roles (client_id, role)
             VALUES (?1, ?2)
             ON CONFLICT(client_id) DO UPDATE SET role = excluded.role",
            params![client_id, role],
        )?;
        Ok(())
    }

    pub fn client_publications_migrated(&self, client_id: &str) -> rusqlite::Result<bool> {
        self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM client_publication_states WHERE client_id = ?1)",
            params![client_id],
            |row| row.get(0),
        )
    }

    pub fn mark_client_publications_migrated(&self, client_id: &str) -> rusqlite::Result<()> {
        let migrated_at = unix_timestamp()?;
        self.connection.execute(
            "INSERT INTO client_publication_states (client_id, migrated_at, config_updated_at)
             VALUES (?1, ?2, NULL)
             ON CONFLICT(client_id) DO NOTHING",
            params![client_id, migrated_at],
        )?;
        Ok(())
    }

    pub fn client_config_updated_at(&self, client_id: &str) -> rusqlite::Result<Option<i64>> {
        self.connection
            .query_row(
                "SELECT config_updated_at FROM client_publication_states WHERE client_id = ?1",
                params![client_id],
                |row| row.get(0),
            )
            .or_else(|error| match error {
                rusqlite::Error::QueryReturnedNoRows => Ok(None),
                other => Err(other),
            })
    }

    pub fn set_client_config_updated_at(
        &self,
        client_id: &str,
        updated_at: Option<i64>,
    ) -> rusqlite::Result<()> {
        let migrated_at = unix_timestamp()?;
        self.connection.execute(
            "INSERT INTO client_publication_states (client_id, migrated_at, config_updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(client_id) DO UPDATE SET config_updated_at = excluded.config_updated_at",
            params![client_id, migrated_at, updated_at],
        )?;
        Ok(())
    }

    pub fn invalidate_provider_probes(
        &self,
        provider_id: &str,
        protocols: &[Protocol],
    ) -> rusqlite::Result<()> {
        let transaction = self.connection.unchecked_transaction()?;
        for protocol in protocols {
            for capability in capabilities_for_protocol(*protocol) {
                transaction.execute(
                    "DELETE FROM endpoint_capability_validations WHERE provider_id = ?1 AND capability = ?2",
                    params![provider_id, capability_name(*capability)],
                )?;
                transaction.execute(
                    "DELETE FROM model_capability_validations WHERE provider_id = ?1 AND capability = ?2",
                    params![provider_id, capability_name(*capability)],
                )?;
            }
        }
        transaction.commit()
    }
}

pub(super) fn replace_client_publications_in_transaction(
    transaction: &Transaction<'_>,
    client_id: &str,
    model_ids: &[String],
) -> rusqlite::Result<()> {
    let selected_at = unix_timestamp()?;
    transaction.execute(
        "DELETE FROM client_model_publications WHERE client_id = ?1",
        params![client_id],
    )?;
    let mut inserted = HashSet::new();
    for model_id in model_ids {
        if model_id.is_empty() || !inserted.insert(model_id.as_str()) {
            continue;
        }
        transaction.execute(
            "INSERT INTO client_model_publications (client_id, model_id, selected_at)
             VALUES (?1, ?2, ?3)",
            params![client_id, model_id, selected_at],
        )?;
    }
    Ok(())
}

fn unix_timestamp() -> rusqlite::Result<i64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .map_err(|_| rusqlite::Error::InvalidQuery)
}

fn capabilities_for_protocol(protocol: Protocol) -> &'static [ApiCapability] {
    match protocol {
        Protocol::OpenAi => &[
            ApiCapability::OpenAiResponses,
            ApiCapability::OpenAiChatCompletions,
        ],
        Protocol::Anthropic => &[ApiCapability::AnthropicMessages],
    }
}

fn capability_name(capability: ApiCapability) -> &'static str {
    match capability {
        ApiCapability::OpenAiResponses => "openai_responses",
        ApiCapability::OpenAiChatCompletions => "openai_chat_completions",
        ApiCapability::OpenAiImageGeneration => "openai_image_generation",
        ApiCapability::AnthropicMessages => "anthropic_messages",
    }
}

fn parse_capability(value: &str) -> rusqlite::Result<ApiCapability> {
    match value {
        "openai_responses" => Ok(ApiCapability::OpenAiResponses),
        "openai_chat_completions" => Ok(ApiCapability::OpenAiChatCompletions),
        "openai_image_generation" => Ok(ApiCapability::OpenAiImageGeneration),
        "anthropic_messages" => Ok(ApiCapability::AnthropicMessages),
        _ => Err(rusqlite::Error::InvalidQuery),
    }
}

fn probe_status_name(status: ProbeStatus) -> &'static str {
    match status {
        ProbeStatus::Success => "success",
        ProbeStatus::NetworkFailure => "network_failure",
        ProbeStatus::AuthenticationFailure => "authentication_failure",
        ProbeStatus::PathUnsupported => "path_unsupported",
        ProbeStatus::ModelUnavailable => "model_unavailable",
        ProbeStatus::RateLimited => "rate_limited",
        ProbeStatus::UpstreamFailure => "upstream_failure",
    }
}

fn parse_probe_status(value: &str) -> rusqlite::Result<ProbeStatus> {
    match value {
        "success" => Ok(ProbeStatus::Success),
        "network_failure" => Ok(ProbeStatus::NetworkFailure),
        "authentication_failure" => Ok(ProbeStatus::AuthenticationFailure),
        "path_unsupported" => Ok(ProbeStatus::PathUnsupported),
        "model_unavailable" => Ok(ProbeStatus::ModelUnavailable),
        "rate_limited" => Ok(ProbeStatus::RateLimited),
        "upstream_failure" => Ok(ProbeStatus::UpstreamFailure),
        _ => Err(rusqlite::Error::InvalidQuery),
    }
}

#[cfg(test)]
mod tests {
    use super::{StoredClientModelMapping, StoredProbeResult};
    use crate::domain::capability::{ApiCapability, ProbeStatus};
    use crate::domain::provider::{
        ModelSource, Protocol, ProviderDraft, ProviderEndpointDraft, ProviderModelDraft,
    };
    use crate::storage::config_store::ConfigStore;

    fn provider_draft() -> ProviderDraft {
        ProviderDraft {
            name: "Probe Provider".into(),
            website_url: String::new(),
            base_url: String::new(),
            full_url: false,
            use_system_proxy: false,
            endpoints: vec![ProviderEndpointDraft {
                protocol: Protocol::OpenAi,
                base_url: "https://api.example.com/v1".into(),
                priority: 1,
                enabled: true,
            }],
            models: vec![ProviderModelDraft {
                protocol: Protocol::OpenAi,
                id: "gpt-x".into(),
                source: ModelSource::Discovered,
            }],
        }
    }

    fn probe(model_id: Option<&str>) -> StoredProbeResult {
        StoredProbeResult {
            provider_id: "provider-1".into(),
            capability: ApiCapability::OpenAiResponses,
            model_id: model_id.map(str::to_string),
            status: ProbeStatus::Success,
            verified_at: 1_786_864_000,
            detail: Some("能力验证成功".into()),
        }
    }

    #[test]
    fn preserves_case_sensitive_client_publications() {
        let store = ConfigStore::open_in_memory().unwrap();
        store
            .replace_client_publications("codex", &["gpt-X".into(), "gpt-x".into()])
            .unwrap();
        assert_eq!(
            store.list_client_publications("codex").unwrap(),
            vec!["gpt-X", "gpt-x"]
        );

        store
            .replace_client_publications("codex", &["gpt-x".into()])
            .unwrap();
        assert_eq!(
            store.list_client_publications("codex").unwrap(),
            vec!["gpt-x"]
        );
    }

    #[test]
    fn invalidating_provider_probes_preserves_client_publications() {
        let store = ConfigStore::open_in_memory().unwrap();
        store
            .save_provider("provider-1", &provider_draft())
            .unwrap();
        store.save_endpoint_probe(&probe(None)).unwrap();
        store.save_model_probe(&probe(Some("gpt-x"))).unwrap();
        store
            .replace_client_publications("codex", &["gpt-x".into()])
            .unwrap();

        store
            .invalidate_provider_probes("provider-1", &[Protocol::OpenAi])
            .unwrap();

        assert!(store.list_endpoint_probes("provider-1").unwrap().is_empty());
        assert!(store.list_model_probes("provider-1").unwrap().is_empty());
        assert_eq!(
            store.list_client_publications("codex").unwrap(),
            vec!["gpt-x"]
        );
    }

    #[test]
    fn deleting_provider_cascades_to_probe_results_only() {
        let store = ConfigStore::open_in_memory().unwrap();
        store
            .save_provider("provider-1", &provider_draft())
            .unwrap();
        store.save_endpoint_probe(&probe(None)).unwrap();
        store.save_model_probe(&probe(Some("gpt-x"))).unwrap();
        store
            .replace_client_publications("codex", &["gpt-x".into()])
            .unwrap();

        assert!(store.delete_provider("provider-1").unwrap());

        assert!(store.list_endpoint_probes("provider-1").unwrap().is_empty());
        assert!(store.list_model_probes("provider-1").unwrap().is_empty());
        assert_eq!(
            store.list_client_publications("codex").unwrap(),
            vec!["gpt-x"]
        );
    }

    #[test]
    fn deleting_provider_cascades_provider_data_and_replaces_publications_atomically() {
        let store = ConfigStore::open_in_memory().unwrap();
        store
            .save_provider("provider-1", &provider_draft())
            .unwrap();
        store.save_endpoint_probe(&probe(None)).unwrap();
        store.save_model_probe(&probe(Some("gpt-x"))).unwrap();
        store
            .replace_client_publications("codex", &["gpt-x".into()])
            .unwrap();
        store
            .replace_client_publications("opencode", &["Shared-ID".into(), "gpt-x".into()])
            .unwrap();
        let updated = vec![
            ("codex".to_string(), Vec::new()),
            ("opencode".to_string(), vec!["Shared-ID".to_string()]),
        ];

        assert!(
            store
                .delete_provider_and_replace_publications("provider-1", &updated)
                .unwrap()
        );

        assert!(store.get_provider("provider-1").unwrap().is_none());
        assert!(store.list_endpoint_probes("provider-1").unwrap().is_empty());
        assert!(store.list_model_probes("provider-1").unwrap().is_empty());
        assert!(store.list_client_publications("codex").unwrap().is_empty());
        assert_eq!(
            store.list_client_publications("opencode").unwrap(),
            vec!["Shared-ID"]
        );
    }

    #[test]
    fn missing_provider_does_not_replace_client_publications() {
        let store = ConfigStore::open_in_memory().unwrap();
        store
            .save_provider("provider-1", &provider_draft())
            .unwrap();
        store
            .replace_client_publications("codex", &["keep-me".into()])
            .unwrap();
        let updated = vec![("codex".to_string(), Vec::new())];

        assert!(
            !store
                .delete_provider_and_replace_publications("missing", &updated)
                .unwrap()
        );

        assert!(store.get_provider("provider-1").unwrap().is_some());
        assert_eq!(
            store.list_client_publications("codex").unwrap(),
            vec!["keep-me"]
        );
    }

    #[test]
    fn client_publication_state_distinguishes_unmigrated_from_intentionally_empty() {
        let store = ConfigStore::open_in_memory().unwrap();
        assert!(!store.client_publications_migrated("codex").unwrap());
        assert_eq!(store.client_config_updated_at("codex").unwrap(), None);

        store.mark_client_publications_migrated("codex").unwrap();
        store
            .set_client_config_updated_at("codex", Some(1_786_864_000))
            .unwrap();

        assert!(store.client_publications_migrated("codex").unwrap());
        assert_eq!(
            store.client_config_updated_at("codex").unwrap(),
            Some(1_786_864_000)
        );

        store.replace_client_publications("codex", &[]).unwrap();
        assert!(store.client_publications_migrated("codex").unwrap());
    }

    #[test]
    fn replaces_claude_role_mappings_and_default_role() {
        let store = ConfigStore::open_in_memory().unwrap();
        let mappings = vec![
            StoredClientModelMapping {
                role: "sonnet".into(),
                model_id: "sonnet-custom".into(),
            },
            StoredClientModelMapping {
                role: "haiku".into(),
                model_id: "haiku-custom".into(),
            },
        ];

        store
            .replace_client_model_mappings("claude", &mappings)
            .unwrap();
        store
            .set_client_default_model_role("claude", "sonnet")
            .unwrap();

        assert_eq!(
            store.list_client_model_mappings("claude").unwrap(),
            mappings
        );
        assert_eq!(
            store.client_default_model_role("claude").unwrap(),
            Some("sonnet".into())
        );

        store
            .replace_client_model_mappings(
                "claude",
                &[StoredClientModelMapping {
                    role: "opus".into(),
                    model_id: "opus-custom".into(),
                }],
            )
            .unwrap();
        store
            .set_client_default_model_role("claude", "opus")
            .unwrap();

        assert_eq!(
            store
                .list_client_model_mappings("claude")
                .unwrap()
                .iter()
                .map(|mapping| mapping.role.as_str())
                .collect::<Vec<_>>(),
            vec!["opus"]
        );
        assert_eq!(
            store.client_default_model_role("claude").unwrap(),
            Some("opus".into())
        );
    }
}
