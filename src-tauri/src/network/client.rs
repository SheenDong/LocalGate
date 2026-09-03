use super::monitor::{ProxyState, SystemProxyMonitor};
use super::proxy::{ProxyError, ProxyRoute};
use axum::http::{HeaderMap, Method};
use reqwest::{Client, Response};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProxyPolicy {
    Direct,
    System,
}

impl From<bool> for ProxyPolicy {
    fn from(use_system_proxy: bool) -> Self {
        if use_system_proxy {
            Self::System
        } else {
            Self::Direct
        }
    }
}

#[derive(Debug, Clone)]
pub struct OutboundRequest {
    pub proxy_policy: ProxyPolicy,
    pub method: Method,
    pub url: Url,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
    pub timeout: Option<Duration>,
}

#[derive(Debug, thiserror::Error)]
pub enum OutboundError {
    #[error("{0}")]
    Proxy(#[from] ProxyError),
    #[error("出站请求失败: {0}")]
    Request(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct ClientKey {
    generation: u64,
    route: ProxyRoute,
    redirect_mode: RedirectMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum RedirectMode {
    Follow,
    None,
}

struct ClientInner {
    state: ProxyState,
    clients: Mutex<HashMap<ClientKey, Client>>,
    monitor: Mutex<Option<SystemProxyMonitor>>,
}

impl Drop for ClientInner {
    fn drop(&mut self) {
        if let Ok(monitor) = self.monitor.get_mut() {
            if let Some(monitor) = monitor.take() {
                monitor.shutdown();
            }
        }
    }
}

#[derive(Clone)]
pub struct OutboundHttpClient(Arc<ClientInner>);

impl OutboundHttpClient {
    pub fn system() -> Result<Self, ProxyError> {
        let monitor = SystemProxyMonitor::start()?;
        let state = monitor.state();
        Ok(Self(Arc::new(ClientInner {
            state,
            clients: Mutex::new(HashMap::new()),
            monitor: Mutex::new(Some(monitor)),
        })))
    }

    pub fn direct_for_tests(state: ProxyState) -> Self {
        Self(Arc::new(ClientInner {
            state,
            clients: Mutex::new(HashMap::new()),
            monitor: Mutex::new(None),
        }))
    }

    pub async fn send(&self, request: OutboundRequest) -> Result<Response, OutboundError> {
        self.send_with_mode(request, RedirectMode::Follow).await
    }

    pub async fn send_without_redirects(
        &self,
        request: OutboundRequest,
    ) -> Result<Response, OutboundError> {
        self.send_with_mode(request, RedirectMode::None).await
    }

    async fn send_with_mode(
        &self,
        request: OutboundRequest,
        redirect_mode: RedirectMode,
    ) -> Result<Response, OutboundError> {
        if request.proxy_policy == ProxyPolicy::Direct {
            let client = self.client_for_mode(0, &ProxyRoute::Direct, redirect_mode)?;
            let mut builder = client
                .request(request.method, request.url)
                .headers(request.headers)
                .body(request.body);
            if let Some(timeout) = request.timeout {
                builder = builder.timeout(timeout);
            }
            return builder
                .send()
                .await
                .map_err(|error| OutboundError::Request(summarize_error(&error)));
        }
        let snapshot = self.0.state.snapshot();
        let resolver = snapshot.resolver.clone();
        let route_url = request.url.clone();
        let routes = tokio::task::spawn_blocking(move || resolver.resolve(&route_url))
            .await
            .map_err(|_| OutboundError::Request("系统代理规则解析失败".into()))??;
        if routes.is_empty() {
            return Err(OutboundError::Proxy(ProxyError::Unavailable(
                "系统代理没有返回线路".into(),
            )));
        }
        let mut last_error = None;
        for route in routes {
            let client = self.client_for_mode(snapshot.generation, &route, redirect_mode)?;
            let mut builder = client
                .request(request.method.clone(), request.url.clone())
                .headers(request.headers.clone())
                .body(request.body.clone());
            if let Some(timeout) = request.timeout {
                builder = builder.timeout(timeout);
            }
            match builder.send().await {
                Ok(response) => return Ok(response),
                Err(error) => {
                    let retryable = error.is_connect() || error.is_timeout();
                    last_error = Some(summarize_error(&error));
                    if !retryable {
                        break;
                    }
                }
            }
        }
        Err(OutboundError::Request(
            last_error.unwrap_or_else(|| "没有可用代理线路".into()),
        ))
    }

    #[cfg(test)]
    fn client_for(&self, generation: u64, route: &ProxyRoute) -> Result<Client, OutboundError> {
        self.client_for_mode(generation, route, RedirectMode::Follow)
    }

    fn client_for_mode(
        &self,
        generation: u64,
        route: &ProxyRoute,
        redirect_mode: RedirectMode,
    ) -> Result<Client, OutboundError> {
        let key = ClientKey {
            generation,
            route: route.clone(),
            redirect_mode,
        };
        if let Some(client) = self
            .0
            .clients
            .lock()
            .map_err(|_| OutboundError::Request("客户端缓存不可用".into()))?
            .get(&key)
            .cloned()
        {
            return Ok(client);
        }
        let mut builder = Client::builder()
            .no_proxy()
            .http1_only()
            .http1_ignore_invalid_headers_in_responses(true);
        if redirect_mode == RedirectMode::None {
            builder = builder.redirect(reqwest::redirect::Policy::none());
        }
        if !matches!(route, ProxyRoute::Direct) {
            let proxy_url = match route {
                ProxyRoute::Http(url) | ProxyRoute::Https(url) | ProxyRoute::Socks5(url) => url,
                ProxyRoute::Direct => unreachable!(),
            };
            let proxy = reqwest::Proxy::all(proxy_url).map_err(|error| {
                OutboundError::Proxy(ProxyError::InvalidRoute(error.to_string()))
            })?;
            builder = builder.proxy(proxy);
        }
        let client = builder
            .build()
            .map_err(|error| OutboundError::Request(error.to_string()))?;
        self.0
            .clients
            .lock()
            .map_err(|_| OutboundError::Request("客户端缓存不可用".into()))?
            .insert(key, client.clone());
        Ok(client)
    }

    #[cfg(test)]
    fn cached_client_count(&self) -> usize {
        self.0
            .clients
            .lock()
            .expect("client cache lock poisoned")
            .len()
    }
}

fn summarize_error(error: &reqwest::Error) -> String {
    if error.is_timeout() {
        return "连接超时".into();
    }
    if error.is_builder() {
        return "请求地址无效".into();
    }
    "无法连接到上游".into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::monitor::ProxyState;
    use crate::network::proxy::{ProxyRoute, StaticProxyResolver};
    use axum::{
        Router,
        http::{StatusCode, header},
        response::IntoResponse,
        routing::get,
    };
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    #[test]
    fn caches_clients_by_generation_and_route() {
        let state = ProxyState::from_resolver(Arc::new(StaticProxyResolver::direct()));
        let client = OutboundHttpClient::direct_for_tests(state.clone());
        client.client_for(1, &ProxyRoute::Direct).unwrap();
        client.client_for(1, &ProxyRoute::Direct).unwrap();
        assert_eq!(client.cached_client_count(), 1);
        state.replace(Arc::new(StaticProxyResolver::direct()), None);
        client.client_for(2, &ProxyRoute::Direct).unwrap();
        assert_eq!(client.cached_client_count(), 2);
    }

    #[test]
    fn does_not_create_direct_client_for_proxy_only_routes() {
        let state = ProxyState::from_resolver(Arc::new(
            StaticProxyResolver::new(vec![ProxyRoute::Http("http://127.0.0.1:1".into())]).unwrap(),
        ));
        let client = OutboundHttpClient::direct_for_tests(state);
        client
            .client_for(1, &ProxyRoute::Http("http://127.0.0.1:1".into()))
            .unwrap();
        assert_eq!(client.cached_client_count(), 1);
    }

    #[tokio::test]
    async fn does_not_follow_redirects_when_requested() {
        let target_hits = Arc::new(AtomicUsize::new(0));
        let hits = target_hits.clone();
        let app = Router::new()
            .route(
                "/start",
                get(|| async {
                    (StatusCode::FOUND, [(header::LOCATION, "/target")]).into_response()
                }),
            )
            .route(
                "/target",
                get(move || {
                    let hits = hits.clone();
                    async move {
                        hits.fetch_add(1, Ordering::SeqCst);
                        StatusCode::OK
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let state = ProxyState::from_resolver(Arc::new(StaticProxyResolver::direct()));
        let client = OutboundHttpClient::direct_for_tests(state);
        let response = client
            .send_without_redirects(OutboundRequest {
                proxy_policy: ProxyPolicy::System,
                method: Method::GET,
                url: Url::parse(&format!("http://{address}/start")).unwrap(),
                headers: HeaderMap::new(),
                body: Vec::new(),
                timeout: Some(Duration::from_secs(1)),
            })
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::FOUND);
        assert_eq!(target_hits.load(Ordering::SeqCst), 0);
    }
}
