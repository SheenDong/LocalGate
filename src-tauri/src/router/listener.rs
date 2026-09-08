use crate::domain::capability::ApiCapability;
use crate::domain::provider::Protocol;
use crate::images::{IMAGE_MODEL, ImageGenerationArgs, ImageService, mcp_tool_schema};
use crate::network::client::OutboundHttpClient;
use crate::request_lifecycle::{FailureStage, RequestLifecycleDraft, RequestLifecycleHub};
use crate::request_metrics::{ResponseObservation, metadata};
use crate::router::forwarder::{UpstreamEndpoint, forward_stream_observed_with_health};
use crate::router::health_registry::RouteHealthRegistry;
use crate::router::snapshot::RoutingSnapshot;
use crate::storage::request_store::{RequestStore, record_from_parts};
use axum::{
    Json, Router,
    body::{Body, to_bytes},
    extract::State,
    http::{HeaderMap, HeaderValue, Request, StatusCode, header::CONTENT_LENGTH},
    response::{IntoResponse, Response},
    routing::{any, post},
};
use bytes::Bytes;
use futures_util::{Stream, StreamExt};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, RwLock, mpsc};
use std::time::Instant;
use tokio::{net::TcpListener, sync::oneshot, task::JoinHandle};

#[derive(Clone)]
pub struct RouterConfig {
    pub listen_addr: SocketAddr,
    pub image_root: std::path::PathBuf,
    pub endpoints: Vec<UpstreamEndpoint>,
    pub protocol: String,
    pub request_store: RequestStore,
    pub lifecycle: RequestLifecycleHub,
    pub outbound: OutboundHttpClient,
}

#[derive(Clone)]
struct ListenerState {
    client: OutboundHttpClient,
    endpoints: Arc<RwLock<Vec<UpstreamEndpoint>>>,
    protocol: String,
    request_store: RequestStore,
    lifecycle: RequestLifecycleHub,
    snapshot: Arc<RwLock<Option<Arc<RoutingSnapshot>>>>,
    health: RouteHealthRegistry,
    // Last successful provider per model. When Owner is off, traffic stays
    // with the current healthy provider instead of drifting back to rank 1.
    affinity: Arc<Mutex<HashMap<String, String>>>,
    image: ImageService,
}

pub struct RouterService {
    shutdown: Option<oneshot::Sender<()>>,
    task: JoinHandle<()>,
    listen_addr: SocketAddr,
    endpoints: Arc<RwLock<Vec<UpstreamEndpoint>>>,
    snapshot: Arc<RwLock<Option<Arc<RoutingSnapshot>>>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouterServiceExit {
    pub protocol: String,
    pub error: Option<String>,
}

impl RouterService {
    pub async fn start(config: RouterConfig) -> Result<Self, std::io::Error> {
        Self::start_with_exit_reporter(config, None).await
    }

    pub(crate) async fn start_with_exit_reporter(
        config: RouterConfig,
        exit_reporter: Option<mpsc::Sender<RouterServiceExit>>,
    ) -> Result<Self, std::io::Error> {
        let listener = TcpListener::bind(config.listen_addr).await?;
        let listen_addr = listener.local_addr()?;
        let endpoints = Arc::new(RwLock::new(config.endpoints));
        let snapshot = Arc::new(RwLock::new(None));
        let health = RouteHealthRegistry::default();
        let affinity = Arc::new(Mutex::new(HashMap::new()));
        let protocol = config.protocol.clone();
        let state = ListenerState {
            client: config.outbound.clone(),
            endpoints: endpoints.clone(),
            protocol: config.protocol,
            request_store: config.request_store.clone(),
            lifecycle: config.lifecycle.clone(),
            snapshot: snapshot.clone(),
            health: health.clone(),
            affinity: affinity.clone(),
            image: ImageService::new(
                snapshot.clone(),
                config.request_store.clone(),
                config.lifecycle.clone(),
                config.outbound.clone(),
                config.image_root.clone(),
            ),
        };
        let app = Router::new()
            .route("/mcp", post(handle_mcp))
            .fallback(any(handle_request))
            .with_state(state);
        let (shutdown_tx, shutdown_rx) = oneshot::channel();
        let task = tokio::spawn(async move {
            let result = axum::serve(listener, app)
                .with_graceful_shutdown(async {
                    let _ = shutdown_rx.await;
                })
                .await;
            if let Some(exit_reporter) = exit_reporter {
                let _ = exit_reporter.send(RouterServiceExit {
                    protocol,
                    error: result.err().map(|error| error.to_string()),
                });
            }
        });
        Ok(Self {
            shutdown: Some(shutdown_tx),
            task,
            listen_addr,
            endpoints,
            snapshot,
        })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.listen_addr
    }

