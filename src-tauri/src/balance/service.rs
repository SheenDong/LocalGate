use crate::balance::config::{BalanceMethod, BalanceQueryConfig};
use crate::balance::extractor::{ExtractorResponse, evaluate_request, execute_extractor};
use crate::network::client::{OutboundHttpClient, OutboundRequest, ProxyPolicy};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method};
use futures_util::StreamExt;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};
use url::Url;

const MAX_BODY_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BalanceValue {
    pub amount: String,
    pub unit: String,
    pub status_code: u16,
    pub latency_ms: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum BalanceQueryError {
    #[error("余额查询配置无效: {0}")]
    InvalidConfig(String),
    #[error("公共请求地址为空，请补充地址或修改余额查询 URL")]
    MissingBaseUrl,
    #[error("供应商 API Key 不可用")]
    MissingApiKey,
    #[error("余额请求无效: {0}")]
    InvalidRequest(String),
    #[error("余额请求连接失败")]
    Network,
    #[error("余额请求超时")]
    Timeout,
    #[error("余额接口返回 HTTP {0}")]
    HttpStatus(u16),
    #[error("余额响应超过 1 MiB")]
    ResponseTooLarge,
    #[error("余额提取失败: {0}")]
    Extractor(String),
}

pub async fn execute_query(
    outbound: &OutboundHttpClient,
    proxy_policy: ProxyPolicy,
    config: &BalanceQueryConfig,
    provider_base_url: &str,
    api_key: &str,
) -> Result<BalanceValue, BalanceQueryError> {
    config
        .validate_for_storage()
        .map_err(BalanceQueryError::InvalidConfig)?;
    if references_variable(config, "baseUrl") && provider_base_url.trim().is_empty() {
        return Err(BalanceQueryError::MissingBaseUrl);
    }
    if references_variable(config, "apiKey") && api_key.trim().is_empty() {
        return Err(BalanceQueryError::MissingApiKey);
    }

    let request = evaluate_request(&config.query_script, provider_base_url, api_key)
        .await
        .map_err(BalanceQueryError::InvalidConfig)?;
    let url = Url::parse(&request.url)
        .map_err(|_| BalanceQueryError::InvalidRequest("查询地址不是有效 URL".into()))?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(BalanceQueryError::InvalidRequest(
            "查询地址必须是 HTTP(S) URL".into(),
        ));
    }
    let mut headers = HeaderMap::new();
    for (name, value) in request.headers {
        let name = name
            .parse::<HeaderName>()
            .map_err(|_| BalanceQueryError::InvalidRequest("请求头名称无效".into()))?;
        let value = value
            .parse::<HeaderValue>()
            .map_err(|_| BalanceQueryError::InvalidRequest("请求头内容无效".into()))?;
        headers.append(name, value);
    }
    let body = if request.method == BalanceMethod::Post {
        match request.body {
            Some(serde_json::Value::String(value)) => value.into_bytes(),
            Some(value) => serde_json::to_vec(&value)
                .map_err(|_| BalanceQueryError::InvalidRequest("请求体无法编码".into()))?,
            None => Vec::new(),
        }
    } else {
        Vec::new()
    };
    let method = match request.method {
        BalanceMethod::Get => Method::GET,
        BalanceMethod::Post => Method::POST,
    };
    let started = Instant::now();
    let response = outbound
        .send(OutboundRequest {
            proxy_policy,
            method,
            url,
            headers,
            body,
            timeout: Some(Duration::from_secs(config.timeout_seconds)),
        })
        .await
        .map_err(|error| {
            if error.to_string().contains("超时") {
                BalanceQueryError::Timeout
            } else {
                BalanceQueryError::Network
            }
        })?;
    let status = response.status();
    if !status.is_success() {
        return Err(BalanceQueryError::HttpStatus(status.as_u16()));
    }
    let response_headers = response.headers().clone();
    let mut bytes = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| BalanceQueryError::Network)?;
        if bytes.len() + chunk.len() > MAX_BODY_BYTES {
            return Err(BalanceQueryError::ResponseTooLarge);
        }
        bytes.extend_from_slice(&chunk);
    }
    let body = serde_json::from_slice(&bytes).unwrap_or_else(|_| {
        serde_json::Value::String(String::from_utf8_lossy(&bytes).into_owned())
    });
    let headers = response_headers
        .iter()
        .filter_map(|(name, value)| {
            value
                .to_str()
                .ok()
                .map(|value| (name.as_str().to_ascii_lowercase(), value.to_string()))
        })
        .collect::<BTreeMap<_, _>>();
    let extracted = execute_extractor(
        &config.query_script,
        provider_base_url,
        api_key,
        ExtractorResponse {
            status: status.as_u16(),
            headers,
            body,
        },
    )
    .await
    .map_err(BalanceQueryError::Extractor)?;
    Ok(BalanceValue {
        amount: extracted.amount,
        unit: extracted.unit,
        status_code: status.as_u16(),
        latency_ms: started.elapsed().as_millis() as u64,
    })
}

