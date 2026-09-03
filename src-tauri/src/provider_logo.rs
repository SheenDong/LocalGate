use crate::network::client::{OutboundError, OutboundHttpClient, OutboundRequest, ProxyPolicy};
use axum::http::{HeaderMap, Method, StatusCode, header};
use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fmt::Write as _,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
use url::Url;

const FAVICON_SERVICE: &str = "https://faviconsnap.com/api/favicon";
const LOGO_TIMEOUT: Duration = Duration::from_secs(8);
pub const MAX_LOGO_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedProviderLogo {
    pub domain: String,
    pub mime_type: String,
    pub version: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ProviderLogoError {
    #[error("官网地址无效")]
    InvalidWebsite,
    #[error("官网地址为空")]
    EmptyWebsite,
    #[error("图标服务返回状态码 {0}")]
    HttpStatus(StatusCode),
    #[error("图标响应缺少图片类型")]
    MissingMime,
    #[error("不支持的图标类型: {0}")]
    UnsupportedMime(String),
    #[error("图标文件超过 1 MiB")]
    TooLarge,
    #[error("图标网络请求失败: {0}")]
    Network(#[from] OutboundError),
    #[error("读取图标响应失败: {0}")]
    Response(String),
    #[error("图标缓存失败: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Clone)]
pub struct ProviderLogoService {
    cache_dir: PathBuf,
    client: OutboundHttpClient,
    service_url: Url,
    attempted: Arc<Mutex<HashSet<String>>>,
}

impl ProviderLogoService {
    pub fn new(cache_dir: PathBuf, client: OutboundHttpClient) -> Self {
        Self::with_service_url(
            cache_dir,
            client,
            Url::parse(FAVICON_SERVICE).expect("固定图标服务地址必须有效"),
        )
    }

    fn with_service_url(cache_dir: PathBuf, client: OutboundHttpClient, service_url: Url) -> Self {
        Self {
            cache_dir,
            client,
            service_url,
            attempted: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    pub fn normalized_domain(website_url: &str) -> Result<Option<String>, ProviderLogoError> {
        let website_url = website_url.trim();
        if website_url.is_empty() {
            return Ok(None);
        }
        let url = Url::parse(website_url).map_err(|_| ProviderLogoError::InvalidWebsite)?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err(ProviderLogoError::InvalidWebsite);
        }
        let host = url.host_str().ok_or(ProviderLogoError::InvalidWebsite)?;
        Ok(Some(host.to_ascii_lowercase()))
    }

    pub fn claim_attempt(&self, provider_id: &str, domain: &str, force: bool) -> bool {
        let key = format!("{provider_id}\n{domain}");
        let Ok(mut attempted) = self.attempted.lock() else {
            return false;
        };
        if force {
            attempted.insert(key);
            return true;
        }
        attempted.insert(key)
    }

    pub async fn fetch_and_cache(
        &self,
        provider_id: &str,
        domain: &str,
        proxy_policy: ProxyPolicy,
    ) -> Result<CachedProviderLogo, ProviderLogoError> {
        let domain = domain.trim().to_ascii_lowercase();
        if domain.is_empty() {
            return Err(ProviderLogoError::EmptyWebsite);
        }
        let mut request_url = self.service_url.clone();
        request_url
            .query_pairs_mut()
            .clear()
            .append_pair("url", &domain);
        let mut headers = HeaderMap::new();
        headers.insert(
            header::ACCEPT,
            "image/png,image/jpeg,image/webp,image/x-icon,image/vnd.microsoft.icon"
                .parse()
                .unwrap(),
        );
        let response = self
            .client
            .send_without_redirects(OutboundRequest {
                proxy_policy,
                method: Method::GET,
                url: request_url,
                headers,
                body: Vec::new(),
                timeout: Some(LOGO_TIMEOUT),
            })
            .await?;
        if !response.status().is_success() {
            return Err(ProviderLogoError::HttpStatus(response.status()));
        }
        if response
            .content_length()
            .is_some_and(|length| length > MAX_LOGO_BYTES as u64)
        {
            return Err(ProviderLogoError::TooLarge);
        }
        let mime_type = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split(';').next())
            .map(str::trim)
            .map(str::to_ascii_lowercase)
            .ok_or(ProviderLogoError::MissingMime)?;
        let extension = extension_for_mime(&mime_type)?;
        let mut bytes = Vec::new();
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|error| ProviderLogoError::Response(error.to_string()))?;
            if bytes.len().saturating_add(chunk.len()) > MAX_LOGO_BYTES {
                return Err(ProviderLogoError::TooLarge);
            }
            bytes.extend_from_slice(&chunk);
        }

        let version = sha256_hex(&bytes);
        let path = self.cache_path(provider_id, &domain, extension);
        let parent = path.parent().expect("缓存文件必须有父目录");
        std::fs::create_dir_all(parent)?;
        let temporary = parent.join(format!(
            ".{}.{}.tmp",
            sha256_hex(domain.as_bytes()),
            uuid::Uuid::new_v4()
        ));
        std::fs::write(&temporary, &bytes)?;
        if let Err(error) = std::fs::rename(&temporary, &path) {
            let _ = std::fs::remove_file(&temporary);
            return Err(ProviderLogoError::Io(error));
        }
        Ok(CachedProviderLogo {
            domain,
            mime_type,
            version,
        })
    }

    pub fn read_cached(
        &self,
        provider_id: &str,
        domain: &str,
        mime_type: &str,
        version: &str,
    ) -> Result<Option<Vec<u8>>, ProviderLogoError> {
        let extension = extension_for_mime(mime_type)?;
        let path = self.cache_path(provider_id, domain, extension);
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(ProviderLogoError::Io(error)),
        };
        if bytes.len() > MAX_LOGO_BYTES || sha256_hex(&bytes) != version {
            return Ok(None);
        }
        Ok(Some(bytes))
    }

    pub fn remove_cached(&self, provider_id: &str) -> Result<(), ProviderLogoError> {
        let directory = self.provider_cache_dir(provider_id);
        match std::fs::remove_dir_all(directory) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(ProviderLogoError::Io(error)),
        }
    }

    fn provider_cache_dir(&self, provider_id: &str) -> PathBuf {
        self.cache_dir.join(sha256_hex(provider_id.as_bytes()))
    }

    fn cache_path(&self, provider_id: &str, domain: &str, extension: &str) -> PathBuf {
        self.provider_cache_dir(provider_id).join(format!(
            "{}.{}",
            sha256_hex(domain.as_bytes()),
            extension
        ))
    }
}

