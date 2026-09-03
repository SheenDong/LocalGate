use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

pub const REQUEST_LIFECYCLE_EVENT: &str = "localgate://request-lifecycle";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestLifecyclePhase {
    RequestStarted,
    RouteSelected,
    UpstreamResponded,
    RequestFinished,
    RequestFailed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureStage {
    Ingress,
    Routing,
    Upstream,
    Stream,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestLifecycleEvent {
    pub sequence: u64,
    pub occurred_at: String,
    pub request_id: String,
    pub phase: RequestLifecyclePhase,
    pub client: Option<String>,
    pub protocol: String,
    pub provider_id: Option<String>,
    pub model: Option<String>,
    pub status_code: Option<u16>,
    pub failure_stage: Option<FailureStage>,
    pub failure_reason: Option<String>,
    pub ingress_latency_ms: Option<u64>,
    pub upstream_latency_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveRequestSnapshot {
    pub cursor: u64,
    pub requests: Vec<RequestLifecycleEvent>,
}

pub trait RequestLifecycleSink: Send + Sync {
    fn publish(&self, event: &RequestLifecycleEvent);
}

pub struct NoopRequestLifecycleSink;

impl RequestLifecycleSink for NoopRequestLifecycleSink {
    fn publish(&self, _event: &RequestLifecycleEvent) {}
}

#[derive(Clone)]
pub struct RequestLifecycleHub {
    inner: Arc<HubInner>,
}

struct HubInner {
    next_sequence: AtomicU64,
    active: Mutex<HashMap<String, RequestLifecycleEvent>>,
    sink: Arc<dyn RequestLifecycleSink>,
}

pub struct RequestLifecycleDraft {
    request_id: String,
    phase: RequestLifecyclePhase,
    client: Option<String>,
    protocol: String,
    provider_id: Option<String>,
    model: Option<String>,
    status_code: Option<u16>,
    failure_stage: Option<FailureStage>,
    failure_reason: Option<String>,
    ingress_latency_ms: Option<u64>,
    upstream_latency_ms: Option<u64>,
}

impl RequestLifecycleHub {
    pub fn new(sink: Arc<dyn RequestLifecycleSink>) -> Self {
        Self {
            inner: Arc::new(HubInner {
                next_sequence: AtomicU64::new(0),
                active: Mutex::new(HashMap::new()),
                sink,
            }),
        }
    }

    pub fn noop() -> Self {
        Self::new(Arc::new(NoopRequestLifecycleSink))
    }

    pub fn publish(&self, draft: RequestLifecycleDraft) -> RequestLifecycleEvent {
        let sequence = self.inner.next_sequence.fetch_add(1, Ordering::SeqCst) + 1;
        let event = draft.into_event(sequence, unix_millis());
        {
            let mut active = self.inner.active.lock().unwrap();
            match event.phase {
                RequestLifecyclePhase::RequestStarted
                | RequestLifecyclePhase::RouteSelected
                | RequestLifecyclePhase::UpstreamResponded => {
                    active.insert(event.request_id.clone(), event.clone());
                }
                RequestLifecyclePhase::RequestFinished | RequestLifecyclePhase::RequestFailed => {
                    active.remove(&event.request_id);
                }
            }
        }
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.inner.sink.publish(&event);
        }));
        event
    }

    pub fn snapshot(&self) -> ActiveRequestSnapshot {
        let cursor = self.inner.next_sequence.load(Ordering::SeqCst);
        let mut requests: Vec<_> = self
            .inner
            .active
            .lock()
            .unwrap()
            .values()
            .cloned()
            .collect();
        requests.sort_by_key(|request| request.sequence);
        ActiveRequestSnapshot { cursor, requests }
    }
}

impl RequestLifecycleDraft {
    pub fn started(
        request_id: impl Into<String>,
        client: impl Into<String>,
        protocol: impl Into<String>,
        model: Option<String>,
    ) -> Self {
        Self {
            request_id: request_id.into(),
            phase: RequestLifecyclePhase::RequestStarted,
            client: Some(client.into()),
            protocol: protocol.into(),
            provider_id: None,
            model,
            status_code: None,
            failure_stage: None,
            failure_reason: None,
            ingress_latency_ms: None,
            upstream_latency_ms: None,
        }
    }

    pub fn selected(
        request_id: impl Into<String>,
        client: impl Into<String>,
        protocol: impl Into<String>,
        provider_id: impl Into<String>,
        model: Option<String>,
        ingress_latency_ms: u64,
    ) -> Self {
        Self {
            request_id: request_id.into(),
            phase: RequestLifecyclePhase::RouteSelected,
            client: Some(client.into()),
            protocol: protocol.into(),
            provider_id: Some(provider_id.into()),
            model,
            status_code: None,
            failure_stage: None,
            failure_reason: None,
            ingress_latency_ms: Some(ingress_latency_ms),
            upstream_latency_ms: None,
        }
    }

    pub fn upstream_responded(
        request_id: impl Into<String>,
        client: impl Into<String>,
        protocol: impl Into<String>,
        provider_id: impl Into<String>,
        model: Option<String>,
        ingress_latency_ms: u64,
        upstream_latency_ms: u64,
    ) -> Self {
        Self {
            request_id: request_id.into(),
            phase: RequestLifecyclePhase::UpstreamResponded,
            client: Some(client.into()),
            protocol: protocol.into(),
            provider_id: Some(provider_id.into()),
            model,
            status_code: None,
            failure_stage: None,
            failure_reason: None,
            ingress_latency_ms: Some(ingress_latency_ms),
            upstream_latency_ms: Some(upstream_latency_ms),
        }
    }

