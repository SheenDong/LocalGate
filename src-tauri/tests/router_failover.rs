use axum::{Router, body::Body, response::Response, routing::any};
use bytes::Bytes;
use futures_util::{StreamExt, stream};
use localgate_lib::domain::capability::{ApiCapability, ProbeStatus};
use localgate_lib::domain::provider::{
    ModelSource, Protocol, ProviderDraft, ProviderEndpointDraft, ProviderModelDraft,
};
use localgate_lib::network::{
    client::{OutboundHttpClient, ProxyPolicy},
    monitor::ProxyState,
    proxy::{ProxyRoute, StaticProxyResolver},
};
use localgate_lib::request_lifecycle::{
    FailureStage, RequestLifecycleEvent, RequestLifecycleHub, RequestLifecyclePhase,
    RequestLifecycleSink,
};
use localgate_lib::router::{
    forwarder::{ForwardRequest, UpstreamAuth, UpstreamEndpoint, forward_request},
    listener::{RouterConfig, RouterService},
    snapshot::RoutingSnapshot,
};
use localgate_lib::storage::config_store::{ConfigStore, StoredProbeResult};
use localgate_lib::storage::credential_store::{CredentialStore, MemoryCredentialStore};
use localgate_lib::storage::request_store::RequestStore;
use reqwest::{Client, Method, StatusCode};
use std::net::SocketAddr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{Duration, sleep};

#[derive(Default)]
struct RecordingSink(Mutex<Vec<RequestLifecycleEvent>>);

impl RequestLifecycleSink for RecordingSink {
    fn publish(&self, event: &RequestLifecycleEvent) {
        self.0.lock().unwrap().push(event.clone());
    }
}

struct HistoryAwareSink {
    store: RequestStore,
    failed_after_history: AtomicBool,
}

impl RequestLifecycleSink for HistoryAwareSink {
    fn publish(&self, event: &RequestLifecycleEvent) {
        if event.phase == RequestLifecyclePhase::RequestFailed {
            let history_exists = self
                .store
                .list()
                .unwrap()
                .iter()
                .any(|record| record.request_id == event.request_id);
            self.failed_after_history
                .store(history_exists, Ordering::SeqCst);
        }
    }
}

fn lifecycle() -> (RequestLifecycleHub, std::sync::Arc<RecordingSink>) {
    let sink = std::sync::Arc::new(RecordingSink::default());
    (RequestLifecycleHub::new(sink.clone()), sink)
}

fn outbound() -> OutboundHttpClient {
    OutboundHttpClient::direct_for_tests(ProxyState::from_resolver(std::sync::Arc::new(
        StaticProxyResolver::direct(),
    )))
}

fn recorded_events(sink: &RecordingSink) -> Vec<RequestLifecycleEvent> {
    sink.0.lock().unwrap().clone()
}

async fn wait_for_phase(
    sink: &RecordingSink,
    phase: RequestLifecyclePhase,
) -> Vec<RequestLifecycleEvent> {
    for _ in 0..20 {
        let captured = recorded_events(sink);
        if captured.iter().any(|event| event.phase == phase) {
            return captured;
        }
        sleep(Duration::from_millis(25)).await;
    }
    recorded_events(sink)
}

async fn spawn_upstream(response_status: StatusCode, body: &'static str) -> SocketAddr {
    spawn_delayed_upstream(response_status, body, Duration::ZERO).await
}

async fn spawn_delayed_upstream(
    response_status: StatusCode,
    body: &'static str,
    delay: Duration,
) -> SocketAddr {
    let app = Router::new().fallback(any(move || async move {
        sleep(delay).await;
        (response_status, body)
    }));
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    addr
}

async fn spawn_non_terminating_upstream() -> SocketAddr {
    let app = Router::new().fallback(any(|| async {
        let body = stream::once(async {
            Ok::<_, std::convert::Infallible>(Bytes::from_static(b"first-chunk"))
        })
        .chain(stream::pending());
        Response::new(Body::from_stream(body))
    }));
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    addr
}