fn extension_for_mime(mime_type: &str) -> Result<&'static str, ProviderLogoError> {
    match mime_type.trim().to_ascii_lowercase().as_str() {
        "image/x-icon" | "image/vnd.microsoft.icon" => Ok("ico"),
        "image/png" => Ok("png"),
        "image/jpeg" => Ok("jpg"),
        "image/webp" => Ok("webp"),
        _ => Err(ProviderLogoError::UnsupportedMime(mime_type.to_string())),
    }
}

fn sha256_hex(value: &[u8]) -> String {
    Sha256::digest(value)
        .iter()
        .fold(String::with_capacity(64), |mut output, byte| {
            let _ = write!(output, "{byte:02x}");
            output
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::{
        client::OutboundHttpClient, monitor::ProxyState, proxy::StaticProxyResolver,
    };
    use axum::{
        Router,
        body::Body,
        extract::Query,
        http::{Response, StatusCode, header},
        response::IntoResponse,
        routing::get,
    };
    use std::collections::HashMap;
    use std::sync::Arc;

    async fn service_for(app: Router) -> (ProviderLogoService, tempfile::TempDir) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let state = ProxyState::from_resolver(Arc::new(StaticProxyResolver::direct()));
        let client = OutboundHttpClient::direct_for_tests(state);
        let directory = tempfile::tempdir().unwrap();
        let service = ProviderLogoService::with_service_url(
            directory.path().to_path_buf(),
            client,
            Url::parse(&format!("http://{address}/api/favicon")).unwrap(),
        );
        (service, directory)
    }

    #[test]
    fn extracts_only_the_normalized_website_domain() {
        assert_eq!(
            ProviderLogoService::normalized_domain("https://www.google.com/about?q=1#x").unwrap(),
            Some("www.google.com".into())
        );
        assert_eq!(ProviderLogoService::normalized_domain("  ").unwrap(), None);
        assert!(ProviderLogoService::normalized_domain("file:///tmp/logo.png").is_err());
    }

    #[tokio::test]
    async fn fetches_valid_images_and_round_trips_the_cache() {
        let app = Router::new().route(
            "/api/favicon",
            get(|Query(query): Query<HashMap<String, String>>| async move {
                assert_eq!(query.get("url").map(String::as_str), Some("www.google.com"));
                ([(header::CONTENT_TYPE, "image/png")], b"valid-png".to_vec())
            }),
        );
        let (service, _directory) = service_for(app).await;

        let cached = service
            .fetch_and_cache("provider-1", "www.google.com", ProxyPolicy::Direct)
            .await
            .unwrap();
        let bytes = service
            .read_cached(
                "provider-1",
                &cached.domain,
                &cached.mime_type,
                &cached.version,
            )
            .unwrap();

        assert_eq!(cached.domain, "www.google.com");
        assert_eq!(cached.mime_type, "image/png");
        assert_eq!(bytes.as_deref(), Some(b"valid-png".as_slice()));
        service.remove_cached("provider-1").unwrap();
        assert_eq!(
            service
                .read_cached(
                    "provider-1",
                    &cached.domain,
                    &cached.mime_type,
                    &cached.version
                )
                .unwrap(),
            None
        );
    }

    #[tokio::test]
    async fn rejects_html_and_oversized_responses() {
        let html_app = Router::new().route(
            "/api/favicon",
            get(|| async { ([(header::CONTENT_TYPE, "text/html")], "<html></html>") }),
        );
        let (html_service, _directory) = service_for(html_app).await;
        assert!(matches!(
            html_service
                .fetch_and_cache("provider-1", "example.com", ProxyPolicy::Direct)
                .await,
            Err(ProviderLogoError::UnsupportedMime(_))
        ));

        let oversized_app = Router::new().route(
            "/api/favicon",
            get(|| async {
                Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, "image/png")
                    .body(Body::from(vec![0_u8; MAX_LOGO_BYTES + 1]))
                    .unwrap()
                    .into_response()
            }),
        );
        let (oversized_service, _directory) = service_for(oversized_app).await;
        assert!(matches!(
            oversized_service
                .fetch_and_cache("provider-1", "example.com", ProxyPolicy::Direct)
                .await,
            Err(ProviderLogoError::TooLarge)
        ));
    }

    #[tokio::test]
    async fn rejects_redirect_responses() {
        let app = Router::new().route(
            "/api/favicon",
            get(|| async { (StatusCode::FOUND, [(header::LOCATION, "/other")]).into_response() }),
        );
        let (service, _directory) = service_for(app).await;

        assert!(matches!(
            service
                .fetch_and_cache("provider-1", "example.com", ProxyPolicy::Direct)
                .await,
            Err(ProviderLogoError::HttpStatus(StatusCode::FOUND))
        ));
    }
}
