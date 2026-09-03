use crate::request_lifecycle::{ActiveRequestSnapshot, RequestLifecycleHub};
use crate::storage::request_store::{
    RequestFilterOptions, RequestLogPage, RequestLogQuery, RequestRecord, RequestStore,
};
use tauri::State;

#[tauri::command]
pub fn list_request_events(store: State<'_, RequestStore>) -> Vec<RequestRecord> {
    store.list().unwrap_or_default()
}

#[tauri::command]
pub fn query_request_events(
    query: RequestLogQuery,
    store: State<'_, RequestStore>,
) -> Result<RequestLogPage, String> {
    store.query(query).map_err(|error| error.to_string())
}

#[tauri::command]
pub fn list_request_filter_options(
    store: State<'_, RequestStore>,
) -> Result<RequestFilterOptions, String> {
    store.filter_options().map_err(|error| error.to_string())
}

#[tauri::command]
pub fn get_active_requests(hub: State<'_, RequestLifecycleHub>) -> ActiveRequestSnapshot {
    hub.snapshot()
}