async fn spawn_proxy_response(
    body: &'static str,
    reached: std::sync::Arc<AtomicBool>,
) -> SocketAddr {
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        let mut buffer = [0u8; 1024];
        while !request.windows(4).any(|window| window == b"\r\n\r\n") {
            let count = stream.read(&mut buffer).await.unwrap();
            if count == 0 {
                break;
            }
            request.extend_from_slice(&buffer[..count]);
        }
        reached.store(true, Ordering::SeqCst);
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        stream.write_all(response.as_bytes()).await.unwrap();
    });
    address
}

fn endpoint(id: &str, addr: SocketAddr, priority: u16) -> UpstreamEndpoint {
    UpstreamEndpoint {
        id: id.into(),
        provider_id: id.into(),
        provider_name: format!("{id} name"),
        base_url: format!("http://{addr}"),
        full_url: false,
        proxy_policy: ProxyPolicy::Direct,
        api_key: None,
        priority,
        auth: UpstreamAuth::Bearer,
        capabilities: Vec::new(),
        provider_order: 0,
    }
}

#[tokio::test]
async fn listener_emits_started_selected_and_finished_without_leaking_active_state() {
    let upstream = spawn_delayed_upstream(
        StatusCode::OK,
        r#"{"output":"ok"}"#,
        Duration::from_millis(50),
    )
    .await;
    let (events, sink) = lifecycle();
    let router = RouterService::start(RouterConfig {
        listen_addr: "127.0.0.1:0".parse().unwrap(),
        image_root: std::env::temp_dir(),
        endpoints: vec![endpoint("provider-a:OpenAi", upstream, 1)],
        protocol: "openai".into(),
        request_store: RequestStore::open_in_memory().unwrap(),
        lifecycle: events.clone(),
        outbound: outbound(),
    })
    .await
    .unwrap();

    let response = Client::new()
        .post(format!("http://{}/v1/responses", router.local_addr()))
        .header("user-agent", "codex-cli")
        .body(r#"{"model":"gpt-5.6-sol"}"#)
        .send()
        .await
        .unwrap();
    let _ = response.bytes().await.unwrap();

    let phases: Vec<_> = recorded_events(&sink)
        .iter()
        .map(|event| event.phase)
        .collect();
    assert_eq!(
        phases,
        vec![
            RequestLifecyclePhase::RequestStarted,
            RequestLifecyclePhase::RouteSelected,
            RequestLifecyclePhase::UpstreamResponded,
            RequestLifecyclePhase::RequestFinished,
        ]
    );
    let selected = recorded_events(&sink)
        .into_iter()
        .find(|event| event.phase == RequestLifecyclePhase::RouteSelected)
        .expect("route selected event");
    let ingress = selected.ingress_latency_ms.expect("ingress latency");
    let upstream = selected.upstream_latency_ms;
    assert!(ingress < upstream.unwrap_or(u64::MAX));
    assert!(events.snapshot().requests.is_empty());
    router.shutdown().await;
}

#[tokio::test]
async fn listener_emits_selected_only_for_final_accepted_failover_provider() {
    let fallback = spawn_upstream(StatusCode::OK, "from-b").await;
    let rate_limited = spawn_upstream(StatusCode::TOO_MANY_REQUESTS, "from-a").await;
    let (events, sink) = lifecycle();
    let router = RouterService::start(RouterConfig {
        listen_addr: "127.0.0.1:0".parse().unwrap(),
        image_root: std::env::temp_dir(),
        endpoints: vec![
            endpoint("provider-a:OpenAi", rate_limited, 1),
            endpoint("provider-b:OpenAi", fallback, 2),
        ],
        protocol: "openai".into(),
        request_store: RequestStore::open_in_memory().unwrap(),
        lifecycle: events.clone(),
        outbound: outbound(),
    })
    .await
    .unwrap();

    let response = Client::new()
        .get(format!("http://{}/v1/models", router.local_addr()))
        .header("user-agent", "codex-cli")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.text().await.unwrap(), "from-b");

    let captured = recorded_events(&sink);
    let phases: Vec<_> = captured.iter().map(|event| event.phase).collect();
    assert_eq!(
        phases,
        vec![
            RequestLifecyclePhase::RequestStarted,
            RequestLifecyclePhase::RouteSelected,
            RequestLifecyclePhase::UpstreamResponded,
            RequestLifecyclePhase::RequestFinished,
        ]
    );
    let selected: Vec<_> = captured
        .iter()
        .filter(|event| event.phase == RequestLifecyclePhase::RouteSelected)
        .filter_map(|event| event.provider_id.as_deref())
        .collect();
    assert_eq!(selected, vec!["provider-b"]);
    assert!(events.snapshot().requests.is_empty());
    router.shutdown().await;
}