    pub fn set_endpoints(&self, endpoints: Vec<UpstreamEndpoint>) {
        if let Ok(mut current) = self.endpoints.write() {
            *current = endpoints;
        }
    }

    pub fn set_snapshot(&self, snapshot: Arc<RoutingSnapshot>) {
        if let Ok(mut current) = self.snapshot.write() {
            *current = Some(snapshot);
        }
    }

    pub fn snapshot(&self) -> Option<Arc<RoutingSnapshot>> {
        self.snapshot
            .read()
            .ok()
            .and_then(|snapshot| snapshot.clone())
    }

    pub async fn shutdown(mut self) {
        if let Some(sender) = self.shutdown.take() {
            let _ = sender.send(());
        }
        let _ = self.task.await;
    }
}

async fn handle_mcp(
    State(state): State<ListenerState>,
    headers: HeaderMap,
    Json(payload): Json<serde_json::Value>,
) -> Response {
    if let Some(origin) = headers
        .get(axum::http::header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        && !origin.is_empty()
        && origin != "tauri://localhost"
        && !origin.starts_with("http://localhost")
        && !origin.starts_with("http://127.0.0.1")
    {
        return (StatusCode::FORBIDDEN, "拒绝非本机来源的 MCP 请求").into_response();
    }

    let method = payload
        .get("method")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    if method.starts_with("notifications/") {
        return StatusCode::ACCEPTED.into_response();
    }
    let id = payload
        .get("id")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let result = match method {
        "initialize" => Ok(serde_json::json!({
            "protocolVersion": "2025-06-18",
            "capabilities": { "tools": { "listChanged": false } },
            "serverInfo": { "name": "LocalGate Images", "version": env!("CARGO_PKG_VERSION") }
        })),
        "tools/list" => Ok(serde_json::json!({
            "tools": [{
                "name": "generate_image",
                "title": "LocalGate 生图",
                "description": "使用 LocalGate 配置的 gpt-image-2 供应商生成一张图片。",
                "inputSchema": mcp_tool_schema()
            }]
        })),
        "tools/call" => {
            handle_mcp_tool_call(
                state.image.clone(),
                payload.get("params").cloned().unwrap_or_default(),
            )
            .await
        }
        _ => Err("未知的 MCP 方法"),
    };
    let mut response = match result {
        Ok(result) => Json(serde_json::json!({ "jsonrpc": "2.0", "id": id, "result": result }))
            .into_response(),
        Err(message) => Json(serde_json::json!({
            "jsonrpc": "2.0", "id": id,
            "error": { "code": -32601, "message": message }
        }))
        .into_response(),
    };
    response.headers_mut().insert(
        "mcp-session-id",
        HeaderValue::from_static("localgate-images"),
    );
    response
}

async fn handle_mcp_tool_call(
    image: ImageService,
    params: serde_json::Value,
) -> Result<serde_json::Value, &'static str> {
    if params.get("name").and_then(serde_json::Value::as_str) != Some("generate_image") {
        return Ok(serde_json::json!({
            "content": [{ "type": "text", "text": "未知的生图工具" }],
            "isError": true
        }));
    }
    let args: ImageGenerationArgs =
        serde_json::from_value(params.get("arguments").cloned().unwrap_or_default())
            .map_err(|_| "MCP 工具参数无效")?;
    match image.generate(args).await {
        Ok(image) => {
            let text = format!(
                "![Generated Image]({})\n\n图片已生成。ID: {}，模型: {}，供应商: {}，请求 ID: {}，文件大小: {} bytes",
                image.file_path,
                image.image_id,
                image.model,
                image.provider_name,
                image.request_id,
                image.bytes
            );
            let structured = serde_json::to_value(&image).unwrap_or_default();
            Ok(serde_json::json!({
                "content": [{ "type": "text", "text": text }],
                "structuredContent": structured,
                "isError": false
            }))
        }
        Err(error) => {
            let text = error.to_string();
            let stage = error.stage.clone();
            let message = error.message.clone();
            let request_id = error.request_id.clone();
            Ok(serde_json::json!({
                "content": [{ "type": "text", "text": text }],
                "isError": true,
                "structuredContent": {
                    "stage": stage,
                    "message": message,
                    "requestId": request_id,
                    "model": IMAGE_MODEL
                }
            }))
        }
    }
}

async fn handle_request(
    State(state): State<ListenerState>,
    request: Request<Body>,
) -> Response<Body> {
    if is_well_known_discovery_request(request.uri().path()) {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    }
    let started = Instant::now();
    let request_id = uuid::Uuid::new_v4().to_string();
    let (parts, body) = request.into_parts();
    let body = match to_bytes(body, 32 * 1024 * 1024).await {
        Ok(body) => body,
        Err(_) => {
            state.lifecycle.publish(RequestLifecycleDraft::failed(
                request_id,
                None,
                state.protocol.clone(),
                None,
                FailureStage::Ingress,
            ));
            return (StatusCode::BAD_REQUEST, "invalid request body").into_response();
        }
    };
    let request_path = parts.uri.to_string();
    let mut request_metadata = metadata(&request_path, &parts.headers, &body, &state.protocol);
    state.lifecycle.publish(RequestLifecycleDraft::started(
        request_id.clone(),
        request_metadata.client.clone(),
        request_metadata.protocol.clone(),
        request_metadata.model.clone(),
    ));
    let mut forward = crate::router::forwarder::ForwardRequest {
        method: parts.method,
        path_and_query: request_path.clone(),
        headers: parts.headers,
        body: body.to_vec(),
    };
    let (endpoints, route_error) =
        select_request_endpoints(&state, &request_path, request_metadata.model.as_deref());
    if let Some((status, body)) = route_error {
        state.lifecycle.publish(RequestLifecycleDraft::failed(
            request_id.clone(),
            Some(request_metadata.client.clone()),
            request_metadata.protocol.clone(),
            None,
            FailureStage::Routing,
        ));
        let mut response = Response::new(Body::from(body));
        *response.status_mut() = status;
        response
            .headers_mut()
            .insert("content-type", "application/json".parse().unwrap());
        response
            .headers_mut()
            .insert("retry-after", "30".parse().unwrap());
        return response;
    }
    if let Some(requested_model_id) = request_metadata.model.as_deref() {
        if let Some(snapshot) = state
            .snapshot
            .read()
            .ok()
            .and_then(|snapshot| snapshot.clone())
        {
            let capability = ApiCapability::from_request(
                if state.protocol == "anthropic" {
                    Protocol::Anthropic
                } else {
                    Protocol::OpenAi
                },
                &request_path,
            );
            if let Some(capability) = capability {
                let route_model_id = snapshot.route_model_id(capability, requested_model_id);
                if route_model_id != requested_model_id
                    && rewrite_request_model(&mut forward.body, &route_model_id)
                {
                    if let Ok(content_length) = forward.body.len().to_string().parse() {
                        forward.headers.insert(CONTENT_LENGTH, content_length);
                    }
                    request_metadata.model = Some(route_model_id);
                }
            }
        }
    }
    let failure_selection = {
        let mut attempted = endpoints.clone();
        attempted.sort_by_key(|endpoint| endpoint.priority);
        attempted.last().map(|endpoint| {
            (
                provider_id_from_upstream(&endpoint.id),
                endpoint.provider_name.clone(),
            )
        })
    };
    let forward_started = Instant::now();
    let last_selection = Arc::new(std::sync::Mutex::new(None::<(String, String)>));
    let selected_provider = last_selection.clone();
    let selection_lifecycle = state.lifecycle.clone();
    let selection_request_id = request_id.clone();
    let selection_metadata = request_metadata.clone();
    match forward_stream_observed_with_health(
        &state.client,
        &endpoints,
        forward,
        move |endpoint| {
            let provider_id = provider_id_from_upstream(&endpoint.id);
            if let Ok(mut current) = selected_provider.lock() {
                *current = Some((provider_id.clone(), endpoint.provider_name.clone()));
            }
            selection_lifecycle.publish(RequestLifecycleDraft::selected(
                selection_request_id.clone(),
                selection_metadata.client.clone(),
                selection_metadata.protocol.clone(),
                provider_id,
                selection_metadata.model.clone(),
                forward_started.duration_since(started).as_millis() as u64,
            ));
        },
        &state.health,
    )
    .await
    {
        Ok(result) => {
            let crate::router::forwarder::ForwardStreamResponse {
                response: upstream_response,
                upstream_id,
                upstream_name,
                upstream_url,
                failover_chain,
                selected_at,
            } = result;
            let status = upstream_response.status();
            let mut headers = upstream_response.headers().clone();
            remove_hop_by_hop(&mut headers);
            let content_type = upstream_response
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_ascii_lowercase();
            let streaming =
                request_metadata.streaming || content_type.contains("text/event-stream");
            let mut request_metadata = request_metadata;
            request_metadata.streaming = streaming;
            let provider_id = provider_id_from_upstream(&upstream_id);
            if let Some(model_id) = request_metadata.model.as_deref() {
                if let Ok(mut affinity) = state.affinity.lock() {
                    affinity.insert(model_id.to_string(), provider_id.clone());
                }
            }
            let ingress_latency_ms = forward_started.duration_since(started).as_millis() as u64;
            state
                .lifecycle
                .publish(RequestLifecycleDraft::upstream_responded(
                    request_id.clone(),
                    request_metadata.client.clone(),
                    request_metadata.protocol.clone(),
                    provider_id.clone(),
                    request_metadata.model.clone(),
                    ingress_latency_ms,
                    selected_at.elapsed().as_millis() as u64,
                ));
            let observation =
                std::sync::Arc::new(std::sync::Mutex::new(ResponseObservation::new(started)));
            let lifecycle = RequestLifecycleGuard {
                hub: state.lifecycle.clone(),
                request_id: request_id.clone(),
                client: request_metadata.client.clone(),
                protocol: request_metadata.protocol.clone(),
                provider_id: Some(provider_id.clone()),
                terminal_sent: false,
            };
            let response_stream = observed_stream(
                upstream_response.bytes_stream(),
                observation.clone(),
                request_metadata.clone(),
                state.request_store.clone(),
                request_id.clone(),
                provider_id,
                upstream_name,
                upstream_url,
                failover_chain,
                status.as_u16(),
                started,
                streaming,
                ingress_latency_ms,
                lifecycle,
            );
            let mut response = Response::new(Body::from_stream(response_stream));
            *response.status_mut() = status;
            *response.headers_mut() = headers;
            response.headers_mut().remove("content-length");
            response
        }
        Err(error) => {
            let message = error.to_string();
            let body = format!(
                "{{\"error\":{}}}",
                serde_json::to_string(&message)
                    .unwrap_or_else(|_| "\"all upstream endpoints unavailable\"".into())
            );
            let (provider_id, provider_name) = last_selection
                .lock()
                .ok()
                .and_then(|selection| selection.clone())
                .or(failure_selection)
                .map(|(provider_id, provider_name)| (Some(provider_id), Some(provider_name)))
                .unwrap_or((None, None));
            let record = record_from_parts(
                request_id.clone(),
                chrono_like_now(),
                request_metadata.clone(),
                provider_id,
                provider_name,
                Some(StatusCode::SERVICE_UNAVAILABLE.as_u16()),
                Default::default(),
                None,
                Some(started.elapsed().as_millis() as u64),
                0,
                vec![],
                Some(message),
                body.len() as u64,
                None,
            );
            let _ = state.request_store.insert(&record);
            state.lifecycle.publish(RequestLifecycleDraft::failed(
                request_id,
                Some(request_metadata.client),
                request_metadata.protocol,
                None,
                FailureStage::Routing,
            ));
            let mut response = Response::new(Body::from(body));
            *response.status_mut() = StatusCode::SERVICE_UNAVAILABLE;
            response
                .headers_mut()
                .insert("content-type", "application/json".parse().unwrap());
            response
                .headers_mut()
                .insert("retry-after", "30".parse().unwrap());
            response.headers_mut().insert(
                "x-llm-router-request-id",
                uuid::Uuid::new_v4().to_string().parse().unwrap(),
            );
            response
        }
    }
}

fn select_request_endpoints(
    state: &ListenerState,
    request_path: &str,
    model_id: Option<&str>,
) -> (Vec<UpstreamEndpoint>, Option<(StatusCode, String)>) {
    let protocol = if state.protocol == "anthropic" {
        Protocol::Anthropic
    } else {
        Protocol::OpenAi
    };
    let capability = ApiCapability::from_request(protocol, request_path);
    let Some(snapshot) = state
        .snapshot
        .read()
        .ok()
        .and_then(|snapshot| snapshot.clone())
    else {
        return (fallback_endpoints(&state.endpoints), None);
    };
    let Some(capability) = capability else {
        return (fallback_endpoints(&state.endpoints), None);
    };
    let Some(model_id) = model_id.filter(|model_id| !model_id.is_empty()) else {
        return (
            Vec::new(),
            Some((
                StatusCode::BAD_REQUEST,
                protocol_error(protocol, None, "请求缺少模型 ID"),
            )),
        );
    };
    let owner_enabled = snapshot.owner_enabled(capability, model_id);
    let endpoints = snapshot
        .candidates(capability, model_id)
        .into_iter()
        .filter(|endpoint| state.health.eligible(&endpoint.id, unix_seconds()))
        .collect::<Vec<_>>();
    if endpoints.is_empty() {
        return (
            endpoints,
            Some((
                StatusCode::SERVICE_UNAVAILABLE,
                protocol_error(protocol, Some(model_id), "当前模型没有可用供应商"),
            )),
        );
    }
    // Owner on: keep configured order so rank 1 is retried first as soon as it
    // is eligible again. Owner off: stay with the last healthy provider.
    let endpoints = if owner_enabled {
        endpoints
    } else {
        let active = state
            .affinity
            .lock()
            .ok()
            .and_then(|affinity| affinity.get(model_id).cloned());
        prefer_affinity(endpoints, active.as_deref())
    };
    (endpoints, None)
}

fn rewrite_request_model(body: &mut Vec<u8>, model_id: &str) -> bool {
    let Ok(mut request) = serde_json::from_slice::<serde_json::Value>(body) else {
        return false;
    };
    let Some(object) = request.as_object_mut() else {
        return false;
    };
    object.insert("model".into(), serde_json::Value::String(model_id.into()));
    match serde_json::to_vec(&request) {
        Ok(updated_body) => {
            *body = updated_body;
            true
        }
        Err(_) => false,
    }
}

fn is_well_known_discovery_request(path: &str) -> bool {
    let path = path.trim_end_matches('/');
    path == "/.well-known" || path.starts_with("/.well-known/") || path.contains("/.well-known/")
}

fn fallback_endpoints(endpoints: &Arc<RwLock<Vec<UpstreamEndpoint>>>) -> Vec<UpstreamEndpoint> {
    let mut endpoints = endpoints
        .read()
        .map(|current| current.clone())
        .unwrap_or_default();
    endpoints.sort_by_key(|endpoint| endpoint.priority);
    endpoints
}

fn prefer_affinity(
    endpoints: Vec<UpstreamEndpoint>,
    active_provider_id: Option<&str>,
) -> Vec<UpstreamEndpoint> {
    let Some(active_provider_id) = active_provider_id else {
        return endpoints;
    };
    let mut endpoints = endpoints;
    if let Some(index) = endpoints
        .iter()
        .position(|endpoint| endpoint.provider_id == active_provider_id)
    {
        if index > 0 {
            let active = endpoints.remove(index);
            endpoints.insert(0, active);
        }
    }
    endpoints
}

fn protocol_error(protocol: Protocol, model_id: Option<&str>, message: &str) -> String {
    let model = model_id.unwrap_or("");
    match protocol {
        Protocol::Anthropic => serde_json::json!({
            "type": "error",
            "error": { "type": "localgate_no_route", "message": message, "model": model },
        })
        .to_string(),
        Protocol::OpenAi => serde_json::json!({
            "error": { "type": "localgate_no_route", "message": message, "model": model },
        })
        .to_string(),
    }
}

fn unix_seconds() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

struct RequestLifecycleGuard {
    hub: RequestLifecycleHub,
    request_id: String,
    client: String,
    protocol: String,
    provider_id: Option<String>,
    terminal_sent: bool,
}

impl RequestLifecycleGuard {
    fn finish(&mut self, status: u16) {
        if self.terminal_sent {
            return;
        }
        self.hub.publish(RequestLifecycleDraft::finished(
            self.request_id.clone(),
            self.client.clone(),
            self.protocol.clone(),
            self.provider_id.clone(),
            Some(status),
        ));
        self.terminal_sent = true;
    }

