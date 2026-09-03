use axum::http::{HeaderMap, Method, StatusCode};
use localgate_lib::commands::connection_test::discover_models;
use localgate_lib::domain::provider::Protocol;
use localgate_lib::network::client::{OutboundHttpClient, OutboundRequest, ProxyPolicy};
use localgate_lib::network::monitor::ProxyState;
use localgate_lib::network::proxy::{ProxyRoute, StaticProxyResolver};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::oneshot;

async fn spawn_response_server(
    body: &'static str,
    reached: Arc<AtomicBool>,
) -> std::net::SocketAddr {
    let app = axum::Router::new().fallback(axum::routing::any(move || {
        let reached = reached.clone();
        async move {
            reached.store(true, Ordering::SeqCst);
            (StatusCode::OK, body)
        }
    }));
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    address
}

async fn spawn_proxy(body: &'static str, reached: Arc<AtomicBool>) -> std::net::SocketAddr {
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        let mut buffer = [0u8; 1024];
        loop {
            let count = stream.read(&mut buffer).await.unwrap();
            if count == 0 {
                break;
            }
            request.extend_from_slice(&buffer[..count]);
            if request.windows(4).any(|window| window == b"\r\n\r\n") {
                break;
            }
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

async fn spawn_delayed_proxy() -> (
    std::net::SocketAddr,
    oneshot::Receiver<()>,
    oneshot::Sender<()>,
) {
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let address = listener.local_addr().unwrap();
    let (accepted_tx, accepted_rx) = oneshot::channel();
    let (release_tx, release_rx) = oneshot::channel();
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
        let _ = accepted_tx.send(());
        let _ = release_rx.await;
        stream
            .write_all(
                b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\nConnection: close\r\n\r\nold-proxy",
            )
            .await
            .unwrap();
    });
    (address, accepted_rx, release_tx)
}

fn request(url: &str) -> OutboundRequest {
    OutboundRequest {
        proxy_policy: ProxyPolicy::System,
        method: Method::GET,
        url: url::Url::parse(url).unwrap(),
        headers: HeaderMap::new(),
        body: Vec::new(),
        timeout: Some(Duration::from_secs(2)),
    }
}

#[tokio::test]
async fn direct_policy_ignores_available_system_proxy() {
    let origin_reached = Arc::new(AtomicBool::new(false));
    let origin = spawn_response_server("origin", origin_reached.clone()).await;
    let proxy_reached = Arc::new(AtomicBool::new(false));
    let proxy = spawn_proxy("proxy", proxy_reached.clone()).await;
    let state = ProxyState::from_resolver(Arc::new(
        StaticProxyResolver::new(vec![ProxyRoute::Http(format!("http://{proxy}"))]).unwrap(),
    ));
    let client = OutboundHttpClient::direct_for_tests(state);

    let response = client
        .send(OutboundRequest {
            proxy_policy: ProxyPolicy::Direct,
            method: Method::GET,
            url: url::Url::parse(&format!("http://{origin}/direct")).unwrap(),
            headers: HeaderMap::new(),
            body: Vec::new(),
            timeout: Some(Duration::from_secs(2)),
        })
        .await
        .unwrap();

    assert_eq!(response.text().await.unwrap(), "origin");
    assert!(origin_reached.load(Ordering::SeqCst));
    assert!(!proxy_reached.load(Ordering::SeqCst));
}

#[tokio::test]
async fn proxy_only_route_never_contacts_the_origin() {
    let origin_reached = Arc::new(AtomicBool::new(false));
    let origin = spawn_response_server("origin", origin_reached.clone()).await;
    let proxy_reached = Arc::new(AtomicBool::new(false));
    let proxy = spawn_proxy("proxy", proxy_reached.clone()).await;
    let state = ProxyState::from_resolver(Arc::new(
        StaticProxyResolver::new(vec![ProxyRoute::Http(format!("http://{proxy}"))]).unwrap(),
    ));
    let client = OutboundHttpClient::direct_for_tests(state);

    let response = client
        .send(request(&format!("http://{origin}/v1/models")))
        .await
        .unwrap();
    assert_eq!(response.text().await.unwrap(), "proxy");
    assert!(proxy_reached.load(Ordering::SeqCst));
    assert!(!origin_reached.load(Ordering::SeqCst));
}