#[tokio::test]
async fn listener_marks_dropped_response_body_as_stream_failure_without_snapshot_leak() {
    let upstream = spawn_non_terminating_upstream().await;
    let (events, sink) = lifecycle();
    let router = RouterService::start(RouterConfig {
        listen_addr: "127.0.0.1:0".parse().unwrap(),
        image_root: std::env::temp_dir(),
        endpoints: vec![endpoint("provider-a:OpenAi", upstream, 1)],
        protocol: "openai".into(),
        request_store: RequestStore::open_in_memory().unwrap(),
        lifecycle: events.clone(),
        outbound: outbound(),
    })
    .await
    .unwrap();

    let mut downstream = TcpStream::connect(router.local_addr()).await.unwrap();
    downstream.write_all(
        b"GET /v1/models HTTP/1.1\r\nHost: localhost\r\nUser-Agent: codex-cli\r\nConnection: close\r\n\r\n",
    ).await.unwrap();
    let mut response_prefix = [0u8; 512];
    let bytes_read = downstream.read(&mut response_prefix).await.unwrap();
    assert!(String::from_utf8_lossy(&response_prefix[..bytes_read]).contains("200 OK"));
    drop(downstream);

    let captured = wait_for_phase(&sink, RequestLifecyclePhase::RequestFailed).await;
    let phases: Vec<_> = captured.iter().map(|event| event.phase).collect();
    assert_eq!(
        phases,
        vec![
            RequestLifecyclePhase::RequestStarted,
            RequestLifecyclePhase::RouteSelected,
            RequestLifecyclePhase::UpstreamResponded,
            RequestLifecyclePhase::RequestFailed,
        ]
    );
    let failed = captured
        .iter()
        .find(|event| event.phase == RequestLifecyclePhase::RequestFailed)
        .unwrap();
    assert_eq!(failed.failure_stage, Some(FailureStage::Stream));
    assert!(events.snapshot().requests.is_empty());
    router.shutdown().await;
}

#[tokio::test]
async fn retryable_status_fails_over_but_ordinary_client_error_does_not() {
    let healthy_addr = spawn_upstream(StatusCode::OK, "from-b").await;
    let rate_limited_addr = spawn_upstream(StatusCode::TOO_MANY_REQUESTS, "from-a").await;
    let client_error_addr = spawn_upstream(StatusCode::BAD_REQUEST, "bad-request").await;
    let client = outbound();
    let request = || ForwardRequest {
        method: Method::GET,
        path_and_query: "/v1/models".into(),
        headers: Default::default(),
        body: Vec::new(),
    };

    let failover = forward_request(
        &client,
        &[
            endpoint("a", rate_limited_addr, 1),
            endpoint("b", healthy_addr, 2),
        ],
        request(),
    )
    .await
    .unwrap();
    assert_eq!(failover.status, StatusCode::OK);
    assert_eq!(failover.upstream_id, "b");

    let ordinary = forward_request(
        &client,
        &[
            endpoint("a", client_error_addr, 1),
            endpoint("b", healthy_addr, 2),
        ],
        request(),
    )
    .await
    .unwrap();
    assert_eq!(ordinary.status, StatusCode::BAD_REQUEST);
    assert_eq!(ordinary.upstream_id, "a");
}

#[tokio::test]
async fn mixed_provider_proxy_policies_follow_each_candidate() {
    let unavailable = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap()
        .local_addr()
        .unwrap();
    let proxy_reached = std::sync::Arc::new(AtomicBool::new(false));
    let proxy = spawn_proxy_response("from-system-proxy", proxy_reached.clone()).await;
    let client =
        OutboundHttpClient::direct_for_tests(ProxyState::from_resolver(std::sync::Arc::new(
            StaticProxyResolver::new(vec![ProxyRoute::Http(format!("http://{proxy}"))]).unwrap(),
        )));
    let mut direct = endpoint("direct-provider", unavailable, 1);
    direct.proxy_policy = ProxyPolicy::Direct;
    let mut system = endpoint("system-provider", unavailable, 2);
    system.proxy_policy = ProxyPolicy::System;

    let response = forward_request(
        &client,
        &[direct, system],
        ForwardRequest {
            method: Method::GET,
            path_and_query: "/v1/models".into(),
            headers: Default::default(),
            body: Vec::new(),
        },
    )
    .await
    .unwrap();

    assert_eq!(response.upstream_id, "system-provider");
    assert_eq!(response.body, b"from-system-proxy");
    assert!(proxy_reached.load(Ordering::SeqCst));
}

