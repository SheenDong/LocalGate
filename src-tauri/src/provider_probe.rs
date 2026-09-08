use crate::domain::capability::{ApiCapability, ProbeStatus};
use crate::domain::provider_address::capability_url as build_capability_url;
use crate::network::client::{OutboundHttpClient, OutboundRequest, ProxyPolicy};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use url::Url;

const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CapabilityProbeResult {
    pub capability: ApiCapability,
    pub model_id: String,
    pub status: ProbeStatus,
    pub status_code: Option<u16>,
    pub latency_ms: u64,
    pub message: String,
}

pub fn capability_url(
    base_url: &str,
    full_url: bool,
    capability: ApiCapability,
) -> Result<url::Url, String> {
    build_capability_url(base_url, full_url, capability)
}

pub async fn probe_capability(
    client: &OutboundHttpClient,
    proxy_policy: ProxyPolicy,
    base_url: &str,
    full_url: bool,
    api_key: &str,
    capability: ApiCapability,
    model_id: &str,
) -> CapabilityProbeResult {
    probe_capability_with_timeout(
        client,
        proxy_policy,
        base_url,
        full_url,
        api_key,
        capability,
        model_id,
        PROBE_TIMEOUT,
    )
    .await
}

async fn probe_capability_with_timeout(
    client: &OutboundHttpClient,
    proxy_policy: ProxyPolicy,
    base_url: &str,
    full_url: bool,
    api_key: &str,
    capability: ApiCapability,
    model_id: &str,
    timeout: Duration,
) -> CapabilityProbeResult {
    let started = Instant::now();
    let url = match capability_url(base_url, full_url, capability) {
        Ok(url) => url,
        Err(message) => {
            return result(
                capability,
                model_id,
                ProbeStatus::NetworkFailure,
                None,
                started,
                message,
            );
        }
    };
    let request = match probe_request(proxy_policy, url, api_key, capability, model_id, timeout) {
        Ok(request) => request,
        Err(message) => {
            return result(
                capability,
                model_id,
                ProbeStatus::NetworkFailure,
                None,
                started,
                message,
            );
        }
    };
    let response = match client.send(request).await {
        Ok(response) => response,
        Err(_) => {
            return result(
                capability,
                model_id,
                ProbeStatus::NetworkFailure,
                None,
                started,
                "无法连接到上游或请求超时".to_string(),
            );
        }
    };
    let status = response.status();
    let body = match response.bytes().await {
        Ok(body) => serde_json::from_slice::<Value>(&body).ok(),
        Err(_) => None,
    };
    let endpoint_probe = model_id.is_empty();
    let mut probe_status = classify_response(status, body.as_ref(), capability);
    if endpoint_probe && matches!(probe_status, ProbeStatus::ModelUnavailable) {
        probe_status = ProbeStatus::Success;
    }
    result(
        capability,
        model_id,
        probe_status,
        Some(status.as_u16()),
        started,
        message_for(probe_status).to_string(),
    )
}

fn probe_request(
    proxy_policy: ProxyPolicy,
    url: Url,
    api_key: &str,
    capability: ApiCapability,
    model_id: &str,
    timeout: Duration,
) -> Result<OutboundRequest, String> {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    let body = match capability {
        ApiCapability::OpenAiResponses => {
            insert_bearer(&mut headers, api_key)?;
            json!({
                "model": model_id,
                "input": "ping",
                "max_output_tokens": 1,
                "stream": false,
            })
        }
        ApiCapability::OpenAiChatCompletions => {
            insert_bearer(&mut headers, api_key)?;
            json!({
                "model": model_id,
                "messages": [{"role": "user", "content": "ping"}],
                "max_tokens": 1,
                "stream": false,
            })
        }
        ApiCapability::OpenAiImageGeneration => {
            insert_bearer(&mut headers, api_key)?;
            // This is deliberately an invalid generation request. It verifies
            // auth/path/model without paying for a real image.
            json!({
                "model": model_id,
                "prompt": "__localgate_connectivity__",
                "n": 0,
            })
        }
        ApiCapability::AnthropicMessages => {
            headers.insert(
                "x-api-key",
                HeaderValue::from_str(api_key).map_err(|_| "API Key 格式无效".to_string())?,
            );
            headers.insert("anthropic-version", HeaderValue::from_static("2023-06-01"));
            json!({
                "model": model_id,
                "messages": [{"role": "user", "content": "ping"}],
                "max_tokens": 1,
                "stream": false,
            })
        }
    };
    Ok(OutboundRequest {
        proxy_policy,
        method: Method::POST,
        url,
        headers,
        body: serde_json::to_vec(&body).map_err(|_| "无法构建能力验证请求".to_string())?,
        timeout: Some(timeout),
    })
}

