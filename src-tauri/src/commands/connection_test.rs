use crate::domain::provider::{ModelSource, Protocol, ProviderModelDraft};
use crate::domain::provider_address::models_url;
use crate::network::client::{OutboundHttpClient, OutboundRequest, ProxyPolicy};
use axum::http::{HeaderMap, Method};
use reqwest::StatusCode;
use serde::Serialize;
use std::time::Duration;
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ConnectionStage {
    Dns,
    Tls,
    Authentication,
    RateLimit,
    Server,
    Complete,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionTestResult {
    pub ok: bool,
    pub stage: ConnectionStage,
    pub status_code: Option<u16>,
    pub latency_ms: Option<u64>,
    pub message: String,
}

pub fn classify_status(status: StatusCode, latency_ms: u64) -> ConnectionTestResult {
    let (ok, stage, message) = match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
            (false, ConnectionStage::Authentication, "上游拒绝凭据")
        }
        StatusCode::TOO_MANY_REQUESTS => (false, ConnectionStage::RateLimit, "上游触发速率限制"),
        status if status.is_server_error() => (false, ConnectionStage::Server, "上游服务异常"),
        status if status.is_success() => (true, ConnectionStage::Complete, "连接测试成功"),
        _ => (false, ConnectionStage::Complete, "上游返回客户端错误"),
    };
    ConnectionTestResult {
        ok,
        stage,
        status_code: Some(status.as_u16()),
        latency_ms: Some(latency_ms),
        message: message.to_string(),
    }
}

pub async fn test_endpoint(
    client: &OutboundHttpClient,
    proxy_policy: ProxyPolicy,
    base_url: &str,
    api_key: Option<&str>,
) -> ConnectionTestResult {
    let started = Instant::now();
    let url = base_url.trim_end_matches('/').to_string();
    let Ok(url) = url::Url::parse(&url) else {
        return ConnectionTestResult {
            ok: false,
            stage: ConnectionStage::Dns,
            status_code: None,
            latency_ms: Some(0),
            message: "端点地址无效".into(),
        };
    };
    let mut headers = HeaderMap::new();
    if let Some(key) = api_key {
        if let Ok(value) = format!("Bearer {key}").parse() {
            headers.insert("authorization", value);
        }
    }
    match client
        .send(OutboundRequest {
            proxy_policy,
            method: Method::GET,
            url,
            headers,
            body: Vec::new(),
            timeout: Some(Duration::from_secs(30)),
        })
        .await
    {
        Ok(response) => classify_status(response.status(), started.elapsed().as_millis() as u64),
        Err(error) => {
            let message = if error.to_string().contains("超时") {
                "连接超时"
            } else {
                "无法连接到上游"
            };
            ConnectionTestResult {
                ok: false,
                stage: ConnectionStage::Dns,
                status_code: None,
                latency_ms: Some(started.elapsed().as_millis() as u64),
                message: message.to_string(),
            }
        }
    }
}

pub fn parse_model_list(
    protocol: Protocol,
    body: &[u8],
) -> Result<Vec<ProviderModelDraft>, String> {
    let value: serde_json::Value =
        serde_json::from_slice(body).map_err(|_| "模型列表不是有效 JSON")?;
    let items = value
        .get("data")
        .or_else(|| value.get("models"))
        .and_then(serde_json::Value::as_array)
        .ok_or("响应中没有 models/data 数组")?;
    let mut result = Vec::new();
    for item in items {
        let id = item
            .get("id")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        if id.is_empty() {
            continue;
        }
        result.push(ProviderModelDraft {
            protocol,
            id: id.to_string(),
            source: ModelSource::Discovered,
        });
    }
    Ok(result)
}

pub async fn discover_models(
    client: &OutboundHttpClient,
    proxy_policy: ProxyPolicy,
    base_url: &str,
    full_url: bool,
    protocol: Protocol,
    api_key: Option<&str>,
) -> Result<Vec<ProviderModelDraft>, String> {
    let parsed_url = models_url(base_url, full_url)?;
    let last_error;
    let mut headers = HeaderMap::new();
    if let Some(key) = api_key {
        let value: Result<axum::http::HeaderValue, _> = match protocol {
            Protocol::Anthropic => key.parse(),
            Protocol::OpenAi => format!("Bearer {key}").parse(),
        };
        if let Ok(value) = value {
            headers.insert(
                if protocol == Protocol::Anthropic {
                    "x-api-key"
                } else {
                    "authorization"
                },
                value,
            );
        }
    }
    match client
        .send(OutboundRequest {
            proxy_policy,
            method: Method::GET,
            url: parsed_url,
            headers,
            body: Vec::new(),
            timeout: Some(Duration::from_secs(30)),
        })
        .await
    {
        Ok(response) if response.status().is_success() => match response.bytes().await {
            Ok(body) => return parse_model_list(protocol, &body),
            Err(error) => last_error = error.to_string(),
        },
        Ok(response) => last_error = format!("上游返回 HTTP {}", response.status()),
        Err(error) => {
            last_error = if error.to_string().contains("超时") {
                "读取模型列表超时".into()
            } else {
                "无法连接模型列表端点".into()
            }
        }
    }
    Err(last_error)
}

#[cfg(test)]
mod tests {
    use super::{ConnectionStage, classify_status, parse_model_list};
    use crate::domain::provider::Protocol;
    use reqwest::StatusCode;

    #[test]
    fn classifies_auth_rate_limit_server_and_success_without_body() {
        assert_eq!(
            classify_status(StatusCode::UNAUTHORIZED, 12).stage,
            ConnectionStage::Authentication
        );
        assert_eq!(
            classify_status(StatusCode::TOO_MANY_REQUESTS, 12).stage,
            ConnectionStage::RateLimit
        );
        assert_eq!(
            classify_status(StatusCode::BAD_GATEWAY, 12).stage,
            ConnectionStage::Server
        );
        assert!(classify_status(StatusCode::OK, 12).ok);
    }

    #[test]
    fn parses_openai_models_and_skips_entries_without_ids() {
        let models = parse_model_list(
            Protocol::OpenAi,
            br#"{"data":[{"id":"gpt-5","name":"GPT 5"},{"name":"Display name"}]}"#,
        )
        .unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "gpt-5");
    }

    #[test]
    fn preserves_exact_model_ids_and_accepts_an_empty_catalog() {
        let models =
            parse_model_list(Protocol::OpenAi, br#"{"data":[{"id":" Model-X "}]}"#).unwrap();
        assert_eq!(models[0].id, " Model-X ");
        assert!(
            parse_model_list(Protocol::OpenAi, br#"{"data":[]}"#)
                .unwrap()
                .is_empty()
        );
    }
}
