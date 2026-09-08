use crate::balance::config::BalanceQueryConfig;
use crate::balance::runtime::{BalanceRuntime, now_millis};
use crate::balance::scheduler::BalanceSchedulerHandle;
use crate::balance::service::{BalanceValue, execute_query};
use crate::commands::balance::reject_literal_api_key;
use crate::commands::clients::ClientConfigLocations;
use crate::commands::connection_test::discover_models;
use crate::domain::capability::{ApiCapability, ProbeStatus};
use crate::domain::provider::{
    ModelSource, Protocol, ProviderDraft, ProviderLogoState, ProviderModelDraft,
    ProviderValidationModel,
};
use crate::network::client::{OutboundHttpClient, ProxyPolicy};
use crate::provider_deletion::delete_provider_cascade;
use crate::provider_logo::ProviderLogoService;
use crate::provider_probe::{CapabilityProbeResult, probe_capability};
use crate::router::runtime::RouterRuntimeState;
use crate::storage::config_store::{ConfigStore, StoredProbeResult, StoredProvider};
use crate::storage::credential_store::CredentialStore;
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, State};

const PROVIDER_LOGO_EVENT: &str = "provider-logo-updated";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderSummary {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub has_api_key: bool,
    pub protocols: Vec<Protocol>,
    pub health: String,
    pub models: Vec<crate::domain::provider::ProviderModelDraft>,
    pub validation_models: Vec<ProviderValidationModel>,
    pub endpoints: Vec<crate::domain::provider::ProviderEndpointDraft>,
    pub website_url: String,
    pub base_url: String,
    pub full_url: bool,
    pub use_system_proxy: bool,
    pub logo_state: ProviderLogoState,
    pub logo_version: Option<String>,
    pub capability_validations: Vec<ProviderCapabilitySummary>,
    pub missing_capabilities: Vec<ApiCapability>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderCapabilitySummary {
    pub capability: ApiCapability,
    pub status: ProbeStatus,
    pub verified_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CapabilitySummary {
    validations: Vec<ProviderCapabilitySummary>,
    missing: Vec<ApiCapability>,
}

pub struct ProviderRegistry(pub Mutex<ConfigStore>);
pub struct CredentialRegistry(pub Box<dyn CredentialStore>);

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderEndpointInspectionRequest {
    pub protocol: Protocol,
    pub base_url: String,
    #[serde(default)]
    pub full_url: bool,
    #[serde(default)]
    pub use_system_proxy: bool,
    pub api_key: Option<String>,
    pub provider_id: Option<String>,
    pub validation_model_id: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderEndpointInspection {
    pub models: Vec<ProviderModelDraft>,
    pub discovery_error: Option<String>,
    pub probes: Vec<CapabilityProbeResult>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderSaveRequest {
    pub draft: ProviderDraft,
    pub api_key: Option<String>,
    pub validation_models: Vec<ProviderValidationModel>,
    #[serde(default)]
    pub capability_probes: Vec<CapabilityProbeResult>,
    pub balance_draft: BalanceQueryConfig,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ProviderSaveSnapshot {
    provider: Option<StoredProvider>,
    endpoint_probes: Vec<StoredProbeResult>,
    model_probes: Vec<StoredProbeResult>,
    balance_config: Option<BalanceQueryConfig>,
    credential: Option<String>,
}

impl ProviderSaveSnapshot {
    fn capture(
        store: &ConfigStore,
        credentials: &dyn CredentialStore,
        provider_id: &str,
    ) -> Result<Self, String> {
        Ok(Self {
            provider: store
                .get_provider(provider_id)
                .map_err(|error| error.to_string())?,
            endpoint_probes: store
                .list_endpoint_probes(provider_id)
                .map_err(|error| error.to_string())?,
            model_probes: store
                .list_model_probes(provider_id)
                .map_err(|error| error.to_string())?,
            balance_config: store
                .get_balance_config(provider_id)
                .map_err(|_| "无法读取余额查询配置".to_string())?,
            credential: credentials
                .get(provider_id)
                .map_err(|_| "无法读取已保存凭据".to_string())?,
        })
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ProviderLogoUpdated {
    provider_id: String,
    logo_state: ProviderLogoState,
    logo_version: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderLogoPayload {
    mime_type: String,
    data_base64: String,
}

#[tauri::command]
pub async fn discover_provider_models(
    protocol: Protocol,
    base_url: String,
    full_url: bool,
    use_system_proxy: bool,
    api_key: Option<String>,
    provider_id: Option<String>,
    outbound: State<'_, OutboundHttpClient>,
    credentials: State<'_, CredentialRegistry>,
) -> Result<Vec<ProviderModelDraft>, String> {
    let api_key = resolve_api_key(api_key, provider_id, credentials.0.as_ref())?;
    discover_models(
        &outbound,
        ProxyPolicy::from(use_system_proxy),
        &base_url,
        full_url,
        protocol,
        api_key.as_deref(),
    )
    .await
}

#[tauri::command]
pub async fn inspect_provider_endpoint(
    request: ProviderEndpointInspectionRequest,
    outbound: State<'_, OutboundHttpClient>,
    credentials: State<'_, CredentialRegistry>,
) -> Result<ProviderEndpointInspection, String> {
    let api_key = resolve_api_key(request.api_key, request.provider_id, credentials.0.as_ref())?
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "请输入 API Key".to_string())?;
    let model_id = request.validation_model_id;
    Ok(inspect_endpoint(
        &outbound,
        ProxyPolicy::from(request.use_system_proxy),
        request.protocol,
        &request.base_url,
        request.full_url,
        &api_key,
        &model_id,
    )
    .await)
}

async fn inspect_endpoint(
    outbound: &OutboundHttpClient,
    proxy_policy: ProxyPolicy,
    protocol: Protocol,
    base_url: &str,
    full_url: bool,
    api_key: &str,
    validation_model_id: &str,
) -> ProviderEndpointInspection {
    let (mut models, discovery_error) = match discover_models(
        outbound,
        proxy_policy,
        base_url,
        full_url,
        protocol,
        Some(api_key),
    )
    .await
    {
        Ok(models) => (models, None),
        Err(error) => (Vec::new(), Some(error)),
    };
    if !validation_model_id.is_empty()
        && !models.iter().any(|model| model.id == validation_model_id)
    {
        models.push(ProviderModelDraft {
            protocol,
            id: validation_model_id.to_string(),
            source: ModelSource::Manual,
        });
    }
    let mut probes = Vec::new();
    for capability in capabilities_for_protocol(protocol) {
        probes.push(
            probe_capability(
                outbound,
                proxy_policy,
                base_url,
                full_url,
                api_key,
                *capability,
                validation_model_id,
            )
            .await,
        );
    }
    ProviderEndpointInspection {
        models,
        discovery_error,
        probes,
    }
}

#[tauri::command]
pub fn list_providers(
    app: AppHandle,
    registry: State<'_, ProviderRegistry>,
    credentials: State<'_, CredentialRegistry>,
) -> Result<Vec<ProviderSummary>, String> {
    let providers_with_probes = {
        let store = registry
            .0
            .lock()
            .map_err(|_| "provider registry lock poisoned".to_string())?;
        store
            .list_providers()
            .map_err(|error| error.to_string())?
            .into_iter()
            .map(|provider| {
                let probes = store
                    .list_endpoint_probes(&provider.id)
                    .map_err(|error| error.to_string())?;
                Ok((provider, probes))
            })
            .collect::<Result<Vec<_>, String>>()?
    };
    let summaries = providers_with_probes
        .iter()
        .map(|(provider, probes)| {
            let has_api_key = credentials
                .0
                .get(&provider.id)
                .map_err(|error| format!("failed to read credential: {error}"))?
                .is_some();
            Ok(summary_for_stored(provider, has_api_key, probes))
        })
        .collect::<Result<Vec<_>, String>>()?;
    for provider in providers_with_probes
        .iter()
        .map(|(provider, _)| provider)
        .filter(|provider| {
            !provider.website_url.is_empty() && provider.logo_state != ProviderLogoState::Cached
        })
    {
        schedule_logo_refresh(
            &app,
            provider.id.clone(),
            provider.website_url.clone(),
            false,
        );
    }
    Ok(summaries)
}

#[tauri::command]
pub fn read_provider_api_key(
    provider_id: String,
    registry: State<'_, ProviderRegistry>,
    credentials: State<'_, CredentialRegistry>,
) -> Result<Option<String>, String> {
    let exists = registry
        .0
        .lock()
        .map_err(|_| "provider registry lock poisoned".to_string())?
        .get_provider(&provider_id)
        .map_err(|error| error.to_string())?
        .is_some();
    if !exists {
        return Err("provider not found".to_string());
    }
    credentials
        .0
        .get(&provider_id)
        .map_err(|error| format!("failed to read credential: {error}"))
}

#[tauri::command]
pub async fn create_provider(
    request: ProviderSaveRequest,
    registry: State<'_, ProviderRegistry>,
    credentials: State<'_, CredentialRegistry>,
    outbound: State<'_, OutboundHttpClient>,
    runtime: State<'_, RouterRuntimeState>,
    app: AppHandle,
) -> Result<ProviderSummary, String> {
    let ProviderSaveRequest {
        draft,
        api_key,
        validation_models,
        capability_probes,
        balance_draft,
    } = request;
    let balance_schedule = (balance_draft.enabled, balance_draft.interval_minutes);
    draft
        .validate()
        .map_err(|error| format!("invalid provider: {error:?}"))?;
    let id = format!("provider-{}", uuid::Uuid::new_v4());
    let snapshot = {
        let store = registry
            .0
            .lock()
            .map_err(|_| "provider registry lock poisoned".to_string())?;
        ProviderSaveSnapshot::capture(&store, credentials.0.as_ref(), &id)?
    };
    let resolved_api_key = api_key
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "请输入 API Key".to_string())?;
    validate_provider_validation_models(&draft, &validation_models)
        .map_err(|error| format!("invalid provider: {error:?}"))?;
    reject_literal_api_key(&balance_draft, resolved_api_key)?;
    let validated_balance = if balance_draft.enabled {
        Some(
            execute_query(
                &outbound,
                ProxyPolicy::from(draft.use_system_proxy),
                &balance_draft,
                draft.base_url.trim(),
                resolved_api_key,
            )
            .await
            .map_err(|error| format!("余额查询验证失败：{error}"))?,
        )
    } else {
        None
    };
    let probes = normalized_capability_probes(&draft, &validation_models, capability_probes);
    let (provider, summary) = {
        let store = registry
            .0
            .lock()
            .map_err(|_| "provider registry lock poisoned".to_string())?;
        persist_validated_provider(
            &store,
            credentials.0.as_ref(),
            &id,
            &draft,
            Some(resolved_api_key),
            &validation_models,
            &probes,
            &balance_draft,
            &snapshot,
        )?;
        reload_runtime(&store, credentials.0.as_ref(), &runtime)?;
        let has_api_key = credentials
            .0
            .get(&id)
            .map_err(|error| format!("failed to read credential: {error}"))?
            .is_some();
        let provider = store
            .get_provider(&id)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "provider not found after creation".to_string())?;
        let endpoint_probes = store
            .list_endpoint_probes(&id)
            .map_err(|error| error.to_string())?;
        let summary = summary_for_stored(&provider, has_api_key, &endpoint_probes);
        (provider, summary)
    };
    publish_saved_balance_configuration(
        &app,
        &summary.id,
        balance_schedule,
        validated_balance.as_ref(),
    )
    .await;
    if !provider.website_url.is_empty() {
        schedule_logo_refresh(&app, id, provider.website_url, true);
    }
    Ok(summary)
}

#[tauri::command]
pub async fn update_provider(
    id: String,
    request: ProviderSaveRequest,
    registry: State<'_, ProviderRegistry>,
    credentials: State<'_, CredentialRegistry>,
    outbound: State<'_, OutboundHttpClient>,
    runtime: State<'_, RouterRuntimeState>,
    app: AppHandle,
) -> Result<ProviderSummary, String> {
    let ProviderSaveRequest {
        draft,
        api_key,
        validation_models,
        capability_probes,
        balance_draft,
    } = request;
    let balance_schedule = (balance_draft.enabled, balance_draft.interval_minutes);
    draft
        .validate()
        .map_err(|error| format!("invalid provider: {error:?}"))?;
    let snapshot = {
        let store = registry
            .0
            .lock()
            .map_err(|_| "provider registry lock poisoned".to_string())?;
        let snapshot = ProviderSaveSnapshot::capture(&store, credentials.0.as_ref(), &id)?;
        if snapshot.provider.is_none() {
            return Err("provider not found".to_string());
        }
        snapshot
    };
    let existing = snapshot.provider.as_ref().expect("provider checked above");
    let website_changed = existing.website_url != draft.website_url.trim();
    let resolved_api_key = api_key
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .or(snapshot.credential.as_deref())
        .ok_or_else(|| "请输入 API Key".to_string())?;
    validate_provider_validation_models(&draft, &validation_models)
        .map_err(|error| format!("invalid provider: {error:?}"))?;
    let balance_inputs_changed = balance_query_inputs_changed(&id, &snapshot, &balance_draft);
    reject_literal_api_key(&balance_draft, resolved_api_key)?;
    let validated_balance = if balance_draft.enabled && balance_inputs_changed {
        Some(
            execute_query(
                &outbound,
                ProxyPolicy::from(draft.use_system_proxy),
                &balance_draft,
                draft.base_url.trim(),
                resolved_api_key,
            )
            .await
            .map_err(|error| format!("余额查询验证失败：{error}"))?,
        )
    } else {
        None
    };
    let probes = normalized_capability_probes(&draft, &validation_models, capability_probes);
    let (provider, summary) = {
        let store = registry
            .0
            .lock()
            .map_err(|_| "provider registry lock poisoned".to_string())?;
        persist_validated_provider(
            &store,
            credentials.0.as_ref(),
            &id,
            &draft,
            api_key.as_deref(),
            &validation_models,
            &probes,
            &balance_draft,
            &snapshot,
        )?;
        reload_runtime(&store, credentials.0.as_ref(), &runtime)?;
        let has_api_key = credentials
            .0
            .get(&id)
            .map_err(|error| format!("failed to read credential: {error}"))?
            .is_some();
        let provider = store
            .get_provider(&id)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "provider not found after update".to_string())?;
        let endpoint_probes = store
            .list_endpoint_probes(&id)
            .map_err(|error| error.to_string())?;
        let summary = summary_for_stored(&provider, has_api_key, &endpoint_probes);
        (provider, summary)
    };
    if balance_inputs_changed {
        publish_saved_balance_configuration(
            &app,
            &summary.id,
            balance_schedule,
            validated_balance.as_ref(),
        )
        .await;
    }
    if website_changed {
        let _ = app.state::<ProviderLogoService>().remove_cached(&id);
    }
    if !provider.website_url.is_empty() && provider.logo_state != ProviderLogoState::Cached {
        schedule_logo_refresh(&app, id, provider.website_url, website_changed);
    }
    Ok(summary)
}

fn validate_provider_validation_models(
    draft: &ProviderDraft,
    selections: &[ProviderValidationModel],
) -> Result<(), String> {
    if selections.is_empty() {
        return Ok(());
    }
    for selection in selections {
        let label = protocol_label(selection.protocol);
        if !draft
            .endpoints
            .iter()
            .any(|endpoint| endpoint.protocol == selection.protocol)
        {
            return Err(format!("{label} 连接验证模型没有对应的协议端点"));
        }
        if selection.model_id.trim().is_empty() {
            return Err(format!("{label} 连接验证模型不能为空"));
        }
        if selections
            .iter()
            .filter(|candidate| candidate.protocol == selection.protocol)
            .count()
            > 1
        {
            return Err(format!("{label} 只能选择一个连接验证模型"));
        }
        if !draft
            .models
            .iter()
            .any(|model| model.protocol == selection.protocol && model.id == selection.model_id)
        {
            return Err(format!("{label} 连接验证模型必须属于接入模型"));
        }
    }
    Ok(())
}

fn normalized_capability_probes(
    draft: &ProviderDraft,
    validation_models: &[ProviderValidationModel],
    probes: Vec<CapabilityProbeResult>,
) -> Vec<CapabilityProbeResult> {
    let enabled_protocols: std::collections::HashSet<_> = draft
        .endpoints
        .iter()
        .filter(|endpoint| endpoint.enabled)
        .map(|endpoint| endpoint.protocol)
        .collect();
    let validation_model = |protocol: Protocol| {
        validation_models
            .iter()
            .find(|selection| selection.protocol == protocol)
            .map(|selection| selection.model_id.as_str())
    };
    let no_validation_models = validation_models.is_empty();

    let mut seen = std::collections::HashSet::new();
    probes
        .into_iter()
        .filter(|probe| {
            enabled_protocols.contains(&probe.capability.protocol())
                && (no_validation_models
                    || validation_model(probe.capability.protocol())
                        == Some(probe.model_id.as_str()))
                && seen.insert(probe.capability)
        })
        .collect()
}

fn persist_validated_provider(
    store: &ConfigStore,
    credentials: &dyn CredentialStore,
    provider_id: &str,
    draft: &ProviderDraft,
    api_key: Option<&str>,
    validation_models: &[ProviderValidationModel],
    probes: &[CapabilityProbeResult],
    balance_draft: &BalanceQueryConfig,
    snapshot: &ProviderSaveSnapshot,
) -> Result<(), String> {
    if ProviderSaveSnapshot::capture(store, credentials, provider_id)? != *snapshot {
        return Err("供应商已被其他操作更新，请重新打开后再保存".to_string());
    }
    let changed_protocols =
        provider_capability_protocols_changed(snapshot, draft, api_key, validation_models);
    let probe_protocols = probes
        .iter()
        .map(|probe| probe.capability.protocol())
        .collect::<HashSet<_>>();
    let replace_protocols = probe_protocols
        .union(&changed_protocols)
        .copied()
        .collect::<Vec<_>>();
    let save_result = (|| {
        store
            .save_provider(provider_id, draft)
            .map_err(|error| format!("无法保存供应商: {error:?}"))?;
        store
            .replace_provider_validation_models(provider_id, validation_models)
            .map_err(|_| "无法保存连接验证模型".to_string())?;
        if snapshot
            .provider
            .as_ref()
            .is_some_and(|provider| !provider.enabled)
        {
            store
                .set_provider_enabled(provider_id, false)
                .map_err(|_| "无法保留供应商停用状态".to_string())?;
        }
        if !replace_protocols.is_empty() {
            store
                .invalidate_provider_probes(provider_id, &replace_protocols)
                .map_err(|_| "无法刷新能力验证结果".to_string())?;
            let verified_at = unix_timestamp()?;
            for probe in probes {
                let stored = StoredProbeResult {
                    provider_id: provider_id.to_string(),
                    capability: probe.capability,
                    model_id: None,
                    status: probe.status,
                    verified_at,
                    detail: Some(probe.message.clone()),
                };
                store
                    .save_endpoint_probe(&stored)
                    .map_err(|_| "无法保存端点能力验证结果".to_string())?;
                store
                    .save_model_probe(&StoredProbeResult {
                        model_id: Some(probe.model_id.clone()),
                        ..stored
                    })
                    .map_err(|_| "无法保存模型能力验证结果".to_string())?;
            }
        }
        let mut balance_config = balance_draft.clone();
        balance_config.provider_id = provider_id.to_string();
        store
            .save_balance_config(&balance_config)
            .map_err(|error| format!("无法保存余额查询配置: {error:?}"))?;
        if let Some(api_key) = api_key.map(str::trim).filter(|value| !value.is_empty()) {
            credentials
                .put(provider_id, api_key)
                .map_err(|_| "无法保存 API 凭据".to_string())?;
        }
        Ok(())
    })();

    if let Err(error) = save_result {
        if let Err(restore_error) =
            restore_provider_snapshot(store, credentials, provider_id, snapshot)
        {
            return Err(format!("{error}；回滚失败：{restore_error}"));
        }
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
fn provider_capability_inputs_changed(
    snapshot: &ProviderSaveSnapshot,
    draft: &ProviderDraft,
    api_key: Option<&str>,
    validation_models: &[ProviderValidationModel],
) -> bool {
    !provider_capability_protocols_changed(snapshot, draft, api_key, validation_models).is_empty()
}

fn provider_capability_protocols_changed(
    snapshot: &ProviderSaveSnapshot,
    draft: &ProviderDraft,
    api_key: Option<&str>,
    validation_models: &[ProviderValidationModel],
) -> HashSet<Protocol> {
    let all_protocols = [Protocol::OpenAi, Protocol::Anthropic]
        .into_iter()
        .collect::<HashSet<_>>();
    let Some(existing) = snapshot.provider.as_ref() else {
        return all_protocols;
    };
    let credential_changed = api_key
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .is_some_and(|value| snapshot.credential.as_deref() != Some(value));
    if credential_changed
        || existing.base_url != draft.base_url.trim()
        || existing.full_url != draft.full_url
    {
        return all_protocols;
    }

    let mut changed = HashSet::new();
    for current in &draft.endpoints {
        let saved = existing
            .endpoints
            .iter()
            .find(|saved| saved.protocol == current.protocol);
        if saved.is_none_or(|saved| {
            saved.base_url != current.base_url.trim() || saved.enabled != current.enabled
        }) {
            changed.insert(current.protocol);
        }
    }
    for saved in &existing.endpoints {
        if !draft
            .endpoints
            .iter()
            .any(|current| current.protocol == saved.protocol)
        {
            changed.insert(saved.protocol);
        }
    }

    for protocol in [Protocol::OpenAi, Protocol::Anthropic] {
        let existing_models = existing
            .models
            .iter()
            .filter(|model| model.protocol == protocol)
            .collect::<Vec<_>>();
        let draft_models = draft
            .models
            .iter()
            .filter(|model| model.protocol == protocol)
            .collect::<Vec<_>>();
        if existing_models.len() != draft_models.len()
            || draft_models
                .iter()
                .any(|current| !existing_models.contains(current))
        {
            changed.insert(protocol);
        }

        let existing_validations = existing
            .validation_models
            .iter()
            .filter(|selection| selection.protocol == protocol)
            .collect::<Vec<_>>();
        let draft_validations = validation_models
            .iter()
            .filter(|selection| selection.protocol == protocol)
            .collect::<Vec<_>>();
        if existing_validations.len() != draft_validations.len()
            || draft_validations
                .iter()
                .any(|current| !existing_validations.contains(current))
        {
            changed.insert(protocol);
        }
    }

    changed
}

fn restore_provider_snapshot(
    store: &ConfigStore,
    credentials: &dyn CredentialStore,
    provider_id: &str,
    snapshot: &ProviderSaveSnapshot,
) -> Result<(), String> {
    let mut failures = Vec::new();
    match &snapshot.provider {
        Some(provider) => {
            let draft = ProviderDraft {
                name: provider.name.clone(),
                website_url: provider.website_url.clone(),
                base_url: provider.base_url.clone(),
                full_url: provider.full_url,
                use_system_proxy: provider.use_system_proxy,
                endpoints: provider.endpoints.clone(),
                models: provider.models.clone(),
            };
            if let Err(error) = store.save_provider(provider_id, &draft) {
                failures.push(format!("供应商配置：{error:?}"));
            }
            if let Err(error) =
                store.replace_provider_validation_models(provider_id, &provider.validation_models)
            {
                failures.push(format!("验证模型：{error}"));
            }
            if let Err(error) = store.set_provider_enabled(provider_id, provider.enabled) {
                failures.push(format!("供应商状态：{error}"));
            }
            if let Err(error) = store
                .invalidate_provider_probes(provider_id, &[Protocol::OpenAi, Protocol::Anthropic])
            {
                failures.push(format!("能力验证结果：{error}"));
            }
            for probe in &snapshot.endpoint_probes {
                if let Err(error) = store.save_endpoint_probe(probe) {
                    failures.push(format!("端点验证结果：{error}"));
                }
            }
            for probe in &snapshot.model_probes {
                if let Err(error) = store.save_model_probe(probe) {
                    failures.push(format!("模型验证结果：{error}"));
                }
            }
        }
        None => {
            if let Err(error) = store.delete_provider(provider_id) {
                failures.push(format!("新增供应商清理：{error}"));
            }
        }
    }
    match snapshot.credential.as_deref() {
        Some(secret) => {
            if let Err(error) = credentials.put(provider_id, secret) {
                failures.push(format!("API 凭据：{error}"));
            }
        }
        None => {
            if let Err(error) = credentials.delete(provider_id) {
                failures.push(format!("API 凭据清理：{error}"));
            }
        }
    }
    match &snapshot.balance_config {
        Some(config) => {
            if let Err(error) = store.save_balance_config(config) {
                failures.push(format!("余额查询配置：{error:?}"));
            }
        }
        None => {
            if let Err(error) = store.delete_balance_config(provider_id) {
                failures.push(format!("余额查询配置清理：{error}"));
            }
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("；"))
    }
}

fn refresh_saved_balance_state(
    runtime: &BalanceRuntime,
    provider_id: &str,
    enabled: bool,
    validated_balance: Option<&BalanceValue>,
) -> crate::balance::runtime::BalanceState {
    runtime.invalidate_provider(provider_id);
    match (enabled, validated_balance) {
        (true, Some(balance)) => {
            runtime.publish_success(provider_id, &balance.amount, &balance.unit, now_millis())
        }
        (true, None) => runtime.publish_pending(provider_id),
        (false, _) => runtime.publish_disabled(provider_id),
    }
}

fn balance_query_inputs_changed(
    provider_id: &str,
    snapshot: &ProviderSaveSnapshot,
    balance_draft: &BalanceQueryConfig,
) -> bool {
    if snapshot.provider.is_none() {
        return true;
    }
    let mut normalized_balance = balance_draft.clone();
    normalized_balance.provider_id = provider_id.to_string();
    snapshot.balance_config.as_ref() != Some(&normalized_balance)
}

async fn publish_saved_balance_configuration(
    app: &AppHandle,
    provider_id: &str,
    schedule: (bool, u64),
    validated_balance: Option<&BalanceValue>,
) {
    let _ = app.emit(
        "provider-balance-updated",
        refresh_saved_balance_state(
            app.state::<BalanceRuntime>().inner(),
            provider_id,
            schedule.0,
            validated_balance,
        ),
    );
    let _ = app
        .state::<BalanceSchedulerHandle>()
        .config_saved(
            provider_id,
            schedule.0,
            schedule.1,
            schedule.0 && validated_balance.is_none(),
        )
        .await;
}

fn capabilities_for_protocol(protocol: Protocol) -> &'static [ApiCapability] {
    match protocol {
        Protocol::OpenAi => &[
            ApiCapability::OpenAiResponses,
            ApiCapability::OpenAiChatCompletions,
            ApiCapability::OpenAiImageGeneration,
        ],
        Protocol::Anthropic => &[ApiCapability::AnthropicMessages],
    }
}

fn protocol_label(protocol: Protocol) -> &'static str {
    match protocol {
        Protocol::OpenAi => "OpenAI",
        Protocol::Anthropic => "Anthropic",
    }
}

fn unix_timestamp() -> Result<i64, String> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .map_err(|_| "系统时间不可用".to_string())
}

#[tauri::command]
pub fn set_provider_enabled(
    id: String,
    enabled: bool,
    registry: State<'_, ProviderRegistry>,
    credentials: State<'_, CredentialRegistry>,
    runtime: State<'_, RouterRuntimeState>,
) -> Result<(), String> {
    let store = registry
        .0
        .lock()
        .map_err(|_| "provider registry lock poisoned".to_string())?;
    let updated = store
        .set_provider_enabled(&id, enabled)
        .map_err(|error| error.to_string())?;
    if !updated {
        return Err("provider not found".to_string());
    }
    reload_runtime(&store, credentials.0.as_ref(), &runtime)?;
    Ok(())
}

#[tauri::command]
pub async fn delete_provider(
    id: String,
    registry: State<'_, ProviderRegistry>,
    credentials: State<'_, CredentialRegistry>,
    runtime: State<'_, RouterRuntimeState>,
    balance_runtime: State<'_, BalanceRuntime>,
    logos: State<'_, ProviderLogoService>,
    app: AppHandle,
) -> Result<(), String> {
    {
        let store = registry
            .0
            .lock()
            .map_err(|_| "无法锁定供应商配置".to_string())?;
        let reload_error = RefCell::new(None);
        delete_provider_cascade(
            &id,
            &store,
            credentials.0.as_ref(),
            &ClientConfigLocations::system(),
            |store| {
                if let Err(error) = runtime.reload(store, credentials.0.as_ref()) {
                    *reload_error.borrow_mut() = Some(error);
                }
            },
        )?;
        if let Some(error) = reload_error.into_inner() {
            return Err(error);
        }
    }
    let _ = logos.remove_cached(&id);
    let state = balance_runtime.remove_provider(&id);
    let _ = app.emit("provider-balance-updated", state);
    let _ = app
        .state::<BalanceSchedulerHandle>()
        .config_deleted(&id)
        .await;
    Ok(())
}

#[tauri::command]
pub fn read_provider_logo(
    provider_id: String,
    logo_version: String,
    registry: State<'_, ProviderRegistry>,
    logos: State<'_, ProviderLogoService>,
) -> Result<Option<ProviderLogoPayload>, String> {
    let metadata = {
        let store = registry
            .0
            .lock()
            .map_err(|_| "provider registry lock poisoned".to_string())?;
        let Some(provider) = store
            .get_provider(&provider_id)
            .map_err(|error| error.to_string())?
        else {
            return Ok(None);
        };
        logo_read_metadata(&provider, &logo_version)
    };
    let Some((domain, mime_type, version)) = metadata else {
        return Ok(None);
    };
    let Some(bytes) = logos
        .read_cached(&provider_id, &domain, &mime_type, &version)
        .map_err(|error| error.to_string())?
    else {
        return Ok(None);
    };
    Ok(Some(ProviderLogoPayload {
        mime_type,
        data_base64: BASE64.encode(bytes),
    }))
}

fn schedule_logo_refresh(app: &AppHandle, provider_id: String, website_url: String, force: bool) {
    let service = app.state::<ProviderLogoService>().inner().clone();
    let Ok(Some(domain)) = ProviderLogoService::normalized_domain(&website_url) else {
        return;
    };
    if !service.claim_attempt(&provider_id, &domain, force) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        refresh_provider_logo(app, service, provider_id, domain).await;
    });
}

async fn refresh_provider_logo(
    app: AppHandle,
    service: ProviderLogoService,
    provider_id: String,
    expected_domain: String,
) {
    let proxy_policy = {
        let registry = app.state::<ProviderRegistry>();
        let Ok(store) = registry.0.lock() else {
            return;
        };
        let Ok(Some(provider)) = store.get_provider(&provider_id) else {
            return;
        };
        if !provider_matches_domain(&provider, &expected_domain) {
            return;
        }
        let loading = store
            .mark_provider_logo_loading(&provider_id)
            .unwrap_or(false);
        loading.then(|| ProxyPolicy::from(provider.use_system_proxy))
    };
    let Some(proxy_policy) = proxy_policy else {
        return;
    };
    emit_logo_update(&app, &provider_id, ProviderLogoState::Loading, None);

    let result = service
        .fetch_and_cache(&provider_id, &expected_domain, proxy_policy)
        .await;
    match result {
        Ok(cached) => {
            let updated = {
                let registry = app.state::<ProviderRegistry>();
                let Ok(store) = registry.0.lock() else {
                    return;
                };
                let Ok(Some(provider)) = store.get_provider(&provider_id) else {
                    return;
                };
                if !provider_matches_domain(&provider, &cached.domain) {
                    return;
                }
                store
                    .set_provider_logo_cached(&provider_id, &cached.version, &cached.mime_type)
                    .unwrap_or(false)
            };
            if updated {
                emit_logo_update(
                    &app,
                    &provider_id,
                    ProviderLogoState::Cached,
                    Some(cached.version),
                );
            }
        }
        Err(_) => {
            let updated = {
                let registry = app.state::<ProviderRegistry>();
                let Ok(store) = registry.0.lock() else {
                    return;
                };
                let Ok(Some(provider)) = store.get_provider(&provider_id) else {
                    return;
                };
                if !provider_matches_domain(&provider, &expected_domain) {
                    return;
                }
                store
                    .set_provider_logo_failed(&provider_id)
                    .unwrap_or(false)
            };
            if updated {
                emit_logo_update(&app, &provider_id, ProviderLogoState::Failed, None);
            }
        }
    }
}

fn emit_logo_update(
    app: &AppHandle,
    provider_id: &str,
    logo_state: ProviderLogoState,
    logo_version: Option<String>,
) {
    let _ = app.emit(
        PROVIDER_LOGO_EVENT,
        ProviderLogoUpdated {
            provider_id: provider_id.to_string(),
            logo_state,
            logo_version,
        },
    );
}

fn provider_matches_domain(provider: &StoredProvider, expected_domain: &str) -> bool {
    ProviderLogoService::normalized_domain(&provider.website_url)
        .ok()
        .flatten()
        .as_deref()
        == Some(expected_domain)
}

fn logo_read_metadata(
    provider: &StoredProvider,
    requested_version: &str,
) -> Option<(String, String, String)> {
    if provider.logo_state != ProviderLogoState::Cached {
        return None;
    }
    let version = provider.logo_version.as_deref()?;
    if version != requested_version {
        return None;
    }
    let domain = ProviderLogoService::normalized_domain(&provider.website_url)
        .ok()
        .flatten()?;
    Some((domain, provider.logo_mime.clone()?, version.to_string()))
}

fn reload_runtime(
    store: &ConfigStore,
    credentials: &dyn CredentialStore,
    runtime: &RouterRuntimeState,
) -> Result<(), String> {
    runtime.reload(store, credentials)
}

fn resolve_api_key(
    api_key: Option<String>,
    provider_id: Option<String>,
    credentials: &dyn CredentialStore,
) -> Result<Option<String>, String> {
    if let Some(api_key) = api_key.filter(|value| !value.trim().is_empty()) {
        return Ok(Some(api_key.trim().to_string()));
    }
    match provider_id {
        Some(provider_id) => credentials
            .get(&provider_id)
            .map_err(|error| format!("failed to read credential: {error}")),
        None => Ok(None),
    }
}

fn summarize_capabilities(
    provider: &StoredProvider,
    probes: &[StoredProbeResult],
) -> CapabilitySummary {
    const ORDERED_CAPABILITIES: [ApiCapability; 4] = [
        ApiCapability::OpenAiResponses,
        ApiCapability::OpenAiChatCompletions,
        ApiCapability::OpenAiImageGeneration,
        ApiCapability::AnthropicMessages,
    ];

    let validations = ORDERED_CAPABILITIES
        .iter()
        .filter_map(|capability| {
            probes
                .iter()
                .find(|probe| probe.capability == *capability)
                .map(|probe| ProviderCapabilitySummary {
                    capability: *capability,
                    status: probe.status,
                    verified_at: probe.verified_at,
                })
        })
        .collect();
    let missing = if provider.enabled {
        provider
            .endpoints
            .iter()
            .filter(|endpoint| endpoint.enabled)
            .flat_map(|endpoint| capabilities_for_protocol(endpoint.protocol))
            .copied()
            .filter(|capability| !probes.iter().any(|probe| probe.capability == *capability))
            .collect()
    } else {
        Vec::new()
    };

    CapabilitySummary {
        validations,
        missing,
    }
}

fn summary_for_stored(
    provider: &StoredProvider,
    has_api_key: bool,
    probes: &[StoredProbeResult],
) -> ProviderSummary {
    let capabilities = summarize_capabilities(provider, probes);
    ProviderSummary {
        id: provider.id.clone(),
        name: provider.name.clone(),
        enabled: provider.enabled,
        has_api_key,
        protocols: provider
            .endpoints
            .iter()
            .map(|endpoint| endpoint.protocol)
            .collect(),
        health: if provider.enabled {
            "Unknown".to_string()
        } else {
            "Disabled".to_string()
        },
        models: provider.models.clone(),
        validation_models: provider.validation_models.clone(),
        endpoints: provider.endpoints.clone(),
        website_url: provider.website_url.clone(),
        base_url: provider.base_url.clone(),
        full_url: provider.full_url,
        use_system_proxy: provider.use_system_proxy,
        logo_state: provider.logo_state,
        logo_version: provider.logo_version.clone(),
        capability_validations: capabilities.validations,
        missing_capabilities: capabilities.missing,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ProviderSaveSnapshot, balance_query_inputs_changed, inspect_endpoint, logo_read_metadata,
        normalized_capability_probes, persist_validated_provider,
        provider_capability_inputs_changed, refresh_saved_balance_state, resolve_api_key,
        summarize_capabilities, validate_provider_validation_models,
    };
    use crate::balance::config::default_balance_config;
    use crate::balance::runtime::{BalanceRuntime, BalanceStatus};
    use crate::domain::capability::{ApiCapability, ProbeStatus};
    use crate::domain::provider::{
        ModelSource, Protocol, ProviderDraft, ProviderEndpointDraft, ProviderLogoState,
        ProviderModelDraft, ProviderValidationModel,
    };
    use crate::network::client::{OutboundHttpClient, ProxyPolicy};
    use crate::network::monitor::ProxyState;
    use crate::network::proxy::StaticProxyResolver;
    use crate::provider_probe::CapabilityProbeResult;
    use crate::storage::config_store::StoredProvider;
    use crate::storage::config_store::{ConfigStore, StoredProbeResult};
    use crate::storage::credential_store::{
        CredentialError, CredentialStore, MemoryCredentialStore,
    };
    use axum::Router;
    use axum::http::StatusCode;
    use axum::routing::{get, post};
    use std::sync::Arc;

    #[test]
    fn saved_balance_configuration_replaces_old_runtime_value() {
        let runtime = BalanceRuntime::default();
        runtime.publish_success("provider-1", "12", "USD", 100);

        let disabled = refresh_saved_balance_state(&runtime, "provider-1", false, None);
        assert_eq!(disabled.status, BalanceStatus::Disabled);
        assert_eq!(runtime.get("provider-1"), Some(disabled));

        let pending = refresh_saved_balance_state(&runtime, "provider-1", true, None);
        assert_eq!(pending.status, BalanceStatus::Pending);
        assert_eq!(runtime.get("provider-1"), Some(pending));

        let validated = crate::balance::service::BalanceValue {
            amount: "23.5".into(),
            unit: "USD".into(),
            status_code: 200,
            latency_ms: 12,
        };
        let success = refresh_saved_balance_state(&runtime, "provider-1", true, Some(&validated));
        assert_eq!(success.status, BalanceStatus::Success);
        assert_eq!(success.amount.as_deref(), Some("23.5"));
        assert_eq!(success.unit.as_deref(), Some("USD"));
        assert!(success.queried_at.is_some());
    }

    #[test]
    fn unrelated_provider_edits_do_not_invalidate_balance_query() {
        let store = ConfigStore::open_in_memory().unwrap();
        let credentials = MemoryCredentialStore::default();
        let original = draft("Before");
        store.save_provider("provider-1", &original).unwrap();
        credentials.put("provider-1", "secret").unwrap();
        let balance = default_balance_config("provider-1");
        store.save_balance_config(&balance).unwrap();
        let snapshot = ProviderSaveSnapshot::capture(&store, &credentials, "provider-1").unwrap();
        let mut renamed = original.clone();
        renamed.name = "After".into();
        renamed.website_url = "https://example.com".into();

        assert!(!balance_query_inputs_changed(
            "provider-1",
            &snapshot,
            &balance,
        ));

        let mut non_balance_changes = renamed.clone();
        non_balance_changes.base_url = "https://changed.example.com/v1".into();
        non_balance_changes.full_url = true;
        non_balance_changes.use_system_proxy = true;
        non_balance_changes.endpoints[0].priority = 9;
        assert!(!balance_query_inputs_changed(
            "provider-1",
            &snapshot,
            &balance,
        ));

        let mut changed_balance = balance.clone();
        changed_balance.query_script = changed_balance
            .query_script
            .replace("/user/balance", "/credits");
        assert!(balance_query_inputs_changed(
            "provider-1",
            &snapshot,
            &changed_balance,
        ));
    }

    #[test]
    fn proxy_policy_change_preserves_protocol_balance_and_probes() {
        let store = ConfigStore::open_in_memory().unwrap();
        let credentials = MemoryCredentialStore::default();
        let mut original = draft("Provider");
        original.endpoints.push(ProviderEndpointDraft {
            protocol: Protocol::Anthropic,
            base_url: "https://api.example.com/anthropic".into(),
            priority: 2,
            enabled: false,
        });
        original.models.push(ProviderModelDraft {
            protocol: Protocol::Anthropic,
            id: "Claude-X".into(),
            source: ModelSource::Discovered,
        });
        let validation_models = vec![
            ProviderValidationModel {
                protocol: Protocol::OpenAi,
                model_id: "Model-X".into(),
            },
            ProviderValidationModel {
                protocol: Protocol::Anthropic,
                model_id: "Claude-X".into(),
            },
        ];
        let endpoint_probe = StoredProbeResult {
            provider_id: "provider-1".into(),
            capability: ApiCapability::OpenAiResponses,
            model_id: None,
            status: ProbeStatus::Success,
            verified_at: 123,
            detail: Some("原验证结果".into()),
        };
        let model_probe = StoredProbeResult {
            model_id: Some("Model-X".into()),
            ..endpoint_probe.clone()
        };
        let mut balance = default_balance_config("provider-1");
        balance.enabled = true;

        store.save_provider("provider-1", &original).unwrap();
        store
            .replace_provider_validation_models("provider-1", &validation_models)
            .unwrap();
        store.save_endpoint_probe(&endpoint_probe).unwrap();
        store.save_model_probe(&model_probe).unwrap();
        store.save_balance_config(&balance).unwrap();
        credentials.put("provider-1", "secret").unwrap();
        let snapshot = ProviderSaveSnapshot::capture(&store, &credentials, "provider-1").unwrap();
        let mut changed = original;
        changed.use_system_proxy = true;

        let mut reordered = changed.clone();
        reordered.endpoints.reverse();
        reordered.models.reverse();
        let mut reordered_validation_models = validation_models.clone();
        reordered_validation_models.reverse();

        assert!(!provider_capability_inputs_changed(
            &snapshot,
            &reordered,
            Some("secret"),
            &reordered_validation_models,
        ));

        let mut changed_address = changed.clone();
        changed_address.base_url = "https://changed.example.com/v1".into();
        assert!(provider_capability_inputs_changed(
            &snapshot,
            &changed_address,
            Some("secret"),
            &validation_models,
        ));
        assert!(provider_capability_inputs_changed(
            &snapshot,
            &changed,
            Some("changed-secret"),
            &validation_models,
        ));

        let mut changed_priority = changed.clone();
        changed_priority.endpoints[0].priority = 99;
        assert!(!provider_capability_inputs_changed(
            &snapshot,
            &changed_priority,
            Some("secret"),
            &validation_models,
        ));

        persist_validated_provider(
            &store,
            &credentials,
            "provider-1",
            &changed,
            Some("secret"),
            &validation_models,
            &[],
            &balance,
            &snapshot,
        )
        .unwrap();

        let saved = store.get_provider("provider-1").unwrap().unwrap();
        assert!(saved.use_system_proxy);
        assert!(saved.endpoints[0].enabled);
        assert!(
            store
                .get_balance_config("provider-1")
                .unwrap()
                .unwrap()
                .enabled
        );
        assert_eq!(
            store.list_endpoint_probes("provider-1").unwrap(),
            vec![endpoint_probe]
        );
        assert_eq!(
            store.list_model_probes("provider-1").unwrap(),
            vec![model_probe]
        );
    }

    #[test]
    fn saving_openai_validation_preserves_saved_anthropic_validation() {
        let store = ConfigStore::open_in_memory().unwrap();
        let credentials = MemoryCredentialStore::default();
        let mut original = draft("Provider");
        original.endpoints.push(ProviderEndpointDraft {
            protocol: Protocol::Anthropic,
            base_url: "https://api.example.com/anthropic".into(),
            priority: 2,
            enabled: true,
        });
        original.models.push(ProviderModelDraft {
            protocol: Protocol::Anthropic,
            id: "Claude-X".into(),
            source: ModelSource::Discovered,
        });
        let validation_models = vec![
            ProviderValidationModel {
                protocol: Protocol::OpenAi,
                model_id: "Model-X".into(),
            },
            ProviderValidationModel {
                protocol: Protocol::Anthropic,
                model_id: "Claude-X".into(),
            },
        ];

        fn saved_probe(capability: ApiCapability) -> StoredProbeResult {
            StoredProbeResult {
                provider_id: "provider-1".into(),
                capability,
                model_id: None,
                status: ProbeStatus::Success,
                verified_at: 100,
                detail: Some("旧验证结果".into()),
            }
        }

        let openai_endpoint_probe = saved_probe(ApiCapability::OpenAiResponses);
        let openai_model_probe = StoredProbeResult {
            model_id: Some("Model-X".into()),
            ..openai_endpoint_probe.clone()
        };
        let anthropic_endpoint_probe = saved_probe(ApiCapability::AnthropicMessages);
        let anthropic_model_probe = StoredProbeResult {
            model_id: Some("Claude-X".into()),
            ..anthropic_endpoint_probe.clone()
        };

        store.save_provider("provider-1", &original).unwrap();
        store
            .replace_provider_validation_models("provider-1", &validation_models)
            .unwrap();
        credentials.put("provider-1", "secret").unwrap();
        let balance = default_balance_config("provider-1");
        store.save_balance_config(&balance).unwrap();
        store.save_endpoint_probe(&openai_endpoint_probe).unwrap();
        store
            .save_endpoint_probe(&anthropic_endpoint_probe)
            .unwrap();
        store.save_model_probe(&openai_model_probe).unwrap();
        store.save_model_probe(&anthropic_model_probe).unwrap();
        let snapshot = ProviderSaveSnapshot::capture(&store, &credentials, "provider-1").unwrap();

        let openai_probe = CapabilityProbeResult {
            capability: ApiCapability::OpenAiResponses,
            model_id: "Model-X".into(),
            status: ProbeStatus::Success,
            status_code: Some(200),
            latency_ms: 8,
            message: "新验证结果".into(),
        };
        persist_validated_provider(
            &store,
            &credentials,
            "provider-1",
            &original,
            Some("secret"),
            &validation_models,
            &[openai_probe],
            &balance,
            &snapshot,
        )
        .unwrap();

        let endpoint_probes = store.list_endpoint_probes("provider-1").unwrap();
        assert!(endpoint_probes.iter().any(|probe| {
            probe.capability == ApiCapability::OpenAiResponses
                && probe.detail.as_deref() == Some("新验证结果")
        }));
        assert!(endpoint_probes.iter().any(|probe| {
            probe.capability == ApiCapability::AnthropicMessages
                && probe.detail.as_deref() == Some("旧验证结果")
        }));

        let model_probes = store.list_model_probes("provider-1").unwrap();
        assert!(model_probes.iter().any(|probe| {
            probe.capability == ApiCapability::OpenAiResponses
                && probe.detail.as_deref() == Some("新验证结果")
        }));
        assert!(model_probes.iter().any(|probe| {
            probe.capability == ApiCapability::AnthropicMessages
                && probe.detail.as_deref() == Some("旧验证结果")
        }));
    }

    #[test]
    fn supplemental_validation_persists_without_capability_input_change() {
        let store = ConfigStore::open_in_memory().unwrap();
        let credentials = MemoryCredentialStore::default();
        let original = draft("Before");
        let validation_models = vec![ProviderValidationModel {
            protocol: Protocol::OpenAi,
            model_id: "Model-X".into(),
        }];
        store.save_provider("provider-1", &original).unwrap();
        store
            .replace_provider_validation_models("provider-1", &validation_models)
            .unwrap();
        credentials.put("provider-1", "secret").unwrap();
        let balance = default_balance_config("provider-1");
        store.save_balance_config(&balance).unwrap();
        let snapshot = ProviderSaveSnapshot::capture(&store, &credentials, "provider-1").unwrap();

        persist_validated_provider(
            &store,
            &credentials,
            "provider-1",
            &original.clone(),
            Some("secret"),
            &validation_models,
            &[successful_probe()],
            &balance,
            &snapshot,
        )
        .unwrap();

        let stored = store.list_endpoint_probes("provider-1").unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].capability, ApiCapability::OpenAiResponses);
        assert_eq!(stored[0].status, ProbeStatus::Success);

        let rejected = normalized_capability_probes(
            &original,
            &validation_models,
            vec![
                successful_probe(),
                CapabilityProbeResult {
                    capability: ApiCapability::AnthropicMessages,
                    ..successful_probe()
                },
            ],
        );
        assert_eq!(rejected, vec![successful_probe()]);
    }

    #[test]
    fn stale_save_snapshot_cannot_overwrite_a_newer_provider_update() {
        let store = ConfigStore::open_in_memory().unwrap();
        let credentials = MemoryCredentialStore::default();
        store.save_provider("provider-1", &draft("Before")).unwrap();
        credentials.put("provider-1", "secret").unwrap();
        let snapshot = ProviderSaveSnapshot::capture(&store, &credentials, "provider-1").unwrap();
        store
            .save_provider("provider-1", &draft("Concurrent"))
            .unwrap();

        let error = persist_validated_provider(
            &store,
            &credentials,
            "provider-1",
            &draft("Stale"),
            Some("secret"),
            &[],
            &[],
            &default_balance_config("provider-1"),
            &snapshot,
        )
        .unwrap_err();

        assert!(error.contains("其他操作更新"));
        assert_eq!(
            store.get_provider("provider-1").unwrap().unwrap().name,
            "Concurrent"
        );
    }

    fn direct_client() -> OutboundHttpClient {
        OutboundHttpClient::direct_for_tests(ProxyState::from_resolver(Arc::new(
            StaticProxyResolver::direct(),
        )))
    }

    #[test]
    fn enabled_endpoints_do_not_require_validation_models() {
        let mut draft = ProviderDraft {
            name: "Provider".into(),
            website_url: String::new(),
            base_url: String::new(),
            full_url: false,
            use_system_proxy: false,
            endpoints: vec![
                ProviderEndpointDraft {
                    protocol: Protocol::OpenAi,
                    base_url: "https://openai.example.com/v1".into(),
                    priority: 1,
                    enabled: true,
                },
                ProviderEndpointDraft {
                    protocol: Protocol::Anthropic,
                    base_url: "https://anthropic.example.com".into(),
                    priority: 2,
                    enabled: true,
                },
            ],
            models: vec![ProviderModelDraft {
                protocol: Protocol::OpenAi,
                id: "Model-X".into(),
                source: ModelSource::Discovered,
            }],
        };

        assert_eq!(validate_provider_validation_models(&draft, &[]), Ok(()));

        draft.models.clear();
        assert_eq!(validate_provider_validation_models(&draft, &[]), Ok(()));
    }

    #[tokio::test]
    async fn endpoint_inspection_without_validation_model_does_not_inject_a_model() {
        let client = direct_client();
        let inspection = inspect_endpoint(
            &client,
            ProxyPolicy::Direct,
            Protocol::OpenAi,
            &inspection_server().await,
            false,
            "secret-key",
            "",
        )
        .await;

        assert!(inspection.discovery_error.is_none());
        assert_eq!(
            inspection
                .models
                .iter()
                .map(|model| model.id.as_str())
                .collect::<Vec<_>>(),
            vec!["Model-X"]
        );
        assert!(
            inspection
                .probes
                .iter()
                .all(|probe| probe.model_id.is_empty())
        );
        assert_eq!(inspection.probes[0].status, ProbeStatus::Success);
        assert_eq!(inspection.probes[1].status, ProbeStatus::PathUnsupported);
    }

    #[test]
    fn rejects_a_connection_validation_model_outside_the_onboarded_set() {
        let draft = ProviderDraft {
            name: "Provider".into(),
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
                id: "model-a".into(),
                source: ModelSource::Discovered,
            }],
        };
        let selections = vec![ProviderValidationModel {
            protocol: Protocol::OpenAi,
            model_id: "model-b".into(),
        }];

        assert_eq!(
            validate_provider_validation_models(&draft, &selections),
            Err("OpenAI 连接验证模型必须属于接入模型".into())
        );
    }

    async fn inspection_server() -> String {
        let app = Router::new()
            .route(
                "/v1/models",
                get(|| async {
                    (
                        StatusCode::OK,
                        [("content-type", "application/json")],
                        r#"{"data":[{"id":"Model-X"}]}"#,
                    )
                }),
            )
            .route(
                "/v1/responses",
                post(|| async {
                    (
                        StatusCode::OK,
                        [("content-type", "application/json")],
                        r#"{"id":"resp_1","object":"response","output":[]}"#,
                    )
                }),
            )
            .route(
                "/v1/chat/completions",
                post(|| async {
                    (
                        StatusCode::NOT_FOUND,
                        [("content-type", "application/json")],
                        r#"{"error":{"type":"not_found_error"}}"#,
                    )
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{address}/v1")
    }

    fn draft(name: &str) -> ProviderDraft {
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
            models: vec![ProviderModelDraft {
                protocol: Protocol::OpenAi,
                id: "Model-X".into(),
                source: ModelSource::Discovered,
            }],
        }
    }

    fn successful_probe() -> CapabilityProbeResult {
        CapabilityProbeResult {
            capability: ApiCapability::OpenAiResponses,
            model_id: "Model-X".into(),
            status: ProbeStatus::Success,
            status_code: Some(200),
            latency_ms: 8,
            message: "能力验证成功".into(),
        }
    }

    #[test]
    fn reports_missing_capabilities_for_enabled_legacy_endpoints() {
        let store = ConfigStore::open_in_memory().unwrap();
        store.save_provider("legacy", &draft("旧供应商")).unwrap();
        let provider = store.get_provider("legacy").unwrap().unwrap();
        let probes = vec![StoredProbeResult {
            provider_id: "legacy".into(),
            capability: ApiCapability::OpenAiResponses,
            model_id: None,
            status: ProbeStatus::Success,
            verified_at: 1,
            detail: None,
        }];

        let summary = summarize_capabilities(&provider, &probes);

        assert_eq!(
            summary.missing,
            vec![
                ApiCapability::OpenAiChatCompletions,
                ApiCapability::OpenAiImageGeneration
            ]
        );
        assert_eq!(summary.validations.len(), 1);
    }

    #[test]
    fn disabled_endpoints_do_not_require_supplemental_verification() {
        let store = ConfigStore::open_in_memory().unwrap();
        let mut disabled = draft("已停用供应商");
        disabled.endpoints[0].enabled = false;
        store.save_provider("disabled", &disabled).unwrap();
        let provider = store.get_provider("disabled").unwrap().unwrap();

        let summary = summarize_capabilities(&provider, &[]);

        assert!(summary.missing.is_empty());
    }

    struct FailingPutCredentialStore {
        current: MemoryCredentialStore,
    }

    impl CredentialStore for FailingPutCredentialStore {
        fn put(&self, _provider_id: &str, _secret: &str) -> Result<(), CredentialError> {
            Err(CredentialError::Unavailable)
        }

        fn get(&self, provider_id: &str) -> Result<Option<String>, CredentialError> {
            self.current.get(provider_id)
        }

        fn delete(&self, provider_id: &str) -> Result<(), CredentialError> {
            self.current.delete(provider_id)
        }
    }

    #[tokio::test]
    async fn model_discovery_does_not_imply_api_capability_success() {
        let inspection = inspect_endpoint(
            &direct_client(),
            ProxyPolicy::Direct,
            Protocol::OpenAi,
            &inspection_server().await,
            false,
            "secret-key",
            "Model-X",
        )
        .await;

        assert_eq!(inspection.models[0].id, "Model-X");
        assert_eq!(inspection.discovery_error, None);
        assert_eq!(inspection.probes.len(), 3);
        assert_eq!(inspection.probes[0].status, ProbeStatus::Success);
        assert_eq!(inspection.probes[1].status, ProbeStatus::PathUnsupported);
    }

    #[test]
    fn credential_failure_restores_existing_provider_and_probe_results() {
        let store = ConfigStore::open_in_memory().unwrap();
        store.save_provider("provider-1", &draft("Before")).unwrap();
        let old_validation_models = vec![ProviderValidationModel {
            protocol: Protocol::OpenAi,
            model_id: "Model-X".into(),
        }];
        store
            .replace_provider_validation_models("provider-1", &old_validation_models)
            .unwrap();
        let old_probe = StoredProbeResult {
            provider_id: "provider-1".into(),
            capability: ApiCapability::OpenAiResponses,
            model_id: None,
            status: ProbeStatus::Success,
            verified_at: 10,
            detail: Some("旧验证".into()),
        };
        store.save_endpoint_probe(&old_probe).unwrap();
        let current = MemoryCredentialStore::default();
        current.put("provider-1", "old-secret").unwrap();
        let credentials = FailingPutCredentialStore { current };
        let old_balance = default_balance_config("provider-1");
        store.save_balance_config(&old_balance).unwrap();
        let snapshot = ProviderSaveSnapshot::capture(&store, &credentials, "provider-1").unwrap();
        let mut new_balance = default_balance_config("wrong-provider-id");
        new_balance.query_script = new_balance
            .query_script
            .replace("/user/balance", "/new-balance");

        let error = persist_validated_provider(
            &store,
            &credentials,
            "provider-1",
            &draft("After"),
            Some("new-secret"),
            &[ProviderValidationModel {
                protocol: Protocol::OpenAi,
                model_id: "Model-X".into(),
            }],
            &[successful_probe()],
            &new_balance,
            &snapshot,
        )
        .unwrap_err();

        assert!(error.contains("凭据"));
        assert!(error.contains("回滚失败"));
        let restored = store.get_provider("provider-1").unwrap().unwrap();
        assert_eq!(restored.name, "Before");
        assert_eq!(restored.validation_models, old_validation_models);
        assert_eq!(
            store.list_endpoint_probes("provider-1").unwrap(),
            vec![old_probe]
        );
        assert_eq!(
            store.get_balance_config("provider-1").unwrap(),
            Some(old_balance)
        );
        assert_eq!(
            credentials.get("provider-1").unwrap().as_deref(),
            Some("old-secret")
        );
    }

    #[test]
    fn provider_save_overrides_balance_provider_id_and_persists_disabled_draft() {
        let store = ConfigStore::open_in_memory().unwrap();
        let credentials = MemoryCredentialStore::default();
        let snapshot = ProviderSaveSnapshot::capture(&store, &credentials, "provider-1").unwrap();
        let mut balance = default_balance_config("untrusted-provider-id");
        balance.query_script = balance
            .query_script
            .replace("/user/balance", "/custom-balance");

        persist_validated_provider(
            &store,
            &credentials,
            "provider-1",
            &draft("Provider"),
            Some("secret"),
            &[ProviderValidationModel {
                protocol: Protocol::OpenAi,
                model_id: "Model-X".into(),
            }],
            &[successful_probe()],
            &balance,
            &snapshot,
        )
        .unwrap();

        let saved = store
            .get_balance_config("provider-1")
            .unwrap()
            .expect("balance config should be saved with provider");
        assert_eq!(saved.provider_id, "provider-1");
        assert!(!saved.enabled);
        assert!(saved.query_script.contains("{{baseUrl}}/custom-balance"));
        assert_eq!(
            store.get_balance_config("untrusted-provider-id").unwrap(),
            None
        );
    }

    #[test]
    fn current_api_key_takes_priority_over_saved_credential() {
        let credentials = MemoryCredentialStore::default();
        credentials.put("provider-1", "saved-secret").unwrap();

        assert_eq!(
            resolve_api_key(
                Some("current-secret".into()),
                Some("provider-1".into()),
                &credentials
            )
            .unwrap()
            .as_deref(),
            Some("current-secret")
        );
    }

    #[test]
    fn empty_current_api_key_falls_back_to_saved_credential() {
        let credentials = MemoryCredentialStore::default();
        credentials.put("provider-1", "saved-secret").unwrap();

        assert_eq!(
            resolve_api_key(Some("  ".into()), Some("provider-1".into()), &credentials)
                .unwrap()
                .as_deref(),
            Some("saved-secret")
        );
    }

    #[test]
    fn reads_only_the_current_cached_logo_version() {
        let provider = StoredProvider {
            id: "provider-1".into(),
            name: "Google".into(),
            enabled: true,
            website_url: "https://www.google.com/about".into(),
            base_url: String::new(),
            full_url: false,
            use_system_proxy: false,
            logo_state: ProviderLogoState::Cached,
            logo_version: Some("v2".into()),
            logo_mime: Some("image/png".into()),
            endpoints: vec![ProviderEndpointDraft {
                protocol: Protocol::OpenAi,
                base_url: "https://api.example.com".into(),
                priority: 1,
                enabled: true,
            }],
            models: vec![],
            validation_models: vec![],
        };

        assert_eq!(
            logo_read_metadata(&provider, "v2"),
            Some(("www.google.com".into(), "image/png".into(), "v2".into()))
        );
        assert_eq!(logo_read_metadata(&provider, "v1"), None);
    }
}