#[tokio::test]
async fn new_requests_switch_to_direct_after_generation_change() {
    let origin_reached = Arc::new(AtomicBool::new(false));
    let origin = spawn_response_server("origin", origin_reached.clone()).await;
    let proxy_reached = Arc::new(AtomicBool::new(false));
    let proxy = spawn_proxy("proxy", proxy_reached.clone()).await;
    let state = ProxyState::from_resolver(Arc::new(
        StaticProxyResolver::new(vec![ProxyRoute::Http(format!("http://{proxy}"))]).unwrap(),
    ));
    let client = OutboundHttpClient::direct_for_tests(state.clone());

    let first = client
        .send(request(&format!("http://{origin}/first")))
        .await
        .unwrap();
    assert_eq!(first.text().await.unwrap(), "proxy");
    state.replace(Arc::new(StaticProxyResolver::direct()), None);
    let second = client
        .send(request(&format!("http://{origin}/second")))
        .await
        .unwrap();
    assert_eq!(second.text().await.unwrap(), "origin");
    assert!(proxy_reached.load(Ordering::SeqCst));
    assert!(origin_reached.load(Ordering::SeqCst));
}

#[tokio::test]
async fn in_flight_request_keeps_old_route_while_new_request_switches() {
    let origin_reached = Arc::new(AtomicBool::new(false));
    let origin = spawn_response_server("new-direct", origin_reached.clone()).await;
    let (proxy, accepted, release) = spawn_delayed_proxy().await;
    let state = ProxyState::from_resolver(Arc::new(
        StaticProxyResolver::new(vec![ProxyRoute::Http(format!("http://{proxy}"))]).unwrap(),
    ));
    let client = OutboundHttpClient::direct_for_tests(state.clone());

    let old_client = client.clone();
    let old_url = format!("http://{origin}/old");
    let old_request = tokio::spawn(async move {
        old_client
            .send(request(&old_url))
            .await
            .unwrap()
            .text()
            .await
            .unwrap()
    });
    accepted.await.unwrap();

    state.replace(Arc::new(StaticProxyResolver::direct()), None);
    let new_response = client
        .send(request(&format!("http://{origin}/new")))
        .await
        .unwrap();
    assert_eq!(new_response.text().await.unwrap(), "new-direct");
    release.send(()).unwrap();
    assert_eq!(old_request.await.unwrap(), "old-proxy");
    assert!(origin_reached.load(Ordering::SeqCst));
}

#[tokio::test]
async fn unavailable_proxy_does_not_silently_fall_back_to_direct() {
    let origin_reached = Arc::new(AtomicBool::new(false));
    let origin = spawn_response_server("origin", origin_reached.clone()).await;
    let unavailable = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap()
        .local_addr()
        .unwrap();
    let state = ProxyState::from_resolver(Arc::new(
        StaticProxyResolver::new(vec![ProxyRoute::Http(format!("http://{unavailable}"))]).unwrap(),
    ));
    let client = OutboundHttpClient::direct_for_tests(state);

    assert!(
        client
            .send(request(&format!("http://{origin}/blocked")))
            .await
            .is_err()
    );
    assert!(!origin_reached.load(Ordering::SeqCst));
}

#[tokio::test]
async fn explicit_direct_route_allows_fallback_after_proxy_failure() {
    let origin_reached = Arc::new(AtomicBool::new(false));
    let origin = spawn_response_server("direct-allowed", origin_reached.clone()).await;
    let unavailable = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap()
        .local_addr()
        .unwrap();
    let routes = vec![
        ProxyRoute::Http(format!("http://{unavailable}")),
        ProxyRoute::Direct,
    ];
    let state = ProxyState::from_resolver(Arc::new(StaticProxyResolver::new(routes).unwrap()));
    let client = OutboundHttpClient::direct_for_tests(state);

    let response = client
        .send(request(&format!("http://{origin}/allowed")))
        .await
        .unwrap();
    assert_eq!(response.text().await.unwrap(), "direct-allowed");
    assert!(origin_reached.load(Ordering::SeqCst));
}

#[tokio::test]
async fn provider_discovery_uses_the_shared_proxy_client() {
    let proxy_reached = Arc::new(AtomicBool::new(false));
    let proxy = spawn_proxy(
        r#"{"data":[{"id":"proxied-model"}]}"#,
        proxy_reached.clone(),
    )
    .await;
    let state = ProxyState::from_resolver(Arc::new(
        StaticProxyResolver::new(vec![ProxyRoute::Http(format!("http://{proxy}"))]).unwrap(),
    ));
    let client = OutboundHttpClient::direct_for_tests(state);

    let models = discover_models(
        &client,
        ProxyPolicy::System,
        "http://models.invalid",
        false,
        Protocol::OpenAi,
        None,
    )
    .await
    .unwrap();
    assert_eq!(models[0].id, "proxied-model");
    assert!(proxy_reached.load(Ordering::SeqCst));
}