fn insert_bearer(headers: &mut HeaderMap, api_key: &str) -> Result<(), String> {
    let value = HeaderValue::from_str(&format!("Bearer {api_key}"))
        .map_err(|_| "API Key 格式无效".to_string())?;
    headers.insert(header::AUTHORIZATION, value);
    Ok(())
}

fn classify_response(
    status: StatusCode,
    body: Option<&Value>,
    capability: ApiCapability,
) -> ProbeStatus {
    match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => ProbeStatus::AuthenticationFailure,
        StatusCode::BAD_REQUEST if capability == ApiCapability::OpenAiImageGeneration => {
            if body.is_some_and(is_model_error) {
                ProbeStatus::ModelUnavailable
            } else {
                ProbeStatus::Success
            }
        }
        StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED => ProbeStatus::PathUnsupported,
        StatusCode::TOO_MANY_REQUESTS => ProbeStatus::RateLimited,
        status if status.is_server_error() => ProbeStatus::UpstreamFailure,
        status if status.is_success() => {
            if body.is_some_and(|body| has_success_shape(body, capability)) {
                ProbeStatus::Success
            } else {
                ProbeStatus::PathUnsupported
            }
        }
        _ if body.is_some_and(is_model_error) => ProbeStatus::ModelUnavailable,
        _ => ProbeStatus::UpstreamFailure,
    }
}

fn has_success_shape(body: &Value, capability: ApiCapability) -> bool {
    let has_id = body.get("id").is_some_and(Value::is_string);
    match capability {
        ApiCapability::OpenAiResponses => {
            has_id
                && body.get("object").and_then(Value::as_str) == Some("response")
                && body.get("output").is_some_and(Value::is_array)
        }
        ApiCapability::OpenAiChatCompletions => {
            has_id
                && body
                    .get("object")
                    .and_then(Value::as_str)
                    .is_some_and(|value| value.starts_with("chat.completion"))
                && body.get("choices").is_some_and(Value::is_array)
        }
        ApiCapability::AnthropicMessages => {
            has_id
                && body.get("type").and_then(Value::as_str) == Some("message")
                && body.get("content").is_some_and(Value::is_array)
        }
        ApiCapability::OpenAiImageGeneration => body.get("data").is_some_and(Value::is_array),
    }
}

fn is_model_error(body: &Value) -> bool {
    let error = body.get("error").unwrap_or(body);
    ["code", "type", "message"]
        .iter()
        .filter_map(|key| error.get(key).and_then(Value::as_str))
        .map(str::to_ascii_lowercase)
        .any(|value| {
            value.contains("model_not_found")
                || value.contains("model not found")
                || value.contains("model_not_available")
                || value.contains("unknown model")
                || value.contains("does not have access to model")
        })
}

fn message_for(status: ProbeStatus) -> &'static str {
    match status {
        ProbeStatus::Success => "能力验证成功",
        ProbeStatus::NetworkFailure => "无法连接到上游或请求超时",
        ProbeStatus::AuthenticationFailure => "上游拒绝凭据或当前凭据无权限",
        ProbeStatus::PathUnsupported => "上游不支持目标 API 路径或响应格式",
        ProbeStatus::ModelUnavailable => "验证模型不存在或当前账号无权使用",
        ProbeStatus::RateLimited => "上游已识别请求，但当前触发限流",
        ProbeStatus::UpstreamFailure => "上游服务异常，暂时无法完成验证",
    }
}

fn result(
    capability: ApiCapability,
    model_id: &str,
    status: ProbeStatus,
    status_code: Option<u16>,
    started: Instant,
    message: String,
) -> CapabilityProbeResult {
    CapabilityProbeResult {
        capability,
        model_id: model_id.to_string(),
        status,
        status_code,
        latency_ms: started.elapsed().as_millis() as u64,
        message,
    }
}

#[cfg(test)]
mod tests {
    use super::{capability_url, probe_capability_with_timeout};
    use crate::domain::capability::{ApiCapability, ProbeStatus};
    use crate::network::client::{OutboundHttpClient, ProxyPolicy};
    use crate::network::monitor::ProxyState;
    use crate::network::proxy::StaticProxyResolver;
    use axum::Router;
    use axum::body::Bytes;
    use axum::http::{HeaderMap, StatusCode};
    use axum::response::IntoResponse;
    use axum::routing::post;
    use serde_json::Value;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    #[derive(Debug, Clone)]
    struct CapturedRequest {
        path: String,
        headers: HeaderMap,
        body: Value,
    }

    fn direct_client() -> OutboundHttpClient {
        OutboundHttpClient::direct_for_tests(ProxyState::from_resolver(Arc::new(
            StaticProxyResolver::direct(),
        )))
    }