    fn fail(&mut self, stage: FailureStage) {
        if self.terminal_sent {
            return;
        }
        self.hub.publish(RequestLifecycleDraft::failed(
            self.request_id.clone(),
            Some(self.client.clone()),
            self.protocol.clone(),
            self.provider_id.clone(),
            stage,
        ));
        self.terminal_sent = true;
    }
}

impl Drop for RequestLifecycleGuard {
    fn drop(&mut self) {
        if !self.terminal_sent {
            self.fail(FailureStage::Stream);
        }
    }
}

fn remove_hop_by_hop(headers: &mut axum::http::HeaderMap) {
    for name in [
        "connection",
        "keep-alive",
        "proxy-authenticate",
        "proxy-authorization",
        "te",
        "trailer",
        "transfer-encoding",
        "upgrade",
    ] {
        headers.remove(name);
    }
}

fn chrono_like_now() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs().to_string())
        .unwrap_or_else(|_| "0".into())
}

fn provider_id_from_upstream(upstream_id: &str) -> String {
    upstream_id
        .strip_suffix(":OpenAi")
        .or_else(|| upstream_id.strip_suffix(":Anthropic"))
        .unwrap_or(upstream_id)
        .to_string()
}

fn observed_stream<S>(
    stream: S,
    observation: std::sync::Arc<std::sync::Mutex<ResponseObservation>>,
    metadata: crate::request_metrics::RequestMetadata,
    store: RequestStore,
    request_id: String,
    provider_id: String,
    provider_name: String,
    endpoint: String,
    chain: Vec<String>,
    status: u16,
    started: Instant,
    streaming: bool,
    ingress_latency_ms: u64,
    lifecycle: RequestLifecycleGuard,
) -> impl Stream<Item = Result<Bytes, reqwest::Error>>
where
    S: Stream<Item = Result<Bytes, reqwest::Error>> + Unpin + Send + 'static,
{
    futures_util::stream::unfold(
        (
            stream,
            observation,
            metadata,
            store,
            request_id,
            provider_id,
            provider_name,
            endpoint,
            chain,
            status,
            started,
            streaming,
            ingress_latency_ms,
            0u64,
            lifecycle,
        ),
        |(
            mut stream,
            observation,
            metadata,
            store,
            request_id,
            provider_id,
            provider_name,
            endpoint,
            chain,
            status,
            started,
            streaming,
            ingress_latency_ms,
            bytes_seen,
            mut lifecycle,
        )| async move {
            if request_id.is_empty() {
                return None;
            }
            match stream.next().await {
                Some(Ok(bytes)) => {
                    let bytes_seen = bytes_seen.saturating_add(bytes.len() as u64);
                    if let Ok(mut current) = observation.lock() {
                        current.observe(&bytes, streaming, &metadata.protocol);
                    }
                    Some((
                        Ok(bytes),
                        (
                            stream,
                            observation,
                            metadata,
                            store,
                            request_id,
                            provider_id,
                            provider_name,
                            endpoint,
                            chain,
                            status,
                            started,
                            streaming,
                            ingress_latency_ms,
                            bytes_seen,
                            lifecycle,
                        ),
                    ))
                }
                Some(Err(error)) => {
                    finalize_record(
                        &store,
                        request_id,
                        metadata,
                        Some(provider_id),
                        Some(provider_name),
                        Some(status),
                        observation.clone(),
                        started,
                        chain,
                        Some(error.to_string()),
                        endpoint,
                        bytes_seen,
                        Some(ingress_latency_ms),
                    );
                    lifecycle.fail(FailureStage::Stream);
                    Some((
                        Err(error),
                        (
                            stream,
                            observation,
                            crate::request_metrics::RequestMetadata::default(),
                            store,
                            String::new(),
                            String::new(),
                            String::new(),
                            String::new(),
                            Vec::new(),
                            status,
                            started,
                            false,
                            ingress_latency_ms,
                            bytes_seen,
                            lifecycle,
                        ),
                    ))
                }
                None => {
                    finalize_record(
                        &store,
                        request_id,
                        metadata,
                        Some(provider_id),
                        Some(provider_name),
                        Some(status),
                        observation,
                        started,
                        chain,
                        None,
                        endpoint,
                        bytes_seen,
                        Some(ingress_latency_ms),
                    );
                    lifecycle.finish(status);
                    None
                }
            }
        },
    )
}

