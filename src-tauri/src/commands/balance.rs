use crate::balance::config::BalanceQueryConfig;
use crate::balance::runtime::{BalanceRuntime, BalanceState, now_millis};
use crate::balance::scheduler::{BalanceQueryRunner, BalanceSchedulerHandle};
use crate::balance::service::{BalanceValue, execute_query};
use crate::commands::providers::{CredentialRegistry, ProviderRegistry};
use crate::network::client::{OutboundHttpClient, ProxyPolicy};
use crate::storage::credential_store::CredentialStore;
use futures_util::future::BoxFuture;
use serde::Serialize;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::time::Instant;

const BALANCE_UPDATED_EVENT: &str = "provider-balance-updated";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BalanceValidationResult {
    pub amount: String,
    pub unit: String,
    pub status_code: u16,
    pub latency_ms: u64,
}

impl From<BalanceValue> for BalanceValidationResult {
    fn from(value: BalanceValue) -> Self {
        Self {
            amount: value.amount,
            unit: value.unit,
            status_code: value.status_code,
            latency_ms: value.latency_ms,
        }
    }
}

#[tauri::command]
pub fn get_balance_config(
    provider_id: String,
    registry: State<'_, ProviderRegistry>,
) -> Result<Option<BalanceQueryConfig>, String> {
    let store = registry
        .0
        .lock()
        .map_err(|_| "供应商配置暂不可用".to_string())?;
    store
        .get_balance_config(&provider_id)
        .map_err(|_| "无法读取余额查询配置".to_string())
}