    async fn spawn_server(
        routes: Vec<(&'static str, StatusCode, &'static str)>,
    ) -> (String, Arc<Mutex<Vec<CapturedRequest>>>) {
        let captured = Arc::new(Mutex::new(Vec::new()));
        let mut app = Router::new();
        for (path, status, response) in routes {
            let captured = captured.clone();
            app = app.route(
                path,
                post(move |headers: HeaderMap, body: Bytes| {
                    let captured = captured.clone();
                    async move {
                        captured.lock().unwrap().push(CapturedRequest {
                            path: path.to_string(),
                            headers,
                            body: serde_json::from_slice(&body).unwrap(),
                        });
                        (status, [("content-type", "application/json")], response).into_response()
                    }
                }),
            );
        }
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (format!("http://{address}"), captured)
    }

    #[test]
    fn appends_capability_path_once_without_discarding_vendor_base_path() {
        assert_eq!(
            capability_url(
                "https://dashscope.aliyuncs.com/compatible-mode/v1",
                false,
                ApiCapability::OpenAiResponses,
            )
            .unwrap()
            .as_str(),
            "https://dashscope.aliyuncs.com/compatible-mode/v1/responses"
        );
        assert_eq!(
            capability_url(
                "https://dashscope.aliyuncs.com/apps/anthropic",
                false,
                ApiCapability::AnthropicMessages,
            )
            .unwrap()
            .as_str(),
            "https://dashscope.aliyuncs.com/apps/anthropic/v1/messages"
        );
        assert_eq!(
            capability_url(
                "https://example.com/v1/messages",
                false,
                ApiCapability::AnthropicMessages,
            )
            .unwrap()
            .as_str(),
            "https://example.com/v1/messages"
        );
        assert_eq!(
            capability_url(
                "https://example.com/v1/chat/completions/",
                false,
                ApiCapability::OpenAiChatCompletions,
            )
            .unwrap()
            .as_str(),
            "https://example.com/v1/chat/completions"
        );
    }

    #[tokio::test]
    async fn sends_the_minimal_request_shape_for_each_capability() {
        let (base_url, captured) = spawn_server(vec![
            (
                "/compatible-mode/v1/responses",
                StatusCode::OK,
                r#"{"id":"resp_1","object":"response","output":[]}"#,
            ),
            (
                "/compatible-mode/v1/chat/completions",
                StatusCode::OK,
                r#"{"id":"chatcmpl_1","object":"chat.completion","choices":[]}"#,
            ),
            (
                "/apps/anthropic/v1/messages",
                StatusCode::OK,
                r#"{"id":"msg_1","type":"message","content":[]}"#,
            ),
        ])
        .await;
        let client = direct_client();

        for (suffix, capability) in [
            ("/compatible-mode/v1", ApiCapability::OpenAiResponses),
            ("/compatible-mode/v1", ApiCapability::OpenAiChatCompletions),
            ("/apps/anthropic", ApiCapability::AnthropicMessages),
        ] {
            let result = probe_capability_with_timeout(
                &client,
                ProxyPolicy::Direct,
                &format!("{base_url}{suffix}"),
                false,
                "secret-key",
                capability,
                "Model-X",
                Duration::from_secs(1),
            )
            .await;
            assert_eq!(result.status, ProbeStatus::Success);
        }

        let captured = captured.lock().unwrap();
        assert_eq!(captured.len(), 3);
        assert_eq!(captured[0].path, "/compatible-mode/v1/responses");
        assert_eq!(captured[0].body["model"], "Model-X");
        assert_eq!(captured[0].body["input"], "ping");
        assert_eq!(captured[0].body["stream"], false);
        assert_eq!(
            captured[0].headers.get("authorization").unwrap(),
            "Bearer secret-key"
        );
        assert_eq!(captured[1].path, "/compatible-mode/v1/chat/completions");
        assert_eq!(captured[1].body["messages"][0]["content"], "ping");
        assert_eq!(captured[1].body["max_tokens"], 1);
        assert_eq!(captured[2].path, "/apps/anthropic/v1/messages");
        assert_eq!(captured[2].body["messages"][0]["content"], "ping");
        assert_eq!(captured[2].body["max_tokens"], 1);
        assert_eq!(
            captured[2].headers.get("anthropic-version").unwrap(),
            "2023-06-01"
        );
        assert_eq!(captured[2].headers.get("x-api-key").unwrap(), "secret-key");
    }