fn references_variable(config: &BalanceQueryConfig, name: &str) -> bool {
    let needle = format!("{{{{{name}}}}}");
    config.query_script.contains(&needle)
}

#[cfg(test)]
mod tests {
    use super::execute_query;
    use crate::balance::config::default_balance_config;
    use crate::network::client::{OutboundHttpClient, ProxyPolicy};
    use crate::network::monitor::ProxyState;
    use crate::network::proxy::StaticProxyResolver;
    use axum::{
        Router,
        http::{HeaderMap, StatusCode},
        routing::get,
    };
    use std::sync::{Arc, Mutex};

    fn direct_client() -> OutboundHttpClient {
        OutboundHttpClient::direct_for_tests(ProxyState::from_resolver(Arc::new(
            StaticProxyResolver::direct(),
        )))
    }

    async fn spawn_balance_server(
        status: StatusCode,
        body: &'static str,
    ) -> (String, Arc<Mutex<Vec<HeaderMap>>>) {
        let captured = Arc::new(Mutex::new(Vec::new()));
        let requests = captured.clone();
        let app = Router::new().route(
            "/user/balance",
            get(move |headers: HeaderMap| {
                let requests = requests.clone();
                async move {
                    requests.lock().unwrap().push(headers);
                    (status, [("content-type", "application/json")], body)
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (format!("http://{address}"), captured)
    }

    #[tokio::test]
    async fn queries_through_outbound_client_and_extracts_the_balance() {
        let (base_url, captured) =
            spawn_balance_server(StatusCode::OK, r#"{"balance":12,"currency":"CNY"}"#).await;
        let config = default_balance_config("provider-1");
        let value = execute_query(
            &direct_client(),
            ProxyPolicy::Direct,
            &config,
            &base_url,
            "sk-test",
        )
        .await
        .unwrap();
        assert_eq!(value.amount, "12");
        assert_eq!(value.unit, "CNY");
        assert_eq!(value.status_code, 200);
        assert_eq!(
            captured.lock().unwrap()[0]["authorization"],
            "Bearer sk-test"
        );
    }

    #[tokio::test]
    async fn rejects_http_failure_before_running_the_script() {
        let (base_url, _) = spawn_balance_server(StatusCode::UNAUTHORIZED, "denied").await;
        let mut config = default_balance_config("provider-1");
        config.query_script = "({ request: { url: '{{baseUrl}}/user/balance', method: 'GET' }, extractor() { while (true) {} } })".into();
        let error = execute_query(
            &direct_client(),
            ProxyPolicy::Direct,
            &config,
            &base_url,
            "sk-test",
        )
        .await
        .unwrap_err();
        assert_eq!(error.to_string(), "余额接口返回 HTTP 401");
        assert!(!error.to_string().contains("sk-test"));
    }
}