    pub fn finished(
        request_id: impl Into<String>,
        client: impl Into<String>,
        protocol: impl Into<String>,
        provider_id: Option<String>,
        status_code: Option<u16>,
    ) -> Self {
        Self {
            request_id: request_id.into(),
            phase: RequestLifecyclePhase::RequestFinished,
            client: Some(client.into()),
            protocol: protocol.into(),
            provider_id,
            model: None,
            status_code,
            failure_stage: None,
            failure_reason: None,
            ingress_latency_ms: None,
            upstream_latency_ms: None,
        }
    }

    pub fn failed(
        request_id: impl Into<String>,
        client: Option<String>,
        protocol: impl Into<String>,
        provider_id: Option<String>,
        stage: FailureStage,
    ) -> Self {
        Self {
            request_id: request_id.into(),
            phase: RequestLifecyclePhase::RequestFailed,
            client,
            protocol: protocol.into(),
            provider_id,
            model: None,
            status_code: None,
            failure_stage: Some(stage),
            failure_reason: Some(failure_reason(stage).into()),
            ingress_latency_ms: None,
            upstream_latency_ms: None,
        }
    }

    fn into_event(self, sequence: u64, occurred_at: String) -> RequestLifecycleEvent {
        RequestLifecycleEvent {
            sequence,
            occurred_at,
            request_id: self.request_id,
            phase: self.phase,
            client: self.client,
            protocol: self.protocol,
            provider_id: self.provider_id,
            model: self.model,
            status_code: self.status_code,
            failure_stage: self.failure_stage,
            failure_reason: self.failure_reason,
            ingress_latency_ms: self.ingress_latency_ms,
            upstream_latency_ms: self.upstream_latency_ms,
        }
    }
}

fn failure_reason(stage: FailureStage) -> &'static str {
    match stage {
        FailureStage::Ingress => "请求接入失败",
        FailureStage::Routing => "路由选择失败",
        FailureStage::Upstream => "上游请求失败",
        FailureStage::Stream => "响应流未完整结束",
    }
}

fn unix_millis() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis().to_string())
        .unwrap_or_else(|_| "0".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct RecordingSink(Mutex<Vec<RequestLifecycleEvent>>);

    impl RequestLifecycleSink for RecordingSink {
        fn publish(&self, event: &RequestLifecycleEvent) {
            self.0.lock().unwrap().push(event.clone());
        }
    }

    #[test]
    fn sequences_events_and_removes_terminal_requests_from_snapshot() {
        let sink = Arc::new(RecordingSink::default());
        let hub = RequestLifecycleHub::new(sink.clone());

        let started = hub.publish(RequestLifecycleDraft::started(
            "r-1",
            "Codex",
            "openai",
            Some("gpt-5.6-sol".into()),
        ));
        let selected = hub.publish(RequestLifecycleDraft::selected(
            "r-1",
            "Codex",
            "openai",
            "provider-a",
            Some("gpt-5.6-sol".into()),
            12,
        ));
        assert!(selected.sequence > started.sequence);
        assert_eq!(selected.ingress_latency_ms, Some(12));
        assert_eq!(
            hub.snapshot().requests[0].provider_id.as_deref(),
            Some("provider-a")
        );

        let responded = hub.publish(RequestLifecycleDraft::upstream_responded(
            "r-1",
            "Codex",
            "openai",
            "provider-a",
            Some("gpt-5.6-sol".into()),
            12,
            240,
        ));
        assert_eq!(responded.upstream_latency_ms, Some(240));
        assert_eq!(
            hub.snapshot().requests[0].phase,
            RequestLifecyclePhase::UpstreamResponded
        );

        hub.publish(RequestLifecycleDraft::finished(
            "r-1",
            "Codex",
            "openai",
            Some("provider-a".into()),
            Some(200),
        ));
        assert!(hub.snapshot().requests.is_empty());

        let json = serde_json::to_string(&sink.0.lock().unwrap().as_slice()).unwrap();
        assert!(!json.contains("authorization"));
        assert!(!json.contains("prompt"));
        assert!(!json.contains("providerEndpoint"));
    }

    struct PanickingSink;

    impl RequestLifecycleSink for PanickingSink {
        fn publish(&self, _event: &RequestLifecycleEvent) {
            panic!("sink panic must not escape publish");
        }
    }

    #[test]
    fn maps_failure_stage_to_fixed_public_reason() {
        let sink = Arc::new(RecordingSink::default());
        let hub = RequestLifecycleHub::new(sink.clone());

        let cases = [
            (FailureStage::Ingress, "请求接入失败"),
            (FailureStage::Routing, "路由选择失败"),
            (FailureStage::Upstream, "上游请求失败"),
            (FailureStage::Stream, "响应流未完整结束"),
        ];

        for (index, (stage, expected_reason)) in cases.into_iter().enumerate() {
            let failed = hub.publish(RequestLifecycleDraft::failed(
                format!("r-{index}"),
                Some("Codex".into()),
                "openai",
                Some("provider-a".into()),
                stage,
            ));

            assert_eq!(failed.failure_stage, Some(stage));
            assert_eq!(failed.failure_reason.as_deref(), Some(expected_reason));
        }

        assert_eq!(hub.snapshot().cursor, cases.len() as u64);
        assert!(hub.snapshot().requests.is_empty());
    }

    #[test]
    fn sink_panic_does_not_escape_publish() {
        let hub = RequestLifecycleHub::new(Arc::new(PanickingSink));

        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            hub.publish(RequestLifecycleDraft::started(
                "r-1", "Codex", "openai", None,
            ));
        }));

        assert!(result.is_ok());
        assert_eq!(hub.snapshot().cursor, 1);
    }
}
