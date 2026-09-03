use std::fmt;
use std::sync::Arc;
use url::Url;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ProxyRoute {
    Direct,
    Http(String),
    Https(String),
    Socks5(String),
}

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum ProxyError {
    #[error("系统代理规则解析失败: {0}")]
    InvalidRoute(String),
    #[error("系统代理不可用: {0}")]
    Unavailable(String),
}

pub trait ProxyResolver: Send + Sync {
    fn resolve(&self, url: &Url) -> Result<Vec<ProxyRoute>, ProxyError>;
}

#[derive(Clone)]
pub struct ProxySnapshot {
    pub generation: u64,
    pub resolver: Arc<dyn ProxyResolver>,
    pub error: Option<String>,
}

impl fmt::Debug for ProxySnapshot {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ProxySnapshot")
            .field("generation", &self.generation)
            .field("error", &self.error)
            .finish()
    }
}

#[derive(Debug, Clone)]
pub struct StaticProxyResolver {
    routes: Vec<ProxyRoute>,
}

impl StaticProxyResolver {
    pub fn new(routes: Vec<ProxyRoute>) -> Result<Self, ProxyError> {
        if routes.is_empty() {
            return Err(ProxyError::Unavailable("系统代理没有返回线路".into()));
        }
        Ok(Self { routes })
    }

    pub fn direct() -> Self {
        Self {
            routes: vec![ProxyRoute::Direct],
        }
    }
}

impl ProxyResolver for StaticProxyResolver {
    fn resolve(&self, _url: &Url) -> Result<Vec<ProxyRoute>, ProxyError> {
        Ok(self.routes.clone())
    }
}

pub struct SystemProxyResolver {
    #[cfg(target_os = "macos")]
    snapshot: *mut std::ffi::c_void,
}

impl SystemProxyResolver {
    pub fn capture() -> Result<Self, ProxyError> {
        #[cfg(target_os = "macos")]
        {
            let snapshot = unsafe { lg_system_proxy_snapshot_create() };
            if snapshot.is_null() {
                return Err(ProxyError::Unavailable("无法读取 macOS 系统代理".into()));
            }
            Ok(Self { snapshot })
        }
        #[cfg(not(target_os = "macos"))]
        {
            Ok(Self {})
        }
    }
}

#[cfg(target_os = "macos")]
unsafe impl Send for SystemProxyResolver {}
#[cfg(target_os = "macos")]
unsafe impl Sync for SystemProxyResolver {}

#[cfg(target_os = "macos")]
impl Drop for SystemProxyResolver {
    fn drop(&mut self) {
        unsafe { lg_system_proxy_snapshot_release(self.snapshot) }
    }
}

impl ProxyResolver for SystemProxyResolver {
    fn resolve(&self, url: &Url) -> Result<Vec<ProxyRoute>, ProxyError> {
        system_routes_for_url(self, url)
    }
}

pub fn parse_route(kind: &str, host: &str, port: u16) -> Result<ProxyRoute, ProxyError> {
    let kind = kind.trim().to_ascii_uppercase();
    if kind == "DIRECT" || kind == "NONE" {
        return Ok(ProxyRoute::Direct);
    }
    let host = host.trim();
    if host.is_empty() || port == 0 {
        return Err(ProxyError::InvalidRoute("代理主机或端口为空".into()));
    }
    let host = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    match kind.as_str() {
        "HTTP" => Ok(ProxyRoute::Http(format!("http://{host}:{port}"))),
        "HTTPS" => Ok(ProxyRoute::Https(format!("https://{host}:{port}"))),
        "SOCKS" | "SOCKS5" => Ok(ProxyRoute::Socks5(format!("socks5://{host}:{port}"))),
        _ => Err(ProxyError::InvalidRoute(format!(
            "不支持的代理类型: {kind}"
        ))),
    }
}

#[cfg(target_os = "macos")]
#[repr(C)]
#[derive(Clone, Copy)]
struct NativeProxyRoute {
    kind: i32,
    port: u16,
    host: [std::ffi::c_char; 1024],
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn lg_system_proxy_snapshot_create() -> *mut std::ffi::c_void;
    fn lg_system_proxy_snapshot_release(snapshot: *mut std::ffi::c_void);
    fn lg_system_proxy_routes(
        snapshot: *mut std::ffi::c_void,
        url: *const std::ffi::c_char,
        routes: *mut NativeProxyRoute,
        capacity: usize,
    ) -> isize;
}

fn system_routes_for_url(
    resolver: &SystemProxyResolver,
    url: &Url,
) -> Result<Vec<ProxyRoute>, ProxyError> {
    #[cfg(target_os = "macos")]
    {
        use std::ffi::{CStr, CString};
        let url = CString::new(url.as_str())
            .map_err(|_| ProxyError::InvalidRoute("URL 包含无效字符".into()))?;
        let mut native = vec![
            NativeProxyRoute {
                kind: 0,
                port: 0,
                host: [0; 1024]
            };
            8
        ];
        let count = unsafe {
            lg_system_proxy_routes(
                resolver.snapshot,
                url.as_ptr(),
                native.as_mut_ptr(),
                native.len(),
            )
        };
        if count < 0 {
            return Err(ProxyError::Unavailable("无法读取 macOS 系统代理".into()));
        }
        let count = count as usize;
        if count == 0 || count > native.len() {
            return Err(ProxyError::Unavailable("系统代理没有返回线路".into()));
        }
        native
            .into_iter()
            .take(count)
            .map(|route| {
                let host = unsafe { CStr::from_ptr(route.host.as_ptr()) }
                    .to_str()
                    .map_err(|_| ProxyError::InvalidRoute("代理主机名无效".into()))?;
                let kind = match route.kind {
                    0 => "DIRECT",
                    1 => "HTTP",
                    2 => "HTTPS",
                    3 => "SOCKS",
                    _ => "UNKNOWN",
                };
                parse_route(kind, host, route.port)
            })
            .collect()
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (resolver, url);
        Ok(vec![ProxyRoute::Direct])
    }
}

#[cfg(test)]
mod tests {
    use super::{ProxyRoute, parse_route};

    #[test]
    fn converts_supported_system_proxy_entries() {
        assert_eq!(
            parse_route("HTTP", "proxy.example", 8080).unwrap(),
            ProxyRoute::Http("http://proxy.example:8080".into())
        );
        assert_eq!(
            parse_route("HTTPS", "secure.example", 8443).unwrap(),
            ProxyRoute::Https("https://secure.example:8443".into())
        );
        assert_eq!(
            parse_route("SOCKS", "socks.example", 1080).unwrap(),
            ProxyRoute::Socks5("socks5://socks.example:1080".into())
        );
        assert_eq!(parse_route("DIRECT", "", 0).unwrap(), ProxyRoute::Direct);
    }

    #[test]
    fn rejects_empty_and_unknown_proxy_entries() {
        assert!(parse_route("HTTP", "", 8080).is_err());
        assert!(parse_route("UNKNOWN", "proxy.example", 8080).is_err());
    }
}
