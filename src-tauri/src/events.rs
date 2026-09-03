use serde::Serialize;
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestEventSummary {
    pub request_id: String,
    pub protocol: String,
    pub provider: Option<String>,
    pub status_code: Option<u16>,
    pub latency_ms: Option<u64>,
    pub bytes: u64,
    pub failure_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthEvent {
    pub endpoint_id: String,
    pub state: String,
    pub reason: Option<String>,
}

static REQUEST_EVENTS: OnceLock<Mutex<Vec<RequestEventSummary>>> = OnceLock::new();

fn request_store() -> &'static Mutex<Vec<RequestEventSummary>> {
    REQUEST_EVENTS.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn record_request(event: RequestEventSummary) {
    if let Ok(mut events) = request_store().lock() {
        events.push(event);
        if events.len() > 200 {
            let excess = events.len() - 200;
            events.drain(0..excess);
        }
    }
}

pub fn list_requests() -> Vec<RequestEventSummary> {
    request_store()
        .lock()
        .map(|events| events.iter().rev().cloned().collect())
        .unwrap_or_default()
}