#[tokio::test]
async fn all_upstreams_return_redacted_503_with_retry_metadata() {
    let first_refused_addr = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap()
        .local_addr()
        .unwrap();
    let last_refused_addr = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap()
        .local_addr()
        .unwrap();
    let (events, sink) = lifecycle();
    let request_store = RequestStore::open_in_memory().unwrap();
    let router = RouterService::start(RouterConfig {
        listen_addr: SocketAddr::from(([127, 0, 0, 1], 0)),
        image_root: std::env::temp_dir(),
        endpoints: vec![
            UpstreamEndpoint {
                id: "first-provider".into(),
                provider_id: "first-provider".into(),
                provider_name: "First Provider".into(),
                base_url: format!("http://{first_refused_addr}"),
                full_url: false,
                proxy_policy: ProxyPolicy::Direct,
                api_key: None,
                priority: 1,
                auth: UpstreamAuth::Bearer,
                capabilities: Vec::new(),
                provider_order: 0,
            },
            UpstreamEndpoint {
                id: "secret-provider".into(),
                provider_id: "secret-provider".into(),
                provider_name: "Secret Provider".into(),
                base_url: format!("http://{last_refused_addr}"),
                full_url: false,
                proxy_policy: ProxyPolicy::Direct,
                api_key: Some("do-not-echo".into()),
                priority: 2,
                auth: UpstreamAuth::Bearer,
                capabilities: Vec::new(),
                provider_order: 1,
            },
        ],
        protocol: "openai".into(),
        request_store: request_store.clone(),
        lifecycle: events.clone(),
        outbound: outbound(),
    })
    .await
    .unwrap();
    let response = Client::new()
        .get(format!("http://{}/v1/models", router.local_addr()))
        .send()
        .await
        .unwrap();
    let status = response.status();
    let retry_after = response.headers().get("retry-after").cloned();
    let request_id_present = response.headers().get("x-llm-router-request-id").is_some();
    let body = response.text().await.unwrap();
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(retry_after.unwrap().to_str().unwrap(), "30");
    assert!(request_id_present);
    assert!(!body.contains("do-not-echo"));
    let record = request_store.list().unwrap().into_iter().next().unwrap();
    assert_eq!(record.provider_name.as_deref(), Some("Secret Provider"));
    assert_eq!(record.provider_id.as_deref(), Some("secret-provider"));
    let captured = recorded_events(&sink);
    let phases: Vec<_> = captured.iter().map(|event| event.phase).collect();
    assert_eq!(
        phases,
        vec![
            RequestLifecyclePhase::RequestStarted,
            RequestLifecyclePhase::RequestFailed,
        ]
    );
    let failed = captured
        .iter()
        .find(|event| event.phase == RequestLifecyclePhase::RequestFailed)
        .unwrap();
    assert_eq!(failed.failure_stage, Some(FailureStage::Routing));
    assert!(events.snapshot().requests.is_empty());
    router.shutdown().await;
}

#[tokio::test]
async fn routing_failure_history_is_visible_when_terminal_event_is_published() {
    let store = RequestStore::open_in_memory().unwrap();
    let sink = std::sync::Arc::new(HistoryAwareSink {
        store: store.clone(),
        failed_after_history: AtomicBool::new(false),
    });
    let router = RouterService::start(RouterConfig {
        listen_addr: "127.0.0.1:0".parse().unwrap(),
        image_root: std::env::temp_dir(),
        endpoints: Vec::new(),
        protocol: "openai".into(),
        request_store: store,
        lifecycle: RequestLifecycleHub::new(sink.clone()),
        outbound: outbound(),
    })
    .await
    .unwrap();

    let response = Client::new()
        .get(format!("http://{}/v1/models", router.local_addr()))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(sink.failed_after_history.load(Ordering::SeqCst));
    router.shutdown().await;
}

