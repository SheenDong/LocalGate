use crate::domain::capability::ApiCapability;
use crate::domain::health::FailureKind;
use crate::domain::provider_address::forward_url;
use crate::network::client::{OutboundHttpClient, OutboundRequest, ProxyPolicy};
use crate::router::health_registry::RouteHealthRegistry;
use axum::http::{HeaderMap, Method, StatusCode};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct UpstreamEndpoint {
    pub id: String,
    pub provider_id: String,
    pub provider_name: String,
    pub base_url: String,
    pub full_url: bool,
    pub proxy_policy: ProxyPolicy,
    pub api_key: Option<String>,
    pub priority: u16,
    pub auth: UpstreamAuth,
    pub capabilities: Vec<ApiCapability>,
    pub provider_order: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpstreamAuth {
    Bearer,
    AnthropicApiKey,
}

#[derive(Debug, Clone)]
pub struct ForwardRequest {
    pub method: Method,
    pub path_and_query: String,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

#[derive(Debug)]
pub struct ForwardResponse {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
    pub upstream_id: String,
}

pub struct ForwardStreamResponse {
    pub response: reqwest::Response,
    pub upstream_id: String,
    pub upstream_name: String,
    pub upstream_url: String,
    pub failover_chain: Vec<String>,
    pub selected_at: Instant,
}

#[derive(Debug, thiserror::Error)]
pub enum ForwardError {
    #[error("all upstream endpoints unavailable: {0}")]
    AllUnavailable(String),
}

pub async fn forward_request(
    client: &OutboundHttpClient,
    endpoints: &[UpstreamEndpoint],
    request: ForwardRequest,
) -> Result<ForwardResponse, ForwardError> {
    let stream_response = forward_stream(client, endpoints, request).await?;
    let status = stream_response.response.status();
    let headers = stream_response.response.headers().clone();
    let body = stream_response
        .response
        .bytes()
        .await
        .map_err(|_| ForwardError::AllUnavailable("读取上游响应失败".into()))?
        .to_vec();
    Ok(ForwardResponse {
        status,
        headers,
        body,
        upstream_id: stream_response.upstream_id,
    })
}

pub async fn forward_stream(
    client: &OutboundHttpClient,
    endpoints: &[UpstreamEndpoint],
    request: ForwardRequest,
) -> Result<ForwardStreamResponse, ForwardError> {
    forward_stream_observed(client, endpoints, request, |_| {}).await
}

pub async fn forward_stream_observed<F>(
    client: &OutboundHttpClient,
    endpoints: &[UpstreamEndpoint],
    request: ForwardRequest,
    on_selected: F,
) -> Result<ForwardStreamResponse, ForwardError>
where
    F: FnMut(&UpstreamEndpoint),
{
    forward_stream_observed_inner(client, endpoints, request, on_selected, None).await
}

pub async fn forward_stream_observed_with_health<F>(
    client: &OutboundHttpClient,
    endpoints: &[UpstreamEndpoint],
    request: ForwardRequest,
    on_selected: F,
    health: &RouteHealthRegistry,
) -> Result<ForwardStreamResponse, ForwardError>
where
    F: FnMut(&UpstreamEndpoint),
{
    forward_stream_observed_inner(client, endpoints, request, on_selected, Some(health)).await
}

async fn forward_stream_observed_inner<F>(
    client: &OutboundHttpClient,
    endpoints: &[UpstreamEndpoint],
    request: ForwardRequest,
    mut on_selected: F,
    health: Option<&RouteHealthRegistry>,
) -> Result<ForwardStreamResponse, ForwardError>
where
    F: FnMut(&UpstreamEndpoint),
{
    // Callers pass endpoints in route preference order: snapshot candidates
    // follow the per-model priority policy; fallback endpoints are pre-sorted.
    let ordered = endpoints.to_vec();
    let mut failures = Vec::new();
    for endpoint in ordered {
        let url = match forward_url(
            &endpoint.base_url,
            endpoint.full_url,
            &request.path_and_query,
        ) {
            Ok(url) => url,
            Err(_) => {
                if let Some(health) = health {
                    health.record_failure(
                        &endpoint.id,
                        FailureKind::Connection,
                        unix_seconds(),
                        None,
                    );
                }
                failures.push(format!("{}: 上游地址无效", endpoint.id));
                continue;
            }
        };
        let upstream_url = url.to_string();
        let mut headers = request.headers.clone();
        remove_hop_by_hop(&mut headers);
        headers.remove("host");
        headers.remove("authorization");
        headers.remove("x-api-key");
        if let Some(key) = endpoint.api_key.as_deref() {
            match endpoint.auth {
                UpstreamAuth::Bearer => {
                    if let Ok(value) = format!("Bearer {key}").parse() {
                        headers.insert("authorization", value);
                    }
                }
                UpstreamAuth::AnthropicApiKey => {
                    if let Ok(value) = key.parse() {
                        headers.insert("x-api-key", value);
                    }
                }
            }
        }
        let selected_at = Instant::now();
        let result = client
            .send(OutboundRequest {
                proxy_policy: endpoint.proxy_policy,
                method: request.method.clone(),
                url,
                headers,
                body: request.body.clone(),
                timeout: Some(Duration::from_secs(60)),
            })
            .await;
        let response = match result {
            Ok(response) => response,
            Err(error) => {
                if let Some(health) = health {
                    let kind = if error.to_string().contains("超时") {
                        FailureKind::Timeout
                    } else {
                        FailureKind::Connection
                    };
                    health.record_failure(&endpoint.id, kind, unix_seconds(), None);
                }
                failures.push(format!("{}: {}", endpoint.id, error));
                continue;
            }
        };
        if should_failover(response.status()) {
            if let Some(health) = health {
                health.record_failure(
                    &endpoint.id,
                    failure_kind(response.status()),
                    unix_seconds(),
                    None,
                );
            }
            failures.push(format!(
                "{}: HTTP {}",
                endpoint.id,
                response.status().as_u16()
            ));
            continue;
        }
        if let Some(health) = health {
            health.record_success(&endpoint.id, unix_seconds());
        }
        on_selected(&endpoint);
        let chain = failures
            .iter()
            .map(|failure| failure.split(':').next().unwrap_or(failure).to_string())
            .collect();
        return Ok(ForwardStreamResponse {
            response,
            upstream_id: endpoint.id,
            upstream_name: endpoint.provider_name,
            upstream_url,
            failover_chain: chain,
            selected_at,
        });
    }
    Err(ForwardError::AllUnavailable(if failures.is_empty() {
        "没有可用供应商".into()
    } else {
        failures.join(", ")
    }))
}

fn failure_kind(status: StatusCode) -> FailureKind {
    match status {
        StatusCode::TOO_MANY_REQUESTS => FailureKind::RateLimit,
        StatusCode::BAD_GATEWAY | StatusCode::SERVICE_UNAVAILABLE | StatusCode::GATEWAY_TIMEOUT => {
            FailureKind::Server
        }
        _ => FailureKind::Connection,
    }
}

fn unix_seconds() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

fn should_failover(status: reqwest::StatusCode) -> bool {
    matches!(
        status,
        StatusCode::TOO_MANY_REQUESTS
            | StatusCode::BAD_GATEWAY
            | StatusCode::SERVICE_UNAVAILABLE
            | StatusCode::GATEWAY_TIMEOUT
    )
}

fn remove_hop_by_hop(headers: &mut HeaderMap) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::monitor::ProxyState;
    use crate::network::proxy::StaticProxyResolver;
    use axum::{Router, routing::post};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    #[tokio::test]
    async fn notifies_route_selection_before_sending_to_upstream() {
        let selected = Arc::new(AtomicBool::new(false));
        let app = Router::new().route("/v1/responses", post(|| async { StatusCode::OK }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let state = ProxyState::from_resolver(Arc::new(StaticProxyResolver::direct()));
        let client = OutboundHttpClient::direct_for_tests(state);
        let endpoint = UpstreamEndpoint {
            id: "provider-a:OpenAi".into(),
            provider_id: "provider-a".into(),
            provider_name: "Provider A".into(),
            base_url: format!("http://{address}"),
            full_url: false,
            proxy_policy: ProxyPolicy::Direct,
            api_key: None,
            priority: 1,
            auth: UpstreamAuth::Bearer,
            capabilities: vec![ApiCapability::OpenAiResponses],
            provider_order: 0,
        };

        let response = forward_stream_observed(
            &client,
            &[endpoint],
            ForwardRequest {
                method: Method::POST,
                path_and_query: "/v1/responses".into(),
                headers: HeaderMap::new(),
                body: Vec::new(),
            },
            |_| selected.store(true, Ordering::SeqCst),
        )
        .await
        .unwrap();

        assert_eq!(response.response.status(), StatusCode::OK);
        assert!(selected.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn full_url_is_used_without_appending_the_incoming_path() {
        let app = Router::new().route("/custom/final", post(|| async { StatusCode::OK }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = OutboundHttpClient::direct_for_tests(ProxyState::from_resolver(Arc::new(
            StaticProxyResolver::direct(),
        )));
        let endpoint = UpstreamEndpoint {
            id: "provider-a:OpenAi".into(),
            provider_id: "provider-a".into(),
            provider_name: "Provider A".into(),
            base_url: format!("http://{address}/custom/final"),
            full_url: true,
            proxy_policy: ProxyPolicy::Direct,
            api_key: None,
            priority: 1,
            auth: UpstreamAuth::Bearer,
            capabilities: vec![ApiCapability::OpenAiResponses],
            provider_order: 0,
        };

        let response = forward_request(
            &client,
            &[endpoint],
            ForwardRequest {
                method: Method::POST,
                path_and_query: "/v1/responses".into(),
                headers: HeaderMap::new(),
                body: Vec::new(),
            },
        )
        .await
        .unwrap();

        assert_eq!(response.status, StatusCode::OK);
    }
}
