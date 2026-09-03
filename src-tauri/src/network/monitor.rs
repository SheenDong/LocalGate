use super::proxy::{ProxyError, ProxyResolver, ProxyRoute, ProxySnapshot, SystemProxyResolver};
#[cfg(target_os = "macos")]
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use url::Url;

#[derive(Clone)]
pub struct ProxyState {
    current: Arc<RwLock<Arc<ProxySnapshot>>>,
}

impl ProxyState {
    pub fn from_resolver(resolver: Arc<dyn ProxyResolver>) -> Self {
        Self {
            current: Arc::new(RwLock::new(Arc::new(ProxySnapshot {
                generation: 1,
                resolver,
                error: None,
            }))),
        }
    }

    pub fn snapshot(&self) -> Arc<ProxySnapshot> {
        self.current
            .read()
            .expect("proxy state lock poisoned")
            .clone()
    }

    pub fn resolve(&self, url: &Url) -> Result<Vec<ProxyRoute>, ProxyError> {
        let snapshot = self.snapshot();
        snapshot.resolver.resolve(url)
    }

    pub fn replace(&self, resolver: Arc<dyn ProxyResolver>, error: Option<String>) {
        let mut current = self.current.write().expect("proxy state lock poisoned");
        let generation = current.generation.saturating_add(1);
        *current = Arc::new(ProxySnapshot {
            generation,
            resolver,
            error,
        });
    }

    pub fn replace_error(&self, error: String) {
        let mut current = self.current.write().expect("proxy state lock poisoned");
        let snapshot = Arc::clone(&*current);
        *current = Arc::new(ProxySnapshot {
            generation: snapshot.generation,
            resolver: snapshot.resolver.clone(),
            error: Some(error),
        });
    }
}

pub struct SystemProxyMonitor {
    state: ProxyState,
    #[cfg(target_os = "macos")]
    native: *mut std::ffi::c_void,
    #[cfg(target_os = "macos")]
    context: *mut NativeMonitorContext,
}

#[cfg(target_os = "macos")]
unsafe impl Send for SystemProxyMonitor {}

impl Drop for SystemProxyMonitor {
    fn drop(&mut self) {
        #[cfg(target_os = "macos")]
        unsafe {
            if !self.native.is_null() {
                lg_system_proxy_monitor_stop(self.native);
                self.native = std::ptr::null_mut();
            }
            if !self.context.is_null() {
                drop(Box::from_raw(self.context));
                self.context = std::ptr::null_mut();
            }
        }
    }
}

impl SystemProxyMonitor {
    pub fn start() -> Result<Self, ProxyError> {
        let state = ProxyState::from_resolver(Arc::new(SystemProxyResolver::capture()?));
        #[cfg(target_os = "macos")]
        {
            let token = unsafe { lg_system_proxy_configuration_token() };
            let context = Box::into_raw(Box::new(NativeMonitorContext {
                state: state.clone(),
                token: AtomicU64::new(token),
            }));
            let native = unsafe { lg_system_proxy_monitor_start(proxy_changed, context.cast()) };
            if native.is_null() {
                unsafe {
                    drop(Box::from_raw(context));
                }
                return Err(ProxyError::Unavailable(
                    "无法监听 macOS 系统代理变化".into(),
                ));
            }
            Ok(Self {
                state,
                native,
                context,
            })
        }
        #[cfg(not(target_os = "macos"))]
        {
            Ok(Self { state })
        }
    }

    pub fn state(&self) -> ProxyState {
        self.state.clone()
    }

    pub fn shutdown(self) {}
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn lg_system_proxy_monitor_start(
        callback: extern "C" fn(*mut std::ffi::c_void),
        context: *mut std::ffi::c_void,
    ) -> *mut std::ffi::c_void;
    fn lg_system_proxy_monitor_stop(monitor: *mut std::ffi::c_void);
    fn lg_system_proxy_configuration_token() -> u64;
}

#[cfg(target_os = "macos")]
struct NativeMonitorContext {
    state: ProxyState,
    token: AtomicU64,
}

#[cfg(target_os = "macos")]
extern "C" fn proxy_changed(context: *mut std::ffi::c_void) {
    if context.is_null() {
        return;
    }
    let context = unsafe { &*(context.cast::<NativeMonitorContext>()) };
    let token = unsafe { lg_system_proxy_configuration_token() };
    if context.token.swap(token, Ordering::SeqCst) == token {
        return;
    }
    let _ =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || match SystemProxyResolver::capture() {
                Ok(resolver) => context.state.replace(Arc::new(resolver), None),
                Err(error) => context.state.replace_error(error.to_string()),
            },
        ));
}

#[cfg(test)]
mod tests {
    use super::{ProxyState, SystemProxyMonitor};
    use crate::network::proxy::{ProxyRoute, StaticProxyResolver};
    use std::sync::Arc;
    use url::Url;

    #[test]
    fn proxy_state_publishes_immutable_generations() {
        let state = ProxyState::from_resolver(Arc::new(
            StaticProxyResolver::new(vec![ProxyRoute::Http("http://old:1".into())]).unwrap(),
        ));
        let old = state.snapshot();
        assert_eq!(old.generation, 1);
        state.replace(Arc::new(StaticProxyResolver::direct()), None);
        let current = state.snapshot();
        assert_eq!(current.generation, 2);
        assert_eq!(
            state
                .resolve(&Url::parse("https://example.com").unwrap())
                .unwrap(),
            vec![ProxyRoute::Direct]
        );
        assert_eq!(
            old.resolver
                .resolve(&Url::parse("https://example.com").unwrap())
                .unwrap(),
            vec![ProxyRoute::Http("http://old:1".into())]
        );
    }

    #[test]
    fn failed_refresh_keeps_previous_routes_and_records_error() {
        let state = ProxyState::from_resolver(Arc::new(StaticProxyResolver::direct()));
        state.replace_error("PAC 执行失败".into());
        let current = state.snapshot();
        assert_eq!(current.generation, 1);
        assert_eq!(current.error.as_deref(), Some("PAC 执行失败"));
        assert_eq!(
            state
                .resolve(&Url::parse("https://example.com").unwrap())
                .unwrap(),
            vec![ProxyRoute::Direct]
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn native_system_monitor_starts_and_stops() {
        let monitor = SystemProxyMonitor::start().unwrap();
        assert_eq!(monitor.state().snapshot().generation, 1);
        monitor.shutdown();
    }
}