#[tokio::test]
async fn connection_refusal_reaches_next_endpoint_before_response_commit() {
    let healthy_addr = spawn_upstream(StatusCode::OK, "from-b").await;
    let refused_addr = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap()
        .local_addr()
        .unwrap();
    let endpoints = vec![
        endpoint("a", refused_addr, 1),
        endpoint("b", healthy_addr, 2),
    ];
    let response = forward_request(
        &outbound(),
        &endpoints,
        ForwardRequest {
            method: Method::GET,
            path_and_query: "/health".into(),
            headers: Default::default(),
            body: Vec::new(),
        },
    )
    .await
    .unwrap();

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.body, b"from-b");
    assert_eq!(response.upstream_id, "b");
}

#[tokio::test]
async fn listener_uses_reloaded_endpoints_without_rebinding_the_port() {
    let upstream = spawn_upstream(StatusCode::OK, "reloaded").await;
    let router = RouterService::start(RouterConfig {
        listen_addr: "127.0.0.1:0".parse().unwrap(),
        image_root: std::env::temp_dir(),
        endpoints: Vec::new(),
        protocol: "openai".into(),
        request_store: RequestStore::open_in_memory().unwrap(),
        lifecycle: RequestLifecycleHub::noop(),
        outbound: outbound(),
    })
    .await
    .unwrap();
    let url = format!("http://{}/v1/models", router.local_addr());
    assert_eq!(
        reqwest::get(&url).await.unwrap().status(),
        StatusCode::SERVICE_UNAVAILABLE
    );

    router.set_endpoints(vec![endpoint("upstream", upstream, 1)]);

    let response = reqwest::get(&url).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.text().await.unwrap(), "reloaded");
    router.shutdown().await;
}

#[tokio::test]
async fn anthropic_endpoint_uses_x_api_key_instead_of_bearer_authorization() {
    let app = Router::new().fallback(any(|headers: axum::http::HeaderMap| async move {
        let api_key = headers
            .get("x-api-key")
            .and_then(|value| value.to_str().ok())
            .unwrap_or("");
        let authorization = headers
            .get("authorization")
            .and_then(|value| value.to_str().ok())
            .unwrap_or("");
        format!("{api_key}|{authorization}")
    }));
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let mut anthropic = endpoint("anthropic", addr, 1);
    anthropic.api_key = Some("secret".into());
    anthropic.auth = UpstreamAuth::AnthropicApiKey;

    let response = forward_request(
        &outbound(),
        &[anthropic],
        ForwardRequest {
            method: Method::GET,
            path_and_query: "/v1/messages".into(),
            headers: Default::default(),
            body: Vec::new(),
        },
    )
    .await
    .unwrap();

    assert_eq!(response.body, b"secret|");
}

#[tokio::test]
async fn forwarder_rebuilds_host_header_for_upstream_url() {
    let app = Router::new().fallback(any(|headers: axum::http::HeaderMap| async move {
        headers
            .get("host")
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .to_string()
    }));
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let response = forward_request(
        &outbound(),
        &[endpoint("host", addr, 1)],
        ForwardRequest {
            method: Method::GET,
            path_and_query: "/v1/models".into(),
            headers: [("host".parse().unwrap(), "127.0.0.1:8317".parse().unwrap())]
                .into_iter()
                .collect(),
            body: Vec::new(),
        },
    )
    .await
    .unwrap();
    assert_eq!(response.body, addr.to_string().as_bytes());
}

#[tokio::test]
async fn versioned_base_url_does_not_duplicate_the_v1_path_prefix() {
    let app = Router::new().fallback(any(
        |uri: axum::http::Uri| async move { uri.path().to_string() },
    ));
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let mut upstream = endpoint("versioned", addr, 1);
    upstream.base_url = format!("http://{addr}/v1");

    let response = forward_request(
        &outbound(),
        &[upstream],
        ForwardRequest {
            method: Method::GET,
            path_and_query: "/v1/responses".into(),
            headers: Default::default(),
            body: Vec::new(),
        },
    )
    .await
    .unwrap();

    assert_eq!(response.body, b"/v1/responses");
}

