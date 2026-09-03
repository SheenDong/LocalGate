use crate::clients::{ClientStatus, TakeoverPlan, backup, claude, claude_desktop, codex, opencode};
use crate::commands::providers::{CredentialRegistry, ProviderRegistry};
use crate::domain::capability::{ApiCapability, ProbeStatus};
use crate::domain::provider_address::effective_address;
use crate::network::client::{OutboundHttpClient, ProxyPolicy};
use crate::provider_probe::{CapabilityProbeResult, probe_capability};
use crate::router::runtime::RouterRuntimeState;
use crate::storage::config_store::{
    ConfigStore, StoredClientModelMapping, StoredProbeResult, StoredProvider,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::State;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientView {
    pub id: String,
    pub name: String,
    pub installed: bool,
    pub managed: bool,
    pub partial: bool,
    pub path: String,
    pub protocol: String,
    pub error: Option<String>,
    pub published_model_count: usize,
    pub mapping_model_count: usize,
    pub unavailable_model_count: usize,
    pub config_updated_at: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientModelState {
    Ready,
    PendingVerification,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientModelCandidate {
    pub exact_model_id: String,
    pub source_provider_count: usize,
    pub source_provider_names: Vec<String>,
    pub available_provider_count: usize,
    pub available_provider_names: Vec<String>,
    pub selected: bool,
    pub state: ClientModelState,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ClientPublicationCleanup {
    pub client_id: String,
    pub previous_model_ids: Vec<String>,
    pub retained_model_ids: Vec<String>,
}

pub const CLAUDE_MODEL_ROLES: [&str; 4] = ["fable", "opus", "sonnet", "haiku"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientModelMappingView {
    pub role: String,
    pub model_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientModelMappingSnapshot {
    pub default_role: String,
    pub mappings: Vec<ClientModelMappingView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientModelMappingInput {
    pub role: String,
    pub model_id: String,
}

#[derive(Debug, Clone)]
pub(crate) struct ClientConfigLocations {
    pub codex: PathBuf,
    pub claude: PathBuf,
    pub claude_desktop: PathBuf,
    pub opencode: PathBuf,
}

impl ClientConfigLocations {
    pub(crate) fn system() -> Self {
        Self {
            codex: absolute_path(".codex/config.toml"),
            claude: absolute_path(".claude/settings.json"),
            claude_desktop: claude_desktop_config_path()
                .unwrap_or_else(|| absolute_path(".claude/claude_desktop_config.json")),
            opencode: absolute_path(".config/opencode/opencode.json"),
        }
    }

    fn get(&self, client_id: &str) -> Result<&Path, String> {
        match client_id {
            "codex" => Ok(&self.codex),
            "claude" => Ok(&self.claude),
            "claude_desktop" => Ok(&self.claude_desktop),
            "opencode" => Ok(&self.opencode),
            _ => Err("unsupported client".to_string()),
        }
    }
}

#[derive(Debug)]
pub(crate) struct ManagedClientConfigBatch {
    updates: Vec<ManagedClientConfigUpdate>,
}

#[derive(Debug)]
struct ManagedClientConfigUpdate {
    client_id: String,
    primary_path: PathBuf,
    primary_before: Vec<u8>,
    primary_after: Vec<u8>,
    resource: Option<ManagedResourceUpdate>,
    applied: bool,
}

#[derive(Debug)]
struct ManagedResourceUpdate {
    path: PathBuf,
    before: Option<Vec<u8>>,
    after: Vec<u8>,
}

impl ManagedClientConfigBatch {
    pub(crate) fn apply(&mut self) -> Result<(), String> {
        for index in 0..self.updates.len() {
            let result = apply_managed_client_config_update(&self.updates[index]);
            if let Err(error) = result {
                let client_id = self.updates[index].client_id.clone();
                let primary_error = format!("更新 {client_id} 配置失败: {error}");
                return match self.restore() {
                    Ok(()) => Err(primary_error),
                    Err(restore_error) => Err(format!("{primary_error}；{restore_error}")),
                };
            }
            self.updates[index].applied = true;
        }
        Ok(())
    }

    pub(crate) fn restore(&mut self) -> Result<(), String> {
        let mut restore_errors = Vec::new();
        for update in self
            .updates
            .iter_mut()
            .rev()
            .filter(|update| update.applied)
        {
            let result = match &update.resource {
                Some(resource) => backup::restore_managed_with_resource(
                    &update.primary_path,
                    &update.primary_before,
                    &resource.path,
                    resource.before.as_deref(),
                ),
                None => backup::replace_managed(&update.primary_path, &update.primary_before),
            };
            match result {
                Ok(()) => update.applied = false,
                Err(error) => {
                    restore_errors.push(format!("恢复 {} 配置失败: {error}", update.client_id))
                }
            }
        }
        if restore_errors.is_empty() {
            Ok(())
        } else {
            Err(restore_errors.join("；"))
        }
    }
}

#[derive(Default)]
struct CandidateAccumulator {
    source_provider_count: usize,
    source_provider_names: Vec<String>,
    available_provider_count: usize,
    available_provider_names: Vec<String>,
    missing_capability_validation: bool,
    failed_capability_validation: bool,
    disabled_source: bool,
}

struct ReconciledPublications {
    published: Vec<String>,
    failed: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveClientModelsResult {
    pub client_id: String,
    pub published_model_ids: Vec<String>,
    pub failed_model_ids: Vec<String>,
    pub config_updated_at: Option<i64>,
}

#[derive(Debug, Clone)]
struct ClientModelProbeJob {
    provider_id: String,
    base_url: String,
    full_url: bool,
    proxy_policy: ProxyPolicy,
    api_key: String,
    capability: ApiCapability,
    model_id: String,
}

#[derive(Debug, Clone, Copy)]
struct ClientDefinition {
    id: &'static str,
    name: &'static str,
    path: &'static str,
    protocol: &'static str,
}

fn definitions() -> [ClientDefinition; 4] {
    [
        ClientDefinition {
            id: "codex",
            name: "Codex",
            path: ".codex/config.toml",
            protocol: "OpenAI 协议",
        },
        ClientDefinition {
            id: "claude",
            name: "Claude CLI",
            path: ".claude/settings.json",
            protocol: "Anthropic 协议",
        },
        ClientDefinition {
            id: "claude_desktop",
            name: "Claude Desktop",
            path: ".claude/claude_desktop_config.json",
            protocol: "Anthropic 协议",
        },
        ClientDefinition {
            id: "opencode",
            name: "OpenCode",
            path: ".config/opencode/opencode.json",
            protocol: "OpenAI 协议",
        },
    ]
}

fn absolute_path(relative: &str) -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("~"))
        .join(relative)
}

fn definition_path(definition: &ClientDefinition) -> PathBuf {
    if definition.id == "claude_desktop" {
        claude_desktop_config_path().unwrap_or_else(|| absolute_path(definition.path))
    } else {
        absolute_path(definition.path)
    }
}

fn claude_desktop_config_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    claude_desktop_config_path_in(&home)
}

fn claude_desktop_config_path_in(home: &Path) -> Option<PathBuf> {
    for app_dir in ["Claude-3p", "Claude"] {
        let config_root = home
            .join("Library/Application Support")
            .join(app_dir)
            .join("configLibrary");
        let meta_path = config_root.join("_meta.json");
        let Ok(contents) = std::fs::read(&meta_path) else {
            continue;
        };
        let Ok(meta) = serde_json::from_slice::<serde_json::Value>(&contents) else {
            continue;
        };
        let Some(applied_id) = meta.get("appliedId").and_then(serde_json::Value::as_str) else {
            continue;
        };
        if applied_id.is_empty() || applied_id.contains(['/', '\\']) {
            continue;
        }
        let applied_path = config_root.join(format!("{applied_id}.json"));
        return applied_path.is_file().then_some(applied_path);
    }
    None
}

fn scan(definition: ClientDefinition) -> ClientView {
    let path = definition_path(&definition);
    let installed = path.exists();
    let (managed, partial, error) = if !installed {
        (false, false, None)
    } else {
        match std::fs::read(&path) {
            Ok(contents) => match managed_state(definition.id, &contents) {
                Ok((managed, partial)) => (managed, partial, None),
                Err(error) => (false, false, Some(error)),
            },
            Err(error) => (false, false, Some(error.to_string())),
        }
    };
    ClientView {
        id: definition.id.into(),
        name: definition.name.into(),
        installed,
        managed,
        partial,
        path: display_path(&path),
        protocol: definition.protocol.into(),
        error,
        published_model_count: 0,
        mapping_model_count: 0,
        unavailable_model_count: 0,
        config_updated_at: None,
    }
}

fn display_path(path: &Path) -> String {
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        if let Ok(relative) = path.strip_prefix(home) {
            return format!("~/{}", relative.display());
        }
    }
    path.display().to_string()
}

fn managed_state(id: &str, contents: &[u8]) -> Result<(bool, bool), String> {
    match id {
        "codex" => codex::takeover_state(contents),
        "claude" => claude::takeover_state(contents),
        "claude_desktop" => claude_desktop::takeover_state(contents),
        "opencode" => opencode::takeover_state(contents),
        _ => Err("unsupported client".into()),
    }
}

#[tauri::command]
pub fn list_clients(registry: State<'_, ProviderRegistry>) -> Vec<ClientView> {
    let mut clients = definitions().into_iter().map(scan).collect::<Vec<_>>();
    let Ok(store) = registry.0.lock() else {
        return clients;
    };
    for client in &mut clients {
        if let Err(error) = migrate_client_publications_if_needed(&store, &client.id) {
            if client.error.is_none() {
                client.error = Some(error);
            }
        }
        let candidates = build_client_model_candidates(&store, &client.id).unwrap_or_default();
        client.published_model_count = candidates
            .iter()
            .filter(|candidate| candidate.selected)
            .count();
        client.mapping_model_count = if client.id == "claude" || client.id == "claude_desktop" {
            store
                .list_client_model_mappings(&client.id)
                .unwrap_or_default()
                .iter()
                .filter(|mapping| !mapping.model_id.is_empty())
                .count()
        } else {
            0
        };
        client.unavailable_model_count = candidates
            .iter()
            .filter(|candidate| candidate.selected && candidate.state != ClientModelState::Ready)
            .count();
        client.config_updated_at = store.client_config_updated_at(&client.id).unwrap_or(None);
    }
    clients
}

#[tauri::command]
pub fn preview_client_takeover(
    client_id: String,
    registry: State<'_, ProviderRegistry>,
) -> Result<TakeoverPlan, String> {
    let definition = definitions()
        .into_iter()
        .find(|definition| definition.id == client_id)
        .ok_or("unsupported client")?;
    let path = definition_path(&definition);
    let contents = std::fs::read(&path).map_err(|error| format!("读取客户端配置失败: {error}"))?;
    let store = registry
        .0
        .lock()
        .map_err(|_| "provider registry lock poisoned".to_string())?;
    migrate_client_publications_if_needed(&store, &client_id)?;
    let candidates = build_client_model_candidates(&store, &client_id)?;
    if client_id == "claude" {
        let stored_mappings = store
            .list_client_model_mappings(&client_id)
            .map_err(|error| error.to_string())?;
        if !stored_mappings.is_empty() {
            let ready = candidates
                .iter()
                .filter(|candidate| candidate.state == ClientModelState::Ready)
                .map(|candidate| candidate.exact_model_id.as_str())
                .collect::<HashSet<_>>();
            let stored_default_role = store
                .client_default_model_role(&client_id)
                .map_err(|error| error.to_string())?;
            let Some(default_role) = stored_default_role else {
                return Err("请先设置 Claude 默认角色映射".to_string());
            };
            if stored_mappings
                .iter()
                .any(|mapping| !ready.contains(mapping.model_id.as_str()))
            {
                return Err("角色映射中存在不可用模型，请重新保存映射".to_string());
            }
            let mappings = stored_mappings
                .into_iter()
                .map(|mapping| (mapping.role, mapping.model_id))
                .collect::<Vec<_>>();
            drop(store);
            return claude::plan_takeover_with_mappings(
                &path.display().to_string(),
                &contents,
                &default_role,
                &mappings,
            );
        }
    }
    let model_ids = candidates
        .into_iter()
        .filter(|candidate| candidate.selected && candidate.state == ClientModelState::Ready)
        .map(|candidate| candidate.exact_model_id)
        .collect::<Vec<_>>();
    if model_ids.is_empty() {
        return Err("请先配置至少一个可用模型".to_string());
    }
    drop(store);
    match client_id.as_str() {
        "codex" => {
            codex::plan_takeover_with_model_ids(&path.display().to_string(), &contents, &model_ids)
        }
        "claude" => {
            claude::plan_takeover_with_model_ids(&path.display().to_string(), &contents, &model_ids)
        }
        "claude_desktop" => claude_desktop::plan_takeover_with_model_ids(
            &path.display().to_string(),
            &contents,
            &model_ids,
        ),
        "opencode" => opencode::plan_takeover_with_model_ids(
            &path.display().to_string(),
            &contents,
            &model_ids,
        ),
        _ => Err("unsupported client".into()),
    }
}

#[tauri::command]
pub fn list_client_model_candidates(
    client_id: String,
    registry: State<'_, ProviderRegistry>,
) -> Result<Vec<ClientModelCandidate>, String> {
    let store = registry
        .0
        .lock()
        .map_err(|_| "provider registry lock poisoned".to_string())?;
    migrate_client_publications_if_needed(&store, &client_id)?;
    build_client_model_candidates(&store, &client_id)
}

#[tauri::command]
pub fn get_client_model_mappings(
    client_id: String,
    registry: State<'_, ProviderRegistry>,
) -> Result<ClientModelMappingSnapshot, String> {
    let store = registry
        .0
        .lock()
        .map_err(|_| "provider registry lock poisoned".to_string())?;
    migrate_client_publications_if_needed(&store, &client_id)?;
    Ok(ClientModelMappingSnapshot {
        default_role: store
            .client_default_model_role(&client_id)
            .map_err(|error| error.to_string())?
            .unwrap_or_else(|| "sonnet".into()),
        mappings: store
            .list_client_model_mappings(&client_id)
            .map_err(|error| error.to_string())?
            .into_iter()
            .map(|mapping| ClientModelMappingView {
                role: mapping.role,
                model_id: mapping.model_id,
            })
            .collect(),
    })
}

#[tauri::command]
pub fn save_client_model_mappings(
    client_id: String,
    default_role: String,
    mappings: Vec<ClientModelMappingInput>,
    registry: State<'_, ProviderRegistry>,
    credentials: State<'_, CredentialRegistry>,
    runtime: State<'_, RouterRuntimeState>,
) -> Result<SaveClientModelsResult, String> {
    if client_id != "claude" && client_id != "claude_desktop" {
        return Err("unsupported client".into());
    }
    if !CLAUDE_MODEL_ROLES.contains(&default_role.as_str()) {
        return Err("Claude 默认角色无效".to_string());
    }
    let definition = definitions()
        .into_iter()
        .find(|definition| definition.id == client_id)
        .ok_or_else(|| "unsupported client".to_string())?;
    let mut normalized = Vec::new();
    let mut seen_roles = HashSet::new();
    for mapping in mappings {
        let role = mapping.role.trim().to_ascii_lowercase();
        let model_id = mapping.model_id.trim().to_string();
        if !CLAUDE_MODEL_ROLES.contains(&role.as_str()) || !seen_roles.insert(role.clone()) {
            return Err("Claude 角色映射无效".to_string());
        }
        if !model_id.is_empty() {
            normalized.push(StoredClientModelMapping { role, model_id });
        }
    }
    if !normalized
        .iter()
        .any(|mapping| mapping.role == default_role && !mapping.model_id.is_empty())
    {
        return Err("请先设置默认角色的映射模型".to_string());
    }

    let (previous, stored_mappings, mapped_models) = {
        let store = registry
            .0
            .lock()
            .map_err(|_| "provider registry lock poisoned".to_string())?;
        migrate_client_publications_if_needed(&store, &client_id)?;
        let candidates = build_client_model_candidates(&store, &client_id)?;
        let ready = candidates
            .iter()
            .filter(|candidate| candidate.state == ClientModelState::Ready)
            .map(|candidate| candidate.exact_model_id.as_str())
            .collect::<HashSet<_>>();
        if normalized
            .iter()
            .any(|mapping| !ready.contains(mapping.model_id.as_str()))
        {
            return Err("角色映射只能使用已验证可用的模型".to_string());
        }
        let previous = store
            .list_client_publications(&client_id)
            .map_err(|error| error.to_string())?;
        let mapped_models =
            unique_model_ids(normalized.iter().map(|mapping| mapping.model_id.as_str()));
        if mapped_models.is_empty() {
            return Err("请至少映射一个模型".to_string());
        }
        (previous, normalized, mapped_models)
    };
    let previous_mappings = {
        let store = registry
            .0
            .lock()
            .map_err(|_| "provider registry lock poisoned".to_string())?;
        store
            .list_client_model_mappings(&client_id)
            .map_err(|error| error.to_string())?
    };

    let path = definition_path(&definition);
    let managed = path
        .exists()
        .then(|| std::fs::read(&path))
        .transpose()
        .map_err(|error| format!("读取客户端配置失败: {error}"))?
        .map(|contents| managed_state(&client_id, &contents).map(|state| (contents, state.0)))
        .transpose()?
        .filter(|(_, managed)| *managed)
        .map(|(contents, _)| contents);
    let updated_at = managed.as_ref().map(|_| unix_timestamp()).transpose()?;
    {
        let store = registry
            .0
            .lock()
            .map_err(|_| "provider registry lock poisoned".to_string())?;
        if let Err(error) = (|| -> Result<(), String> {
            store
                .set_client_default_model_role(&client_id, &default_role)
                .map_err(|error| error.to_string())?;
            store
                .replace_client_model_mappings(&client_id, &stored_mappings)
                .map_err(|error| error.to_string())?;
            store
                .replace_client_publications(&client_id, &mapped_models)
                .map_err(|error| error.to_string())?;
            if let Some(contents) = managed.as_deref() {
                let path_string = path.display().to_string();
                let plan = if client_id == "claude" {
                    claude::plan_takeover_with_mappings(
                        &path_string,
                        contents,
                        &default_role,
                        &stored_mappings
                            .iter()
                            .map(|mapping| (mapping.role.clone(), mapping.model_id.clone()))
                            .collect::<Vec<_>>(),
                    )?
                } else {
                    claude_desktop::plan_takeover_with_model_ids(
                        &path_string,
                        contents,
                        &mapped_models,
                    )?
                };
                backup::replace_managed(&path, &plan.updated_contents)
                    .map_err(|error| error.to_string())?;
            }
            Ok(())
        })() {
            let _ = store.replace_client_model_mappings(&client_id, &previous_mappings);
            let _ = store.replace_client_publications(&client_id, &previous);
            return Err(error);
        }
        store
            .mark_client_publications_migrated(&client_id)
            .map_err(|error| error.to_string())?;
        if managed.is_some() {
            store
                .set_client_config_updated_at(&client_id, updated_at)
                .map_err(|error| error.to_string())?;
        }
    }
    let store = registry
        .0
        .lock()
        .map_err(|_| "provider registry lock poisoned".to_string())?;
    reload_runtime(&store, credentials.0.as_ref(), &runtime)?;

    Ok(SaveClientModelsResult {
        client_id,
        published_model_ids: mapped_models,
        failed_model_ids: Vec::new(),
        config_updated_at: updated_at,
    })
}

#[tauri::command]
pub async fn save_client_model_publications(
    client_id: String,
    model_ids: Vec<String>,
    registry: State<'_, ProviderRegistry>,
    credentials: State<'_, CredentialRegistry>,
    outbound: State<'_, OutboundHttpClient>,
    runtime: State<'_, RouterRuntimeState>,
) -> Result<SaveClientModelsResult, String> {
    let definition = definitions()
        .into_iter()
        .find(|definition| definition.id == client_id)
        .ok_or_else(|| "unsupported client".to_string())?;
    let (previous, attempted, probe_jobs) = {
        let store = registry
            .0
            .lock()
            .map_err(|_| "provider registry lock poisoned".to_string())?;
        migrate_client_publications_if_needed(&store, &client_id)?;
        let previous = store
            .list_client_publications(&client_id)
            .map_err(|error| error.to_string())?;
        let candidates = build_client_model_candidates(&store, &client_id)?;
        let attempted = verification_targets(&model_ids, &candidates);
        let jobs = collect_probe_jobs(
            &store,
            credentials.0.as_ref(),
            ApiCapability::for_client(&client_id)
                .ok_or_else(|| "unsupported client".to_string())?,
            &attempted,
        )?;
        (previous, attempted, jobs)
    };

    let mut probe_results = Vec::new();
    for job in probe_jobs {
        let result = probe_capability(
            &outbound,
            job.proxy_policy,
            &job.base_url,
            job.full_url,
            &job.api_key,
            job.capability,
            &job.model_id,
        )
        .await;
        probe_results.push((job.provider_id, result));
    }

    let (published_model_ids, failed_model_ids, config_updated_at) = {
        let store = registry
            .0
            .lock()
            .map_err(|_| "provider registry lock poisoned".to_string())?;
        persist_client_model_probes(&store, &probe_results)?;
        let current_ready = build_client_model_candidates(&store, &client_id)?
            .into_iter()
            .filter(|candidate| candidate.state == ClientModelState::Ready)
            .map(|candidate| candidate.exact_model_id)
            .collect::<HashSet<_>>();
        let reconciled = reconcile_publications(&previous, &model_ids, &current_ready, &attempted);
        let published = reconciled.published;
        let failed = reconciled.failed;
        let available_publications = published
            .iter()
            .filter(|model_id| current_ready.contains(*model_id))
            .cloned()
            .collect::<Vec<_>>();
        let path = definition_path(&definition);
        let managed = path
            .exists()
            .then(|| std::fs::read(&path))
            .transpose()
            .map_err(|error| format!("读取客户端配置失败: {error}"))?
            .map(|contents| managed_state(&client_id, &contents).map(|state| (contents, state.0)))
            .transpose()?
            .filter(|(_, managed)| *managed)
            .map(|(contents, _)| contents);
        let updated_at = managed.as_ref().map(|_| unix_timestamp()).transpose()?;
        commit_publications_with_config_update(&store, &client_id, &previous, &published, || {
            let Some(contents) = managed.as_deref() else {
                return Ok(());
            };
            replace_managed_client_config(&client_id, &path, contents, &available_publications)
        })?;
        store
            .mark_client_publications_migrated(&client_id)
            .map_err(|error| error.to_string())?;
        if managed.is_some() {
            store
                .set_client_config_updated_at(&client_id, updated_at)
                .map_err(|error| error.to_string())?;
        }
        reload_runtime(&store, credentials.0.as_ref(), &runtime)?;
        (published, failed, updated_at)
    };

    Ok(SaveClientModelsResult {
        client_id,
        published_model_ids,
        failed_model_ids,
        config_updated_at,
    })
}

fn build_client_model_candidates(
    store: &ConfigStore,
    client_id: &str,
) -> Result<Vec<ClientModelCandidate>, String> {
    build_client_model_candidates_excluding(store, client_id, None)
}

fn build_client_model_candidates_excluding(
    store: &ConfigStore,
    client_id: &str,
    excluded_provider_id: Option<&str>,
) -> Result<Vec<ClientModelCandidate>, String> {
    let capability =
        ApiCapability::for_client(client_id).ok_or_else(|| "unsupported client".to_string())?;
    let selected = store
        .list_client_publications(client_id)
        .map_err(|error| error.to_string())?
        .into_iter()
        .collect::<HashSet<_>>();
    let mut models = selected
        .iter()
        .map(|model_id| (model_id.clone(), CandidateAccumulator::default()))
        .collect::<BTreeMap<_, _>>();

    for provider in store.list_providers().map_err(|error| error.to_string())? {
        if excluded_provider_id == Some(provider.id.as_str()) {
            continue;
        }
        let endpoint = provider
            .endpoints
            .iter()
            .find(|endpoint| endpoint.protocol == capability.protocol());
        let endpoint_probe = store
            .list_endpoint_probes(&provider.id)
            .map_err(|error| error.to_string())?
            .into_iter()
            .find(|probe| probe.capability == capability);
        let endpoint_ready = provider.enabled
            && endpoint.is_some_and(|endpoint| endpoint.enabled)
            && endpoint_probe
                .as_ref()
                .is_some_and(|probe| probe.status == ProbeStatus::Success);
        let model_probes = store
            .list_model_probes(&provider.id)
            .map_err(|error| error.to_string())?;

        for model in provider
            .models
            .iter()
            .filter(|model| model.protocol == capability.protocol())
        {
            if endpoint_ready {
                let candidate = models.entry(model.id.clone()).or_default();
                candidate.source_provider_count += 1;
                if !candidate.source_provider_names.contains(&provider.name) {
                    candidate.source_provider_names.push(provider.name.clone());
                }
                let model_ready = model_probes.iter().any(|probe| {
                    probe.capability == capability
                        && probe.model_id.as_deref() == Some(model.id.as_str())
                        && probe.status == ProbeStatus::Success
                });
                if model_ready {
                    candidate.available_provider_count += 1;
                    if !candidate.available_provider_names.contains(&provider.name) {
                        candidate
                            .available_provider_names
                            .push(provider.name.clone());
                    }
                }
            } else if let Some(candidate) = models.get_mut(&model.id) {
                if !provider.enabled || endpoint.is_none_or(|endpoint| !endpoint.enabled) {
                    candidate.disabled_source = true;
                } else if endpoint_probe.is_none() {
                    candidate.missing_capability_validation = true;
                } else {
                    candidate.failed_capability_validation = true;
                }
            }
        }
    }

    Ok(models
        .into_iter()
        .map(|(exact_model_id, accumulator)| {
            let state = if accumulator.available_provider_count > 0 {
                ClientModelState::Ready
            } else if accumulator.source_provider_count > 0 {
                ClientModelState::PendingVerification
            } else {
                ClientModelState::Unavailable
            };
            let message = match state {
                ClientModelState::Ready => None,
                ClientModelState::PendingVerification => Some("等待具体模型验证".to_string()),
                ClientModelState::Unavailable => {
                    Some(unavailable_model_reason(capability, &accumulator))
                }
            };
            ClientModelCandidate {
                source_provider_count: accumulator.source_provider_count,
                source_provider_names: accumulator.source_provider_names,
                available_provider_count: accumulator.available_provider_count,
                available_provider_names: accumulator.available_provider_names,
                selected: selected.contains(&exact_model_id),
                exact_model_id,
                state,
                message,
            }
        })
        .collect())
}

pub(crate) fn plan_provider_publication_cleanup(
    store: &ConfigStore,
    deleted_provider: &StoredProvider,
) -> Result<Vec<ClientPublicationCleanup>, String> {
    definitions()
        .into_iter()
        .map(|definition| {
            let capability = ApiCapability::for_client(definition.id)
                .ok_or_else(|| "unsupported client".to_string())?;
            let previous_model_ids = store
                .list_client_publications(definition.id)
                .map_err(|error| error.to_string())?;
            let remaining_candidates = build_client_model_candidates_excluding(
                store,
                definition.id,
                Some(deleted_provider.id.as_str()),
            )?;
            let retained_model_ids = previous_model_ids
                .iter()
                .filter(|published_model_id| {
                    let related = deleted_provider.models.iter().any(|model| {
                        model.protocol == capability.protocol()
                            && model.id == published_model_id.as_str()
                    });
                    let still_ready = remaining_candidates.iter().any(|candidate| {
                        candidate.exact_model_id == published_model_id.as_str()
                            && candidate.state == ClientModelState::Ready
                    });
                    !related || still_ready
                })
                .cloned()
                .collect();
            Ok(ClientPublicationCleanup {
                client_id: definition.id.to_string(),
                previous_model_ids,
                retained_model_ids,
            })
        })
        .collect()
}

pub(crate) fn prepare_managed_client_config_batch(
    cleanup: &[ClientPublicationCleanup],
    locations: &ClientConfigLocations,
) -> Result<ManagedClientConfigBatch, String> {
    let mut updates = Vec::new();
    for definition in definitions() {
        let Some(cleanup) = cleanup
            .iter()
            .find(|cleanup| cleanup.client_id == definition.id)
        else {
            continue;
        };
        if cleanup.previous_model_ids == cleanup.retained_model_ids {
            continue;
        }

        let path = locations.get(definition.id)?;
        if !path.exists() {
            continue;
        }
        let primary_before = std::fs::read(path)
            .map_err(|error| format!("读取 {} 配置失败: {error}", definition.id))?;
        if !managed_state(definition.id, &primary_before)?.0 {
            continue;
        }

        let path_string = path.display().to_string();
        let plan = match definition.id {
            "codex" => codex::plan_takeover_with_model_ids(
                &path_string,
                &primary_before,
                &cleanup.retained_model_ids,
            ),
            "claude" => claude::plan_takeover_with_model_ids(
                &path_string,
                &primary_before,
                &cleanup.retained_model_ids,
            ),
            "claude_desktop" => claude_desktop::plan_takeover_with_model_ids(
                &path_string,
                &primary_before,
                &cleanup.retained_model_ids,
            ),
            "opencode" => opencode::plan_takeover_with_model_ids(
                &path_string,
                &primary_before,
                &cleanup.retained_model_ids,
            ),
            _ => Err("unsupported client".to_string()),
        }?;
        let resource = match plan.resource {
            Some(resource) => {
                let expected_path = codex::localgate_catalog_path(path)?;
                if definition.id != "codex" || Path::new(&resource.path) != expected_path {
                    return Err("invalid LocalGate-owned resource".to_string());
                }
                Some(ManagedResourceUpdate {
                    before: read_optional_file(&expected_path)
                        .map_err(|error| format!("读取 Codex 模型目录失败: {error}"))?,
                    path: expected_path,
                    after: resource.updated_contents,
                })
            }
            None => None,
        };
        updates.push(ManagedClientConfigUpdate {
            client_id: definition.id.to_string(),
            primary_path: path.to_path_buf(),
            primary_before,
            primary_after: plan.updated_contents,
            resource,
            applied: false,
        });
    }
    Ok(ManagedClientConfigBatch { updates })
}

fn apply_managed_client_config_update(update: &ManagedClientConfigUpdate) -> Result<(), String> {
    match &update.resource {
        Some(resource) => backup::replace_managed_with_resource(
            &update.primary_path,
            &update.primary_after,
            &resource.path,
            &resource.after,
        ),
        None => backup::replace_managed(&update.primary_path, &update.primary_after),
    }
    .map_err(|error| error.to_string())
}

fn read_optional_file(path: &Path) -> Result<Option<Vec<u8>>, std::io::Error> {
    match std::fs::read(path) {
        Ok(contents) => Ok(Some(contents)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn unavailable_model_reason(
    capability: ApiCapability,
    accumulator: &CandidateAccumulator,
) -> String {
    let capability = match capability {
        ApiCapability::OpenAiResponses => "Responses",
        ApiCapability::OpenAiChatCompletions => "Chat Completions",
        ApiCapability::AnthropicMessages => "Messages",
    };
    if accumulator.missing_capability_validation {
        format!("供应商需要补充 {capability} API 能力验证")
    } else if accumulator.failed_capability_validation {
        format!("供应商的 {capability} API 能力验证未通过")
    } else if accumulator.disabled_source {
        "模型来源已停用".to_string()
    } else {
        "模型已从供应商目录移除或供应商已删除".to_string()
    }
}

fn verification_targets(
    requested: &[String],
    candidates: &[ClientModelCandidate],
) -> HashSet<String> {
    let requested = requested.iter().map(String::as_str).collect::<HashSet<_>>();
    candidates
        .iter()
        .filter(|candidate| {
            candidate.state == ClientModelState::PendingVerification
                && requested.contains(candidate.exact_model_id.as_str())
        })
        .map(|candidate| candidate.exact_model_id.clone())
        .collect()
}

fn collect_probe_jobs(
    store: &ConfigStore,
    credentials: &dyn crate::storage::credential_store::CredentialStore,
    capability: ApiCapability,
    model_ids: &HashSet<String>,
) -> Result<Vec<ClientModelProbeJob>, String> {
    let mut jobs = Vec::new();
    for provider in store.list_providers().map_err(|error| error.to_string())? {
        if !provider.enabled
            || !provider.models.iter().any(|model| {
                model.protocol == capability.protocol() && model_ids.contains(&model.id)
            })
        {
            continue;
        }
        let Some(endpoint) = provider
            .endpoints
            .iter()
            .find(|endpoint| endpoint.enabled && endpoint.protocol == capability.protocol())
        else {
            continue;
        };
        let endpoint_ready = store
            .list_endpoint_probes(&provider.id)
            .map_err(|_| "无法读取端点能力验证结果".to_string())?
            .iter()
            .any(|probe| probe.capability == capability && probe.status == ProbeStatus::Success);
        if !endpoint_ready {
            continue;
        }
        let Some(api_key) = credentials
            .get(&provider.id)
            .map_err(|_| "无法读取已保存凭据".to_string())?
        else {
            continue;
        };
        for model_id in model_ids.iter().filter(|model_id| {
            provider.models.iter().any(|model| {
                model.protocol == capability.protocol() && model.id.as_str() == model_id.as_str()
            })
        }) {
            jobs.push(ClientModelProbeJob {
                provider_id: provider.id.clone(),
                base_url: effective_address(&provider.base_url, &endpoint.base_url)?.to_string(),
                full_url: provider.full_url,
                proxy_policy: ProxyPolicy::from(provider.use_system_proxy),
                api_key: api_key.clone(),
                capability,
                model_id: model_id.clone(),
            });
        }
    }
    Ok(jobs)
}

fn persist_client_model_probes(
    store: &ConfigStore,
    probes: &[(String, CapabilityProbeResult)],
) -> Result<(), String> {
    let verified_at = unix_timestamp()?;
    for (provider_id, probe) in probes {
        let endpoint_already_ready = store
            .list_endpoint_probes(provider_id)
            .map_err(|_| "无法读取端点能力验证结果".to_string())?
            .iter()
            .any(|stored| {
                stored.capability == probe.capability && stored.status == ProbeStatus::Success
            });
        let stored = StoredProbeResult {
            provider_id: provider_id.clone(),
            capability: probe.capability,
            model_id: None,
            status: probe.status,
            verified_at,
            detail: Some(probe.message.clone()),
        };
        if probe.status == ProbeStatus::Success || !endpoint_already_ready {
            store
                .save_endpoint_probe(&stored)
                .map_err(|_| "无法保存端点能力验证结果".to_string())?;
        }
        store
            .save_model_probe(&StoredProbeResult {
                model_id: Some(probe.model_id.clone()),
                ..stored
            })
            .map_err(|_| "无法保存模型能力验证结果".to_string())?;
    }
    Ok(())
}

fn reconcile_publications(
    previous: &[String],
    requested: &[String],
    ready: &HashSet<String>,
    attempted: &HashSet<String>,
) -> ReconciledPublications {
    let previous = previous.iter().map(String::as_str).collect::<HashSet<_>>();
    let mut seen = HashSet::new();
    let mut published = Vec::new();
    let mut failed = Vec::new();
    for model_id in requested.iter().filter(|model_id| !model_id.is_empty()) {
        if !seen.insert(model_id.as_str()) {
            continue;
        }
        if previous.contains(model_id.as_str()) || ready.contains(model_id) {
            published.push(model_id.clone());
        }
        if attempted.contains(model_id) && !ready.contains(model_id) {
            failed.push(model_id.clone());
        }
    }
    ReconciledPublications { published, failed }
}

fn managed_model_ids(
    client_id: &str,
    config_path: &Path,
    contents: &[u8],
) -> Result<Vec<String>, String> {
    match client_id {
        "codex" => {
            let config: toml::Value =
                toml::from_str(std::str::from_utf8(contents).map_err(|_| "Codex 配置不是 UTF-8")?)
                    .map_err(|_| "Codex 配置解析失败")?;
            let catalog_path = config
                .get("model_catalog_json")
                .and_then(toml::Value::as_str)
                .ok_or_else(|| "Codex LocalGate 模型目录缺失".to_string())?;
            let catalog_path = PathBuf::from(catalog_path);
            let catalog_path = if catalog_path.is_absolute() {
                catalog_path
            } else {
                config_path
                    .parent()
                    .unwrap_or_else(|| Path::new("."))
                    .join(catalog_path)
            };
            let catalog: serde_json::Value = serde_json::from_slice(
                &std::fs::read(catalog_path)
                    .map_err(|error| format!("读取 Codex 模型目录失败: {error}"))?,
            )
            .map_err(|_| "Codex 模型目录解析失败".to_string())?;
            Ok(unique_model_ids(
                catalog
                    .get("models")
                    .and_then(serde_json::Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|model| model.get("slug").and_then(serde_json::Value::as_str)),
            ))
        }
        "claude_desktop" => claude_desktop::published_model_ids(contents),
        "claude" => {
            let config: serde_json::Value = serde_json::from_slice(contents)
                .map_err(|_| "Claude CLI 配置解析失败".to_string())?;
            let env = config.get("env").and_then(serde_json::Value::as_object);
            Ok(unique_model_ids(
                [
                    "ANTHROPIC_MODEL",
                    "ANTHROPIC_DEFAULT_SONNET_MODEL",
                    "ANTHROPIC_DEFAULT_OPUS_MODEL",
                    "ANTHROPIC_DEFAULT_HAIKU_MODEL",
                ]
                .into_iter()
                .filter_map(|key| {
                    env.and_then(|env| env.get(key))
                        .and_then(serde_json::Value::as_str)
                }),
            ))
        }
        "opencode" => {
            let config: serde_json::Value = serde_json::from_slice(contents)
                .map_err(|_| "OpenCode 配置解析失败".to_string())?;
            let mut ids = config
                .pointer("/provider/localgate/models")
                .and_then(serde_json::Value::as_object)
                .map(|models| models.keys().cloned().collect::<Vec<_>>())
                .unwrap_or_default();
            ids.sort();
            Ok(ids)
        }
        _ => Err("unsupported client".to_string()),
    }
}

fn migrate_client_publications_if_needed(
    store: &ConfigStore,
    client_id: &str,
) -> Result<(), String> {
    if store
        .client_publications_migrated(client_id)
        .map_err(|error| error.to_string())?
    {
        return Ok(());
    }
    let definition = definitions()
        .into_iter()
        .find(|definition| definition.id == client_id)
        .ok_or_else(|| "unsupported client".to_string())?;
    let path = definition_path(&definition);
    if !path.exists() {
        return Ok(());
    }
    let contents = std::fs::read(&path).map_err(|error| format!("读取客户端配置失败: {error}"))?;
    if !managed_state(client_id, &contents)?.0 {
        return Ok(());
    }
    let model_ids = managed_model_ids(client_id, &path, &contents)?;
    store
        .replace_client_publications(client_id, &model_ids)
        .map_err(|error| error.to_string())?;
    store
        .mark_client_publications_migrated(client_id)
        .map_err(|error| error.to_string())
}

fn replace_managed_client_config(
    client_id: &str,
    path: &Path,
    contents: &[u8],
    model_ids: &[String],
) -> Result<(), String> {
    let path_string = path.display().to_string();
    let plan = match client_id {
        "codex" => codex::plan_takeover_with_model_ids(&path_string, contents, model_ids),
        "claude" => claude::plan_takeover_with_model_ids(&path_string, contents, model_ids),
        "claude_desktop" => {
            claude_desktop::plan_takeover_with_model_ids(&path_string, contents, model_ids)
        }
        "opencode" => opencode::plan_takeover_with_model_ids(&path_string, contents, model_ids),
        _ => Err("unsupported client".to_string()),
    }?;
    match plan.resource {
        Some(resource) => {
            let expected_path = codex::localgate_catalog_path(path)?;
            if client_id != "codex" || Path::new(&resource.path) != expected_path {
                return Err("invalid LocalGate-owned resource".to_string());
            }
            backup::replace_managed_with_resource(
                path,
                &plan.updated_contents,
                &expected_path,
                &resource.updated_contents,
            )
            .map_err(|error| error.to_string())
        }
        None => {
            backup::replace_managed(path, &plan.updated_contents).map_err(|error| error.to_string())
        }
    }
}

fn reload_runtime(
    store: &ConfigStore,
    credentials: &dyn crate::storage::credential_store::CredentialStore,
    runtime: &RouterRuntimeState,
) -> Result<(), String> {
    runtime.reload(store, credentials)
}

fn unix_timestamp() -> Result<i64, String> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .map_err(|_| "系统时间不可用".to_string())
}

fn unique_model_ids<'a>(values: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut seen = HashSet::new();
    values
        .into_iter()
        .filter(|value| !value.is_empty())
        .filter(|value| seen.insert((*value).to_string()))
        .map(str::to_string)
        .collect()
}

fn commit_publications_with_config_update<F>(
    store: &ConfigStore,
    client_id: &str,
    previous: &[String],
    updated: &[String],
    update_config: F,
) -> Result<(), String>
where
    F: FnOnce() -> Result<(), String>,
{
    store
        .replace_client_publications(client_id, updated)
        .map_err(|error| error.to_string())?;
    if let Err(error) = update_config() {
        store
            .replace_client_publications(client_id, previous)
            .map_err(|rollback_error| format!("{error}；发布集合回滚失败: {rollback_error}"))?;
        return Err(error);
    }
    Ok(())
}

#[tauri::command]
pub fn apply_client_takeover(
    plan: TakeoverPlan,
    registry: State<'_, ProviderRegistry>,
) -> Result<backup::BackupManifest, String> {
    let definition = definitions()
        .into_iter()
        .find(|definition| definition.id == plan.client_id)
        .ok_or_else(|| "unsupported client".to_string())?;
    let config_path = Path::new(&plan.path);
    if config_path != definition_path(&definition) {
        return Err("客户端配置路径不匹配".to_string());
    }
    let current =
        std::fs::read(config_path).map_err(|error| format!("读取客户端配置失败: {error}"))?;
    if backup::checksum(&current) != plan.original_checksum {
        return Err("客户端配置已发生变化，请重新预览".to_string());
    }
    if managed_state(&plan.client_id, &current)?.0 {
        return Err("客户端已接管，请使用模型配置更新".to_string());
    }
    let manifest = match plan.resource {
        Some(resource) => {
            let expected_path = codex::localgate_catalog_path(config_path)?;
            if plan.client_id != "codex" || Path::new(&resource.path) != expected_path {
                return Err("invalid LocalGate-owned resource".into());
            }
            backup::backup_and_replace_with_resource(
                config_path,
                &plan.updated_contents,
                &expected_path,
                &resource.updated_contents,
            )
            .map_err(|error| error.to_string())
        }
        None => backup::backup_and_replace(config_path, &plan.updated_contents)
            .map_err(|error| error.to_string()),
    }?;
    let store = registry
        .0
        .lock()
        .map_err(|_| "provider registry lock poisoned".to_string())?;
    store
        .mark_client_publications_migrated(&plan.client_id)
        .map_err(|error| error.to_string())?;
    store
        .set_client_config_updated_at(&plan.client_id, Some(unix_timestamp()?))
        .map_err(|error| error.to_string())?;
    Ok(manifest)
}

#[tauri::command]
pub fn restore_client(
    client_id: String,
    registry: State<'_, ProviderRegistry>,
) -> Result<(), String> {
    let definition = definitions()
        .into_iter()
        .find(|definition| definition.id == client_id)
        .ok_or("unsupported client")?;
    let path = definition_path(&definition);
    if client_id == "codex" {
        backup::restore_from_backup_and_remove_resource(
            &path,
            &codex::localgate_catalog_path(&path)?,
        )
        .map_err(|error| error.to_string())
    } else {
        backup::restore_from_backup(&path).map_err(|error| error.to_string())
    }?;
    let store = registry
        .0
        .lock()
        .map_err(|_| "provider registry lock poisoned".to_string())?;
    store
        .set_client_config_updated_at(&client_id, None)
        .map_err(|error| error.to_string())
}

#[allow(dead_code)]
fn _status_shape(_: ClientStatus) {}

#[cfg(test)]
mod tests {
    use super::{
        ClientConfigLocations, ClientModelCandidate, ClientModelState, ClientPublicationCleanup,
        build_client_model_candidates, claude_desktop_config_path_in, collect_probe_jobs,
        commit_publications_with_config_update, managed_model_ids, persist_client_model_probes,
        plan_provider_publication_cleanup, prepare_managed_client_config_batch,
        reconcile_publications, verification_targets,
    };
    use crate::clients::codex;
    use crate::domain::capability::{ApiCapability, ProbeStatus};
    use crate::domain::provider::{
        ModelSource, Protocol, ProviderDraft, ProviderEndpointDraft, ProviderModelDraft,
    };
    use crate::provider_probe::CapabilityProbeResult;
    use crate::storage::config_store::{ConfigStore, StoredProbeResult};
    use crate::storage::credential_store::{CredentialStore, MemoryCredentialStore};
    use std::collections::HashSet;

    fn provider(name: &str, models: &[&str]) -> ProviderDraft {
        ProviderDraft {
            name: name.into(),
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
            models: models
                .iter()
                .map(|id| ProviderModelDraft {
                    protocol: Protocol::OpenAi,
                    id: (*id).into(),
                    source: ModelSource::Discovered,
                })
                .collect(),
        }
    }

    fn success_probe(
        provider_id: &str,
        capability: ApiCapability,
        model_id: Option<&str>,
    ) -> StoredProbeResult {
        StoredProbeResult {
            provider_id: provider_id.into(),
            capability,
            model_id: model_id.map(str::to_string),
            status: ProbeStatus::Success,
            verified_at: 1,
            detail: None,
        }
    }

    fn verify_model(
        store: &ConfigStore,
        provider_id: &str,
        capability: ApiCapability,
        model_id: &str,
    ) {
        store
            .save_endpoint_probe(&success_probe(provider_id, capability, None))
            .unwrap();
        store
            .save_model_probe(&success_probe(provider_id, capability, Some(model_id)))
            .unwrap();
    }

    fn candidate(id: &str, selected: bool, state: ClientModelState) -> ClientModelCandidate {
        ClientModelCandidate {
            exact_model_id: id.into(),
            source_provider_count: usize::from(state == ClientModelState::PendingVerification),
            source_provider_names: Vec::new(),
            available_provider_count: usize::from(state == ClientModelState::Ready),
            available_provider_names: Vec::new(),
            selected,
            state,
            message: None,
        }
    }

    #[test]
    fn selects_existing_pending_publications_for_verification() {
        let requested = vec!["existing-pending".to_string(), "ready".to_string()];
        let candidates = vec![
            candidate(
                "existing-pending",
                true,
                ClientModelState::PendingVerification,
            ),
            candidate("ready", true, ClientModelState::Ready),
        ];

        assert_eq!(
            verification_targets(&requested, &candidates),
            HashSet::from(["existing-pending".to_string()])
        );
    }

    #[test]
    fn failed_existing_probe_retains_intent_and_reports_failure() {
        let previous = vec!["existing-pending".to_string()];
        let requested = vec!["existing-pending".to_string()];
        let attempted = HashSet::from(["existing-pending".to_string()]);
        let ready = HashSet::new();

        let result = reconcile_publications(&previous, &requested, &ready, &attempted);

        assert_eq!(result.published, vec!["existing-pending"]);
        assert_eq!(result.failed, vec!["existing-pending"]);
    }

    #[test]
    fn probe_jobs_require_the_target_endpoint_capability() {
        let store = ConfigStore::open_in_memory().unwrap();
        store
            .save_provider("chat", &provider("Chat", &["model-x"]))
            .unwrap();
        store
            .save_provider("responses", &provider("Responses", &["model-x"]))
            .unwrap();
        store
            .save_endpoint_probe(&success_probe(
                "chat",
                ApiCapability::OpenAiChatCompletions,
                None,
            ))
            .unwrap();
        store
            .save_endpoint_probe(&success_probe(
                "responses",
                ApiCapability::OpenAiResponses,
                None,
            ))
            .unwrap();
        let credentials = MemoryCredentialStore::default();
        credentials.put("chat", "chat-secret").unwrap();
        credentials.put("responses", "responses-secret").unwrap();

        let jobs = collect_probe_jobs(
            &store,
            &credentials,
            ApiCapability::OpenAiChatCompletions,
            &HashSet::from(["model-x".to_string()]),
        )
        .unwrap();

        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].provider_id, "chat");
    }

    #[test]
    fn merges_exact_ids_for_each_client_capability_and_keeps_case_distinct() {
        let store = ConfigStore::open_in_memory().unwrap();
        store
            .save_provider("a", &provider("供应商 A", &["Shared-ID", "a-only"]))
            .unwrap();
        store
            .save_provider("b", &provider("供应商 B", &["Shared-ID", "shared-id"]))
            .unwrap();
        store
            .save_provider("c", &provider("供应商 C", &["Shared-ID"]))
            .unwrap();
        store
            .save_provider("d", &provider("供应商 B", &["Shared-ID"]))
            .unwrap();
        verify_model(&store, "a", ApiCapability::OpenAiResponses, "Shared-ID");
        verify_model(&store, "b", ApiCapability::OpenAiResponses, "Shared-ID");
        verify_model(&store, "b", ApiCapability::OpenAiResponses, "shared-id");
        verify_model(
            &store,
            "b",
            ApiCapability::OpenAiChatCompletions,
            "Shared-ID",
        );
        verify_model(
            &store,
            "c",
            ApiCapability::OpenAiChatCompletions,
            "Shared-ID",
        );
        verify_model(&store, "d", ApiCapability::OpenAiResponses, "Shared-ID");

        let codex = build_client_model_candidates(&store, "codex").unwrap();
        let shared = codex
            .iter()
            .find(|candidate| candidate.exact_model_id == "Shared-ID")
            .unwrap();
        let lower = codex
            .iter()
            .find(|candidate| candidate.exact_model_id == "shared-id")
            .unwrap();
        assert_eq!(shared.source_provider_count, 3);
        assert_eq!(shared.source_provider_names, vec!["供应商 A", "供应商 B"]);
        assert_eq!(shared.available_provider_count, 3);
        assert_eq!(
            shared.available_provider_names,
            vec!["供应商 A", "供应商 B"]
        );
        assert_eq!(shared.state, ClientModelState::Ready);
        assert_eq!(lower.available_provider_count, 1);

        let opencode = build_client_model_candidates(&store, "opencode").unwrap();
        let shared = opencode
            .iter()
            .find(|candidate| candidate.exact_model_id == "Shared-ID")
            .unwrap();
        assert_eq!(shared.source_provider_count, 2);
        assert_eq!(shared.source_provider_names, vec!["供应商 B", "供应商 C"]);
        assert_eq!(shared.available_provider_count, 2);
        assert_eq!(
            shared.available_provider_names,
            vec!["供应商 B", "供应商 C"]
        );
    }

    #[test]
    fn only_capability_verified_providers_become_client_sources() {
        let store = ConfigStore::open_in_memory().unwrap();
        store
            .save_provider("verified", &provider("已验证", &["model-x"]))
            .unwrap();
        store
            .save_provider("legacy", &provider("旧供应商", &["model-x"]))
            .unwrap();
        store
            .save_endpoint_probe(&success_probe(
                "verified",
                ApiCapability::OpenAiChatCompletions,
                None,
            ))
            .unwrap();

        let candidates = build_client_model_candidates(&store, "opencode").unwrap();
        let model = candidates
            .iter()
            .find(|item| item.exact_model_id == "model-x")
            .unwrap();

        assert_eq!(model.source_provider_names, vec!["已验证"]);
        assert!(model.available_provider_names.is_empty());
        assert_eq!(model.state, ClientModelState::PendingVerification);
        assert_eq!(model.message.as_deref(), Some("等待具体模型验证"));
    }

    #[test]
    fn unverified_unselected_catalog_models_are_not_client_candidates() {
        let store = ConfigStore::open_in_memory().unwrap();
        store
            .save_provider("legacy", &provider("旧供应商", &["legacy-only"]))
            .unwrap();

        assert!(
            build_client_model_candidates(&store, "opencode")
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn selected_model_reports_missing_capability_validation() {
        let store = ConfigStore::open_in_memory().unwrap();
        store
            .save_provider("legacy", &provider("旧供应商", &["model-x"]))
            .unwrap();
        store
            .replace_client_publications("opencode", &["model-x".into()])
            .unwrap();

        let model = build_client_model_candidates(&store, "opencode")
            .unwrap()
            .into_iter()
            .find(|item| item.exact_model_id == "model-x")
            .unwrap();

        assert_eq!(model.state, ClientModelState::Unavailable);
        assert_eq!(
            model.message.as_deref(),
            Some("供应商需要补充 Chat Completions API 能力验证")
        );
    }

    #[test]
    fn selected_model_reports_failed_capability_validation() {
        let store = ConfigStore::open_in_memory().unwrap();
        store
            .save_provider("failed", &provider("失败供应商", &["model-x"]))
            .unwrap();
        store
            .save_endpoint_probe(&StoredProbeResult {
                provider_id: "failed".into(),
                capability: ApiCapability::OpenAiChatCompletions,
                model_id: None,
                status: ProbeStatus::PathUnsupported,
                verified_at: 1,
                detail: None,
            })
            .unwrap();
        store
            .replace_client_publications("opencode", &["model-x".into()])
            .unwrap();

        let model = build_client_model_candidates(&store, "opencode")
            .unwrap()
            .into_iter()
            .find(|item| item.exact_model_id == "model-x")
            .unwrap();

        assert_eq!(model.state, ClientModelState::Unavailable);
        assert_eq!(
            model.message.as_deref(),
            Some("供应商的 Chat Completions API 能力验证未通过")
        );
    }

    #[test]
    fn selected_model_reports_disabled_source() {
        let store = ConfigStore::open_in_memory().unwrap();
        store
            .save_provider("disabled", &provider("已停用", &["model-x"]))
            .unwrap();
        store.set_provider_enabled("disabled", false).unwrap();
        store
            .replace_client_publications("opencode", &["model-x".into()])
            .unwrap();

        let model = build_client_model_candidates(&store, "opencode")
            .unwrap()
            .into_iter()
            .find(|item| item.exact_model_id == "model-x")
            .unwrap();

        assert_eq!(model.message.as_deref(), Some("模型来源已停用"));
    }

    #[test]
    fn selected_model_reports_removed_or_deleted_source() {
        let store = ConfigStore::open_in_memory().unwrap();
        store
            .replace_client_publications("opencode", &["model-x".into()])
            .unwrap();

        let model = build_client_model_candidates(&store, "opencode")
            .unwrap()
            .into_iter()
            .find(|item| item.exact_model_id == "model-x")
            .unwrap();

        assert_eq!(
            model.message.as_deref(),
            Some("模型已从供应商目录移除或供应商已删除")
        );
    }

    #[test]
    fn provider_deletion_keeps_shared_ready_models_and_removes_last_sources_per_client_capability()
    {
        let store = ConfigStore::open_in_memory().unwrap();
        store
            .save_provider(
                "provider-a",
                &provider("供应商 A", &["Shared-ID", "Only-A"]),
            )
            .unwrap();
        store
            .save_provider("provider-b", &provider("供应商 B", &["Shared-ID"]))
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
        let published = vec!["Shared-ID".to_string(), "Only-A".to_string()];
        store
            .replace_client_publications("codex", &published)
            .unwrap();
        store
            .replace_client_publications("opencode", &published)
            .unwrap();

        let deleted_provider = store.get_provider("provider-a").unwrap().unwrap();
        let cleanup = plan_provider_publication_cleanup(&store, &deleted_provider).unwrap();
        let codex = cleanup
            .iter()
            .find(|item| item.client_id == "codex")
            .unwrap();
        let opencode = cleanup
            .iter()
            .find(|item| item.client_id == "opencode")
            .unwrap();

        assert_eq!(codex.previous_model_ids, published);
        assert!(codex.retained_model_ids.is_empty());
        assert_eq!(opencode.previous_model_ids, published);
        assert_eq!(opencode.retained_model_ids, vec!["Shared-ID"]);
    }

    #[test]
    fn provider_deletion_matches_model_ids_case_sensitively() {
        let store = ConfigStore::open_in_memory().unwrap();
        store
            .save_provider("provider-a", &provider("供应商 A", &["GPT-X"]))
            .unwrap();
        store
            .save_provider("provider-b", &provider("供应商 B", &["gpt-x"]))
            .unwrap();
        verify_model(
            &store,
            "provider-a",
            ApiCapability::OpenAiResponses,
            "GPT-X",
        );
        verify_model(
            &store,
            "provider-b",
            ApiCapability::OpenAiResponses,
            "gpt-x",
        );
        store
            .replace_client_publications("codex", &["GPT-X".into(), "gpt-x".into()])
            .unwrap();

        let deleted_provider = store.get_provider("provider-a").unwrap().unwrap();
        let cleanup = plan_provider_publication_cleanup(&store, &deleted_provider).unwrap();
        let codex = cleanup
            .iter()
            .find(|item| item.client_id == "codex")
            .unwrap();

        assert_eq!(codex.retained_model_ids, vec!["gpt-x"]);
    }

    #[test]
    fn keeps_selected_unavailable_models_and_does_not_auto_select_new_models() {
        let store = ConfigStore::open_in_memory().unwrap();
        store
            .save_provider("a", &provider("供应商 A", &["new-model"]))
            .unwrap();
        verify_model(&store, "a", ApiCapability::OpenAiResponses, "new-model");
        store
            .replace_client_publications("codex", &["removed-model".into()])
            .unwrap();

        let candidates = build_client_model_candidates(&store, "codex").unwrap();
        let removed = candidates
            .iter()
            .find(|candidate| candidate.exact_model_id == "removed-model")
            .unwrap();
        let new_model = candidates
            .iter()
            .find(|candidate| candidate.exact_model_id == "new-model")
            .unwrap();

        assert!(removed.selected);
        assert_eq!(removed.state, ClientModelState::Unavailable);
        assert!(!new_model.selected);
        assert_eq!(new_model.state, ClientModelState::Ready);
    }

    #[test]
    fn saves_successful_new_models_retains_existing_unavailable_and_removes_cancelled() {
        let previous = vec!["keep-unavailable".into(), "cancel-me".into()];
        let requested = vec![
            "keep-unavailable".into(),
            "new-ok".into(),
            "new-failed".into(),
        ];
        let ready = HashSet::from(["new-ok".to_string()]);
        let attempted = HashSet::from(["new-ok".to_string(), "new-failed".to_string()]);

        let result = reconcile_publications(&previous, &requested, &ready, &attempted);

        assert_eq!(result.published, vec!["keep-unavailable", "new-ok"]);
        assert_eq!(result.failed, vec!["new-failed"]);
    }

    #[test]
    fn client_config_failure_restores_previous_publications() {
        let store = ConfigStore::open_in_memory().unwrap();
        store
            .replace_client_publications("codex", &["old-model".into()])
            .unwrap();

        let result = commit_publications_with_config_update(
            &store,
            "codex",
            &["old-model".into()],
            &["new-model".into()],
            || Err("客户端配置写入失败".to_string()),
        );

        assert_eq!(result, Err("客户端配置写入失败".to_string()));
        assert_eq!(
            store.list_client_publications("codex").unwrap(),
            vec!["old-model"]
        );
    }

    #[test]
    fn managed_client_config_batch_restores_applied_clients_and_preserves_backups() {
        let directory = tempfile::tempdir().unwrap();
        let codex_path = directory.path().join("codex/config.toml");
        let claude_path = directory.path().join("claude/settings.json");
        let opencode_path = directory.path().join("opencode/opencode.json");
        for path in [&codex_path, &claude_path, &opencode_path] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        }
        let codex_catalog_path = codex::localgate_catalog_path(&codex_path).unwrap();
        let codex_before = format!(
            "model = \"old-codex\"\nmodel_provider = \"localgate\"\nmodel_catalog_json = {:?}\n[model_providers.localgate]\nbase_url = \"http://127.0.0.1:8317/v1\"\n",
            codex_catalog_path.to_string_lossy(),
        )
        .into_bytes();
        let catalog_before = br#"{"models":[{"slug":"old-codex"}]}"#.to_vec();
        let claude_before = br#"{"env":{"ANTHROPIC_BASE_URL":"http://127.0.0.1:8318","ANTHROPIC_MODEL":"old-claude"}}"#.to_vec();
        let opencode_before = br#"{"provider":{"localgate":{"options":{"baseURL":"http://127.0.0.1:8317/v1"},"models":{"old-opencode":{}}}}}"#.to_vec();
        std::fs::write(&codex_path, &codex_before).unwrap();
        std::fs::write(&codex_catalog_path, &catalog_before).unwrap();
        std::fs::write(&claude_path, &claude_before).unwrap();
        std::fs::write(&opencode_path, &opencode_before).unwrap();

        let backup_paths = [&codex_path, &claude_path, &opencode_path]
            .map(|path| std::path::PathBuf::from(format!("{}.llm-router.bak", path.display())));
        for (index, backup_path) in backup_paths.iter().enumerate() {
            std::fs::write(backup_path, format!("首次接管备份-{index}")).unwrap();
        }
        std::fs::create_dir(format!("{}.llm-router.tmp", claude_path.display())).unwrap();

        let cleanup = vec![
            ClientPublicationCleanup {
                client_id: "codex".into(),
                previous_model_ids: vec!["old-codex".into()],
                retained_model_ids: Vec::new(),
            },
            ClientPublicationCleanup {
                client_id: "claude".into(),
                previous_model_ids: vec!["old-claude".into()],
                retained_model_ids: Vec::new(),
            },
            ClientPublicationCleanup {
                client_id: "opencode".into(),
                previous_model_ids: vec!["old-opencode".into()],
                retained_model_ids: Vec::new(),
            },
        ];
        let locations = ClientConfigLocations {
            codex: codex_path.clone(),
            claude: claude_path.clone(),
            claude_desktop: claude_path.clone(),
            opencode: opencode_path.clone(),
        };
        let mut batch = prepare_managed_client_config_batch(&cleanup, &locations).unwrap();

        let error = batch.apply().unwrap_err();

        assert!(error.contains("claude"));
        assert_eq!(std::fs::read(&codex_path).unwrap(), codex_before);
        assert_eq!(std::fs::read(&codex_catalog_path).unwrap(), catalog_before);
        assert_eq!(std::fs::read(&claude_path).unwrap(), claude_before);
        assert_eq!(std::fs::read(&opencode_path).unwrap(), opencode_before);
        for (index, backup_path) in backup_paths.iter().enumerate() {
            assert_eq!(
                std::fs::read(backup_path).unwrap(),
                format!("首次接管备份-{index}").as_bytes()
            );
        }
    }

    #[test]
    fn migrates_only_localgate_owned_model_entries() {
        let directory = tempfile::tempdir().unwrap();
        let codex_config_path = directory.path().join("config.toml");
        let codex_catalog_path = directory.path().join("localgate-model-catalog.json");
        std::fs::write(
            &codex_catalog_path,
            br#"{"models":[{"slug":"gpt-a"},{"slug":"GPT-A"}]}"#,
        )
        .unwrap();
        let codex_config = format!(
            "model_provider = \"localgate\"\nmodel_catalog_json = {:?}\n[model_providers.localgate]\nbase_url = \"http://127.0.0.1:8317/v1\"\n",
            codex_catalog_path.to_string_lossy(),
        );
        assert_eq!(
            managed_model_ids("codex", &codex_config_path, codex_config.as_bytes()).unwrap(),
            vec!["gpt-a", "GPT-A"]
        );

        let claude = br#"{"env":{"ANTHROPIC_BASE_URL":"http://127.0.0.1:8318","ANTHROPIC_MODEL":"claude-a","ANTHROPIC_DEFAULT_SONNET_MODEL":"claude-a","ANTHROPIC_DEFAULT_OPUS_MODEL":"claude-b"}}"#;
        assert_eq!(
            managed_model_ids("claude", directory.path(), claude).unwrap(),
            vec!["claude-a", "claude-b"]
        );

        let opencode = br#"{"provider":{"external":{"models":{"do-not-import":{}}},"localgate":{"models":{"qwen-c":{},"Qwen-C":{}}}}}"#;
        assert_eq!(
            managed_model_ids("opencode", directory.path(), opencode).unwrap(),
            vec!["Qwen-C", "qwen-c"]
        );

        let claude_desktop =
            br#"{"inferenceModels":[{"name":"Claude-D"},{"name":"claude-d"},{"other":{}}]}"#;
        assert_eq!(
            managed_model_ids("claude_desktop", directory.path(), claude_desktop).unwrap(),
            vec!["Claude-D", "claude-d"]
        );
    }

    #[test]
    fn resolves_the_active_claude_desktop_config_library_file() {
        let directory = tempfile::tempdir().unwrap();
        let config_root = directory
            .path()
            .join("Library/Application Support/Claude-3p/configLibrary");
        std::fs::create_dir_all(&config_root).unwrap();
        std::fs::write(
            config_root.join("_meta.json"),
            br#"{"appliedId":"active-id","entries":[]}"#,
        )
        .unwrap();
        std::fs::write(config_root.join("active-id.json"), br#"{}"#).unwrap();

        assert_eq!(
            claude_desktop_config_path_in(directory.path()),
            Some(config_root.join("active-id.json"))
        );
    }

    #[test]
    fn failed_model_probe_does_not_downgrade_a_successful_endpoint() {
        let store = ConfigStore::open_in_memory().unwrap();
        store
            .save_provider("a", &provider("供应商 A", &["model-ok", "model-failed"]))
            .unwrap();
        let probes = vec![
            (
                "a".to_string(),
                CapabilityProbeResult {
                    capability: ApiCapability::OpenAiResponses,
                    model_id: "model-ok".into(),
                    status: ProbeStatus::Success,
                    status_code: Some(200),
                    latency_ms: 1,
                    message: "能力验证成功".into(),
                },
            ),
            (
                "a".to_string(),
                CapabilityProbeResult {
                    capability: ApiCapability::OpenAiResponses,
                    model_id: "model-failed".into(),
                    status: ProbeStatus::ModelUnavailable,
                    status_code: Some(400),
                    latency_ms: 1,
                    message: "验证模型不可用".into(),
                },
            ),
        ];

        persist_client_model_probes(&store, &probes).unwrap();

        let endpoint = store.list_endpoint_probes("a").unwrap();
        assert_eq!(endpoint[0].status, ProbeStatus::Success);
        let candidates = build_client_model_candidates(&store, "codex").unwrap();
        assert_eq!(
            candidates
                .iter()
                .find(|candidate| candidate.exact_model_id == "model-ok")
                .unwrap()
                .state,
            ClientModelState::Ready,
        );
    }
}