fn finalize_record(
    store: &RequestStore,
    request_id: String,
    metadata: crate::request_metrics::RequestMetadata,
    provider_id: Option<String>,
    provider_name: Option<String>,
    status: Option<u16>,
    observation: std::sync::Arc<std::sync::Mutex<ResponseObservation>>,
    started: Instant,
    chain: Vec<String>,
    failure: Option<String>,
    endpoint: String,
    bytes: u64,
    ingress: Option<u64>,
) {
    let (usage, ttft) = observation
        .lock()
        .map(|current| {
            current
                .clone()
                .finish(metadata.streaming, &metadata.protocol)
        })
        .unwrap_or_default();
    let mut record = record_from_parts(
        request_id,
        chrono_like_now(),
        metadata,
        provider_id,
        provider_name,
        status,
        usage,
        ttft,
        Some(started.elapsed().as_millis() as u64),
        chain.len() as u32,
        chain,
        failure,
        bytes,
        ingress,
    );
    record.provider_endpoint = Some(endpoint);
    let _ = store.insert(&record);
}

#[cfg(test)]
mod tests {
    use super::{is_well_known_discovery_request, prefer_affinity, rewrite_request_model};
    use crate::domain::capability::ApiCapability;
    use crate::network::client::ProxyPolicy;
    use crate::router::forwarder::{UpstreamAuth, UpstreamEndpoint};
    fn endpoint(provider_id: &str, priority: u16) -> UpstreamEndpoint {
        UpstreamEndpoint {
            id: format!("{provider_id}:OpenAi"),
            provider_id: provider_id.into(),
            provider_name: format!("{provider_id} 名称"),
            base_url: "http://127.0.0.1:1".into(),
            full_url: false,
            proxy_policy: ProxyPolicy::Direct,
            api_key: None,
            priority,
            auth: UpstreamAuth::Bearer,
            capabilities: vec![ApiCapability::OpenAiResponses],
            provider_order: 0,
        }
    }