    #[tokio::test]
    async fn treats_capabilities_at_the_same_base_url_independently() {
        let (base_url, _) = spawn_server(vec![
            (
                "/v1/responses",
                StatusCode::OK,
                r#"{"id":"resp_1","object":"response","output":[]}"#,
            ),
            (
                "/v1/chat/completions",
                StatusCode::NOT_FOUND,
                r#"{"error":{"type":"not_found_error"}}"#,
            ),
        ])
        .await;
        let client = direct_client();

        let responses = probe_capability_with_timeout(
            &client,
            ProxyPolicy::Direct,
            &format!("{base_url}/v1"),
            false,
            "secret-key",
            ApiCapability::OpenAiResponses,
            "Model-X",
            Duration::from_secs(1),
        )
        .await;
        let chat = probe_capability_with_timeout(
            &client,
            ProxyPolicy::Direct,
            &format!("{base_url}/v1"),
            false,
            "secret-key",
            ApiCapability::OpenAiChatCompletions,
            "Model-X",
            Duration::from_secs(1),
        )
        .await;

        assert_eq!(responses.status, ProbeStatus::Success);
        assert_eq!(chat.status, ProbeStatus::PathUnsupported);
    }

    #[tokio::test]
    async fn endpoint_only_probe_treats_an_invalid_empty_model_as_valid_endpoint() {
        let (base_url, _) = spawn_server(vec![(
            "/v1/responses",
            StatusCode::BAD_REQUEST,
            r#"{"error":{"type":"invalid_request_error","code":"model_not_found"}}"#,
        )])
        .await;
        let result = probe_capability_with_timeout(
            &direct_client(),
            ProxyPolicy::Direct,
            &format!("{base_url}/v1"),
            false,
            "secret-key",
            ApiCapability::OpenAiResponses,
            "",
            Duration::from_secs(1),
        )
        .await;

        assert_eq!(result.status, ProbeStatus::Success);
        assert_eq!(result.status_code, Some(400));
        assert_eq!(result.model_id, "");
    }

    #[tokio::test]
    async fn classifies_http_and_response_shape_failures_without_leaking_details() {
        let cases = [
            (
                StatusCode::UNAUTHORIZED,
                r#"{"error":{"type":"authentication_error","message":"secret-key"}}"#,
                ProbeStatus::AuthenticationFailure,
            ),
            (
                StatusCode::FORBIDDEN,
                r#"{"error":{"type":"permission_error"}}"#,
                ProbeStatus::AuthenticationFailure,
            ),
            (
                StatusCode::NOT_FOUND,
                r#"{"error":{"type":"not_found_error"}}"#,
                ProbeStatus::PathUnsupported,
            ),
            (
                StatusCode::METHOD_NOT_ALLOWED,
                r#"{"error":{"type":"method_not_allowed"}}"#,
                ProbeStatus::PathUnsupported,
            ),
            (
                StatusCode::BAD_REQUEST,
                r#"{"error":{"type":"invalid_request_error","code":"model_not_found"}}"#,
                ProbeStatus::ModelUnavailable,
            ),
            (
                StatusCode::TOO_MANY_REQUESTS,
                r#"{"error":{"type":"rate_limit_error"}}"#,
                ProbeStatus::RateLimited,
            ),
            (
                StatusCode::BAD_GATEWAY,
                r#"{"error":{"type":"server_error"}}"#,
                ProbeStatus::UpstreamFailure,
            ),
            (
                StatusCode::OK,
                r#"{"data":[{"id":"Model-X"}]}"#,
                ProbeStatus::PathUnsupported,
            ),
        ];

        for (status, response, expected) in cases {
            let (base_url, _) = spawn_server(vec![("/v1/responses", status, response)]).await;
            let result = probe_capability_with_timeout(
                &direct_client(),
                ProxyPolicy::Direct,
                &format!("{base_url}/v1"),
                false,
                "secret-key",
                ApiCapability::OpenAiResponses,
                "Model-X",
                Duration::from_secs(1),
            )
            .await;

            assert_eq!(result.status, expected, "HTTP status {status}");
            assert!(!result.message.contains("secret-key"));
            assert!(!result.message.contains("Model-X"));
            assert!(!result.message.contains("error"));
        }
    }

    #[tokio::test]
    async fn classifies_a_timeout_as_a_network_failure() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (_socket, _) = listener.accept().await.unwrap();
            std::future::pending::<()>().await;
        });

        let result = probe_capability_with_timeout(
            &direct_client(),
            ProxyPolicy::Direct,
            &format!("http://{address}/v1"),
            false,
            "secret-key",
            ApiCapability::OpenAiResponses,
            "Model-X",
            Duration::from_millis(30),
        )
        .await;

        assert_eq!(result.status, ProbeStatus::NetworkFailure);
        assert_eq!(result.status_code, None);
        assert!(!result.message.contains("secret-key"));
    }
}