#[tokio::test]
async fn snapshot_includes_declared_models_and_fails_over_to_verified_provider() {
    let rejected = spawn_upstream(StatusCode::SERVICE_UNAVAILABLE, "must-not-hit").await;
    let accepted = spawn_upstream(StatusCode::OK, "from-verified").await;
    let store = ConfigStore::open_in_memory().unwrap();
    for (id, address, priority, model_probe) in [
        ("provider-a", rejected, 1, false),
        ("provider-b", accepted, 2, true),
    ] {
        store
            .save_provider(
                id,
                &ProviderDraft {
                    name: id.into(),
                    website_url: String::new(),
                    base_url: String::new(),
                    full_url: false,
                    use_system_proxy: false,
                    endpoints: vec![ProviderEndpointDraft {
                        protocol: Protocol::OpenAi,
                        base_url: format!("http://{address}/v1"),
                        priority,
                        enabled: true,
                    }],
                    models: vec![ProviderModelDraft {
                        protocol: Protocol::OpenAi,
                        id: "gpt-5.6-sol".into(),
                        source: ModelSource::Discovered,
                    }],
                },
            )
            .unwrap();
        store
            .save_endpoint_probe(&StoredProbeResult {
                provider_id: id.into(),
                capability: ApiCapability::OpenAiResponses,
                model_id: None,
                status: ProbeStatus::Success,
                verified_at: 1,
                detail: None,
            })
            .unwrap();
        if model_probe {
            store
                .save_model_probe(&StoredProbeResult {
                    provider_id: id.into(),
                    capability: ApiCapability::OpenAiResponses,
                    model_id: Some("gpt-5.6-sol".into()),
                    status: ProbeStatus::Success,
                    verified_at: 1,
                    detail: None,
                })
                .unwrap();
        }
    }
    let credentials = MemoryCredentialStore::default();
    credentials.put("provider-a", "a-secret").unwrap();
    credentials.put("provider-b", "b-secret").unwrap();
    let snapshot = std::sync::Arc::new(RoutingSnapshot::build(&store, &credentials, 1));
    assert_eq!(
        snapshot.candidate_ids(ApiCapability::OpenAiResponses, "gpt-5.6-sol"),
        vec!["provider-a", "provider-b"]
    );

    let router = RouterService::start(RouterConfig {
        listen_addr: "127.0.0.1:0".parse().unwrap(),
        image_root: std::env::temp_dir(),
        endpoints: Vec::new(),
        protocol: "openai".into(),
        request_store: RequestStore::open_in_memory().unwrap(),
        lifecycle: RequestLifecycleHub::noop(),
        outbound: outbound(),
    })
    .await
    .unwrap();
    router.set_snapshot(snapshot);
    let response = Client::new()
        .post(format!("http://{}/v1/responses", router.local_addr()))
        .body(r#"{"model":"gpt-5.6-sol","input":"ping"}"#)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.text().await.unwrap(), "from-verified");
    router.shutdown().await;
}

#[tokio::test]
async fn snapshot_without_a_model_candidate_returns_protocol_consistent_error() {
    let store = ConfigStore::open_in_memory().unwrap();
    let credentials = MemoryCredentialStore::default();
    let snapshot = std::sync::Arc::new(RoutingSnapshot::build(&store, &credentials, 1));
    let router = RouterService::start(RouterConfig {
        listen_addr: "127.0.0.1:0".parse().unwrap(),
        image_root: std::env::temp_dir(),
        endpoints: Vec::new(),
        protocol: "anthropic".into(),
        request_store: RequestStore::open_in_memory().unwrap(),
        lifecycle: RequestLifecycleHub::noop(),
        outbound: outbound(),
    })
    .await
    .unwrap();
    router.set_snapshot(snapshot);
    let response = Client::new()
        .post(format!("http://{}/v1/messages", router.local_addr()))
        .body(r#"{"model":"gpt-5.6-sol","messages":[]}"#)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body: serde_json::Value = serde_json::from_str(&response.text().await.unwrap()).unwrap();
    assert_eq!(body["type"], "error");
    assert_eq!(body["error"]["type"], "localgate_no_route");
    assert_eq!(body["error"]["model"], "gpt-5.6-sol");
    router.shutdown().await;
}
