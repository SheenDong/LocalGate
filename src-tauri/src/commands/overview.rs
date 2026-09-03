use crate::commands::providers::ProviderRegistry;
use crate::router::runtime::RouterRuntimeState;
use serde::Serialize;
use tauri::State;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverviewSnapshot {
    pub router_running: bool,
    pub router_status: String,
    pub openai_addr: String,
    pub anthropic_addr: String,
    pub available_endpoints: u32,
    pub total_endpoints: u32,
}

#[tauri::command]
pub fn get_overview(
    registry: State<'_, ProviderRegistry>,
    runtime: State<'_, RouterRuntimeState>,
) -> OverviewSnapshot {
    let total_endpoints = registry
        .0
        .lock()
        .ok()
        .and_then(|store| store.list_providers().ok())
        .map(|providers| {
            providers
                .into_iter()
                .filter(|provider| provider.enabled)
                .flat_map(|provider| provider.endpoints)
                .filter(|endpoint| endpoint.enabled)
                .count() as u32
        })
        .unwrap_or(0);
    OverviewSnapshot {
        router_running: runtime.is_running(),
        router_status: match runtime.status() {
            crate::router::runtime::RouterStatus::Running => "running".into(),
            crate::router::runtime::RouterStatus::Stopped => "stopped".into(),
            crate::router::runtime::RouterStatus::Failed => "failed".into(),
        },
        openai_addr: "127.0.0.1:8317".into(),
        anthropic_addr: "127.0.0.1:8318".into(),
        available_endpoints: total_endpoints,
        total_endpoints,
    }
}