#[tauri::command]
pub async fn validate_balance_config(
    provider_id: Option<String>,
    provider_base_url: String,
    use_system_proxy: bool,
    transient_api_key: Option<String>,
    draft: BalanceQueryConfig,
    outbound: State<'_, OutboundHttpClient>,
    credentials: State<'_, CredentialRegistry>,
) -> Result<BalanceValidationResult, String> {
    let api_key = resolve_query_api_key(
        provider_id.as_deref(),
        transient_api_key.as_deref(),
        credentials.0.as_ref(),
    )?;
    reject_literal_api_key(&draft, &api_key)?;
    execute_query(
        &outbound,
        ProxyPolicy::from(use_system_proxy),
        &draft,
        &provider_base_url,
        &api_key,
    )
    .await
    .map(BalanceValidationResult::from)
    .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn query_balance(provider_id: String, app: AppHandle) -> Result<BalanceState, String> {
    let result = query_balance_for_app(app.clone(), provider_id.clone()).await;
    if let Some(scheduler) = app.try_state::<BalanceSchedulerHandle>() {
        let _ = scheduler
            .manual_finished(&provider_id, Instant::now())
            .await;
    }
    result
}

pub(crate) struct TauriBalanceQueryRunner {
    app: AppHandle,
}

impl TauriBalanceQueryRunner {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

impl BalanceQueryRunner for TauriBalanceQueryRunner {
    fn query(self: Arc<Self>, provider_id: String) -> BoxFuture<'static, ()> {
        Box::pin(async move {
            let _ = query_balance_for_app(self.app.clone(), provider_id).await;
        })
    }
}

pub(crate) async fn query_balance_for_app(
    app: AppHandle,
    provider_id: String,
) -> Result<BalanceState, String> {
    let runtime = app.state::<BalanceRuntime>().inner().clone();
    let generation = runtime.generation(&provider_id);
    let (config, base_url, proxy_policy) = {
        let registry = app.state::<ProviderRegistry>();
        let store = registry
            .0
            .lock()
            .map_err(|_| "供应商配置暂不可用".to_string())?;
        let config = store
            .get_balance_config(&provider_id)
            .map_err(|_| "无法读取余额查询配置".to_string())?
            .ok_or_else(|| "未配置余额查询".to_string())?;
        let provider = store
            .get_provider(&provider_id)
            .map_err(|_| "无法读取供应商配置".to_string())?
            .ok_or_else(|| "供应商不存在".to_string())?;
        (
            config,
            provider.base_url,
            ProxyPolicy::from(provider.use_system_proxy),
        )
    };
    if !config.enabled {
        let state = runtime
            .publish_disabled_if_current(&provider_id, generation)
            .unwrap_or_else(|| runtime.current_or_unconfigured(&provider_id));
        if runtime.is_current(&provider_id, generation) {
            emit_state(&app, &state);
        }
        return Ok(state);
    }
    let credentials = app.state::<CredentialRegistry>();
    let api_key = match credentials
        .0
        .get(&provider_id)
        .map_err(|_| "无法读取供应商 API Key".to_string())?
        .filter(|value| !value.trim().is_empty())
    {
        Some(api_key) => api_key,
        None => {
            let state = runtime
                .publish_failure_if_current(&provider_id, generation, "供应商 API Key 不可用")
                .unwrap_or_else(|| runtime.current_or_unconfigured(&provider_id));
            if runtime.is_current(&provider_id, generation) {
                emit_state(&app, &state);
            }
            return Ok(state);
        }
    };
    let outbound = app.state::<OutboundHttpClient>().inner().clone();
    let task_runtime = runtime.clone();
    let task_provider_id = provider_id.clone();
    let task_app = app.clone();
    let state = runtime
        .run_shared(&provider_id, async move {
            let Some(querying) =
                task_runtime.publish_querying_if_current(&task_provider_id, generation)
            else {
                return task_runtime.current_or_unconfigured(&task_provider_id);
            };
            emit_state(&task_app, &querying);
            let state =
                match execute_query(&outbound, proxy_policy, &config, &base_url, &api_key).await {
                    Ok(value) => task_runtime.publish_success_if_current(
                        &task_provider_id,
                        generation,
                        &value.amount,
                        &value.unit,
                        now_millis(),
                    ),
                    Err(error) => task_runtime.publish_failure_if_current(
                        &task_provider_id,
                        generation,
                        &error.to_string(),
                    ),
                };
            match state {
                Some(state) => {
                    emit_state(&task_app, &state);
                    state
                }
                None => task_runtime.current_or_unconfigured(&task_provider_id),
            }
        })
        .await;
    Ok(state)
}

#[tauri::command]
pub fn list_balance_states(
    registry: State<'_, ProviderRegistry>,
    runtime: State<'_, BalanceRuntime>,
) -> Result<Vec<BalanceState>, String> {
    let store = registry
        .0
        .lock()
        .map_err(|_| "供应商配置暂不可用".to_string())?;
    let configs = store
        .list_balance_configs()
        .map_err(|_| "无法读取余额查询配置".to_string())?;
    Ok(configs
        .into_iter()
        .map(|config| {
            runtime.get(&config.provider_id).unwrap_or_else(|| {
                if config.enabled {
                    runtime.publish_pending(&config.provider_id)
                } else {
                    runtime.publish_disabled(&config.provider_id)
                }
            })
        })
        .collect())
}

#[tauri::command]
pub async fn delete_balance_config(
    provider_id: String,
    registry: State<'_, ProviderRegistry>,
    runtime: State<'_, BalanceRuntime>,
    app: AppHandle,
) -> Result<(), String> {
    {
        let store = registry
            .0
            .lock()
            .map_err(|_| "供应商配置暂不可用".to_string())?;
        store
            .delete_balance_config(&provider_id)
            .map_err(|_| "无法删除余额查询配置".to_string())?;
    }
    let state = runtime.remove_provider(&provider_id);
    emit_state(&app, &state);
    if let Some(scheduler) = app.try_state::<BalanceSchedulerHandle>() {
        let _ = scheduler.config_deleted(&provider_id).await;
    }
    Ok(())
}

pub(crate) fn reject_literal_api_key(
    config: &BalanceQueryConfig,
    api_key: &str,
) -> Result<(), String> {
    if api_key.is_empty() {
        return Ok(());
    }
    let contains_secret = config.query_script.contains(api_key);
    if contains_secret {
        Err("请使用 {{apiKey}} 变量，不要填写 API Key 明文".into())
    } else {
        Ok(())
    }
}

fn resolve_query_api_key(
    provider_id: Option<&str>,
    transient_api_key: Option<&str>,
    credentials: &dyn CredentialStore,
) -> Result<String, String> {
    if let Some(value) = transient_api_key
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return Ok(value.to_string());
    }
    provider_id
        .map(|provider_id| credentials.get(provider_id))
        .transpose()
        .map_err(|_| "无法读取供应商 API Key".to_string())?
        .flatten()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| "供应商 API Key 不可用".to_string())
}

fn emit_state(app: &AppHandle, state: &BalanceState) {
    let _ = app.emit(BALANCE_UPDATED_EVENT, state);
}

#[cfg(test)]
mod tests {
    use super::{BalanceValidationResult, reject_literal_api_key};
    use crate::balance::config::default_balance_config;

    #[test]
    fn rejects_literal_api_key_in_query_script() {
        let secret = "sk-command-secret";
        let mut draft = default_balance_config("provider-1");
        draft.query_script.push_str(secret);
        assert_eq!(
            reject_literal_api_key(&draft, secret).unwrap_err(),
            "请使用 {{apiKey}} 变量，不要填写 API Key 明文"
        );
    }

    #[test]
    fn public_validation_result_has_no_request_or_response_fields() {
        let tested = BalanceValidationResult {
            amount: "12".into(),
            unit: "USD".into(),
            status_code: 200,
            latency_ms: 8,
        };
        let encoded = serde_json::to_string(&tested).unwrap();
        assert!(!encoded.contains("sk-command-secret"));
        assert!(!encoded.contains("authorization"));
        assert!(!encoded.contains("raw-upstream-body"));
    }
}