    #[test]
    fn owner_off_keeps_last_successful_provider_first_while_it_is_eligible() {
        let endpoints = vec![
            endpoint("provider-a", 10),
            endpoint("provider-b", 20),
            endpoint("provider-c", 30),
        ];
        let sticky = prefer_affinity(endpoints, Some("provider-b"));
        assert_eq!(
            sticky
                .iter()
                .map(|endpoint| endpoint.provider_id.as_str())
                .collect::<Vec<_>>(),
            vec!["provider-b", "provider-a", "provider-c"]
        );
    }

    #[test]
    fn owner_off_without_affinity_or_with_unknown_provider_keeps_order() {
        let endpoints = vec![endpoint("provider-a", 10), endpoint("provider-b", 20)];
        let unchanged = prefer_affinity(endpoints.clone(), None);
        assert_eq!(
            unchanged
                .iter()
                .map(|endpoint| endpoint.provider_id.as_str())
                .collect::<Vec<_>>(),
            vec!["provider-a", "provider-b"]
        );
        let unknown = prefer_affinity(endpoints.clone(), Some("provider-x"));
        assert_eq!(
            unknown
                .iter()
                .map(|endpoint| endpoint.provider_id.as_str())
                .collect::<Vec<_>>(),
            vec!["provider-a", "provider-b"]
        );
        let already_first = prefer_affinity(endpoints, Some("provider-a"));
        assert_eq!(
            already_first
                .iter()
                .map(|endpoint| endpoint.provider_id.as_str())
                .collect::<Vec<_>>(),
            vec!["provider-a", "provider-b"]
        );
    }

    #[test]
    fn local_well_known_discovery_requests_are_recognized_without_forwarding() {
        for path in [
            "/.well-known/oauth-protected-resource/mcp",
            "/.well-known/oauth-authorization-server",
            "/mcp/.well-known/openid-configuration",
            "/.well-known/openid-configuration/mcp",
        ] {
            assert!(is_well_known_discovery_request(path), "{path}");
        }
        for path in ["/mcp", "/v1/responses", "/v1/chat/completions"] {
            assert!(!is_well_known_discovery_request(path), "{path}");
        }
    }

    #[test]
    fn rewrites_the_request_body_route_alias_to_the_real_model() {
        let mut body = br#"{"model":"claude-localgate-test","stream":true,"messages":[]}"#.to_vec();

        assert!(rewrite_request_model(&mut body, "glm-5.3-flash"));
        let request: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(request["model"], "glm-5.3-flash");
        assert_eq!(request["stream"], true);
    }
}
