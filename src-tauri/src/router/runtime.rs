use super::forwarder::{UpstreamAuth, UpstreamEndpoint};
use super::listener::{RouterConfig, RouterService, RouterServiceExit};
use crate::domain::provider::Protocol;
use crate::domain::provider_address::effective_address;
use crate::network::client::OutboundHttpClient;
use crate::request_lifecycle::RequestLifecycleHub;
use crate::router::snapshot::RoutingSnapshot;
use crate::storage::config_store::ConfigStore;
use crate::storage::credential_store::CredentialStore;
use crate::storage::request_store::RequestStore;
use std::net::SocketAddr;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
    mpsc,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouterStatus {
    Running,
    Stopped,
    Failed,
}

pub enum RouterToggle {
    Start,
    Stop(RouterRuntime),
    Recover(RouterRuntime),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RouterToggleKind {
    Start,
    Stop,
    Recover,
}

#[derive(Debug, Clone, Copy)]
struct RouterLifecycle {
    stable_status: RouterStatus,
    transition: Option<RouterToggleKind>,
    generation: u64,
}

impl Default for RouterLifecycle {
    fn default() -> Self {
        Self {
            stable_status: RouterStatus::Stopped,
            transition: None,
            generation: 0,
        }
    }
}

impl RouterLifecycle {
    fn status(&self) -> RouterStatus {
        self.stable_status
    }

    fn begin(&mut self, has_runtime: bool) -> Option<RouterToggleKind> {
        if self.transition.is_some() {
            return None;
        }
        let next = match self.stable_status {
            RouterStatus::Running => RouterToggleKind::Stop,
            RouterStatus::Stopped => RouterToggleKind::Start,
            RouterStatus::Failed if has_runtime => RouterToggleKind::Recover,
            RouterStatus::Failed => RouterToggleKind::Start,
        };
        self.transition = Some(next);
        Some(next)
    }

    fn finish_running(&mut self) -> u64 {
        self.generation = self.generation.saturating_add(1);
        self.stable_status = RouterStatus::Running;
        self.transition = None;
        self.generation
    }

    fn finish_stopped(&mut self) {
        self.stable_status = RouterStatus::Stopped;
        self.transition = None;
    }

    fn finish_failed(&mut self) {
        self.stable_status = RouterStatus::Failed;
        self.transition = None;
    }

    fn mark_unexpected_exit(&mut self, generation: u64) -> bool {
        if self.generation != generation
            || self.stable_status != RouterStatus::Running
            || self.transition.is_some()
        {
            return false;
        }
        self.finish_failed();
        true
    }
}

struct RouterRuntimeSlot {
    runtime: Option<RouterRuntime>,
    lifecycle: RouterLifecycle,
    last_error: Option<String>,
}

pub struct RouterRuntimeState {
    inner: Mutex<RouterRuntimeSlot>,
}

impl RouterRuntimeState {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(RouterRuntimeSlot {
                runtime: None,
                lifecycle: RouterLifecycle::default(),
                last_error: None,
            }),
        }
    }

    pub fn status(&self) -> RouterStatus {
        self.inner
            .lock()
            .map(|slot| slot.lifecycle.status())
            .unwrap_or(RouterStatus::Failed)
    }

    pub fn is_running(&self) -> bool {
        self.status() == RouterStatus::Running
    }

    pub fn has_runtime(&self) -> Result<bool, String> {
        Ok(self
            .inner
            .lock()
            .map_err(|_| "router runtime lock poisoned".to_string())?
            .runtime
            .is_some())
    }

    pub fn begin_toggle(&self) -> Result<Option<RouterToggle>, String> {
        let mut slot = self
            .inner
            .lock()
            .map_err(|_| "router runtime lock poisoned".to_string())?;
        let has_runtime = slot.runtime.is_some();
        let kind = slot.lifecycle.begin(has_runtime);
        Ok(match kind {
            None => None,
            Some(RouterToggleKind::Start) => Some(RouterToggle::Start),
            Some(RouterToggleKind::Stop) => {
                Some(RouterToggle::Stop(slot.runtime.take().ok_or_else(
                    || "router runtime is unavailable".to_string(),
                )?))
            }
            Some(RouterToggleKind::Recover) => {
                Some(RouterToggle::Recover(slot.runtime.take().ok_or_else(
                    || "router runtime is unavailable".to_string(),
                )?))
            }
        })
    }

    pub fn finish_running(&self, runtime: RouterRuntime) -> Result<u64, String> {
        let mut slot = self
            .inner
            .lock()
            .map_err(|_| "router runtime lock poisoned".to_string())?;
        slot.runtime = Some(runtime);
        slot.last_error = None;
        Ok(slot.lifecycle.finish_running())
    }

    pub fn finish_stopped(&self) -> Result<(), String> {
        let mut slot = self
            .inner
            .lock()
            .map_err(|_| "router runtime lock poisoned".to_string())?;
        slot.runtime = None;
        slot.last_error = None;
        slot.lifecycle.finish_stopped();
        Ok(())
    }

    pub fn finish_failed(&self, reason: String) -> Result<(), String> {
        let mut slot = self
            .inner
            .lock()
            .map_err(|_| "router runtime lock poisoned".to_string())?;
        slot.last_error = Some(reason);
        slot.lifecycle.finish_failed();
        Ok(())
    }

    pub fn fail_if_current(
        &self,
        generation: u64,
        reason: String,
    ) -> Result<Option<RouterRuntime>, String> {
        let mut slot = self
            .inner
            .lock()
            .map_err(|_| "router runtime lock poisoned".to_string())?;
        if !slot.lifecycle.mark_unexpected_exit(generation) {
            return Ok(None);
        }
        slot.last_error = Some(reason);
        Ok(slot.runtime.take())
    }

    pub fn take_for_exit(&self) -> Option<RouterRuntime> {
        self.inner
            .lock()
            .ok()
            .and_then(|mut slot| slot.runtime.take())
    }

    pub fn reload(
        &self,
        store: &ConfigStore,
        credentials: &dyn CredentialStore,
    ) -> Result<(), String> {
        let slot = self
            .inner
            .lock()
            .map_err(|_| "router runtime lock poisoned".to_string())?;
        if let Some(runtime) = slot.runtime.as_ref() {
            runtime.reload(store, credentials);
        }
        Ok(())
    }

    pub fn snapshot(&self) -> Option<Arc<RoutingSnapshot>> {
        self.inner
            .lock()
            .ok()
            .and_then(|slot| slot.runtime.as_ref().and_then(RouterRuntime::snapshot))
    }
}

pub struct StartedRouterRuntime {
    pub runtime: RouterRuntime,
    pub exits: mpsc::Receiver<RouterServiceExit>,
}

pub struct RouterRuntime {
    pub openai: RouterService,
    pub anthropic: RouterService,
    generation: AtomicU64,
}

impl RouterRuntime {
    pub async fn start(
        store: &ConfigStore,
        credentials: &dyn CredentialStore,
        request_store: RequestStore,
        lifecycle: RequestLifecycleHub,
        outbound: OutboundHttpClient,
    ) -> Result<Self, std::io::Error> {
        Ok(Self::start_observed(
            store,
            credentials,
            request_store,
            lifecycle,
            outbound,
            std::path::PathBuf::new(),
        )
        .await?
        .runtime)
    }

    pub async fn start_observed(
        store: &ConfigStore,
        credentials: &dyn CredentialStore,
        request_store: RequestStore,
        lifecycle: RequestLifecycleHub,
        outbound: OutboundHttpClient,
        image_root: std::path::PathBuf,
    ) -> Result<StartedRouterRuntime, std::io::Error> {
        let (exit_sender, exits) = mpsc::channel();
        let openai_endpoints = endpoints_for(store, Protocol::OpenAi, credentials);
        let anthropic_endpoints = endpoints_for(store, Protocol::Anthropic, credentials);
        let openai = RouterService::start_with_exit_reporter(
            RouterConfig {
                listen_addr: SocketAddr::from(([127, 0, 0, 1], 8317)),
                image_root: image_root.clone(),
                endpoints: openai_endpoints,
                protocol: "openai".into(),
                request_store: request_store.clone(),
                lifecycle: lifecycle.clone(),
                outbound: outbound.clone(),
            },
            Some(exit_sender.clone()),
        )
        .await?;
        let anthropic = match RouterService::start_with_exit_reporter(
            RouterConfig {
                listen_addr: SocketAddr::from(([127, 0, 0, 1], 8318)),
                image_root: image_root.clone(),
                endpoints: anthropic_endpoints,
                protocol: "anthropic".into(),
                request_store,
                lifecycle,
                outbound,
            },
            Some(exit_sender),
        )
        .await
        {
            Ok(service) => service,
            Err(error) => {
                openai.shutdown().await;
                return Err(error);
            }
        };
        let snapshot = Arc::new(RoutingSnapshot::build(store, credentials, 1));
        openai.set_snapshot(snapshot.clone());
        anthropic.set_snapshot(snapshot);
        Ok(StartedRouterRuntime {
            runtime: Self {
                openai,
                anthropic,
                generation: AtomicU64::new(1),
            },
            exits,
        })
    }

    pub fn reload(&self, store: &ConfigStore, credentials: &dyn CredentialStore) {
        self.openai
            .set_endpoints(endpoints_for(store, Protocol::OpenAi, credentials));
        self.anthropic
            .set_endpoints(endpoints_for(store, Protocol::Anthropic, credentials));
        let generation = self
            .generation
            .fetch_add(1, Ordering::SeqCst)
            .saturating_add(1);
        let snapshot = Arc::new(RoutingSnapshot::build(store, credentials, generation));
        self.openai.set_snapshot(snapshot.clone());
        self.anthropic.set_snapshot(snapshot);
    }

    pub fn snapshot(&self) -> Option<Arc<RoutingSnapshot>> {
        self.openai.snapshot()
    }

    pub async fn shutdown(self) {
        self.openai.shutdown().await;
        self.anthropic.shutdown().await;
    }
}

fn endpoints_for(
    store: &ConfigStore,
    protocol: Protocol,
    credentials: &dyn CredentialStore,
) -> Vec<UpstreamEndpoint> {
    store
        .list_providers()
        .unwrap_or_default()
        .into_iter()
        .flat_map(|provider| {
            if !provider.enabled {
                return Vec::new();
            }
            let common_base_url = provider.base_url.clone();
            let full_url = provider.full_url;
            provider
                .endpoints
                .into_iter()
                .filter_map(|endpoint| {
                    (endpoint.protocol == protocol && endpoint.enabled)
                        .then(|| {
                            let base_url = effective_address(&common_base_url, &endpoint.base_url)
                                .ok()?
                                .to_string();
                            Some(UpstreamEndpoint {
                                id: format!("{}:{protocol:?}", provider.id),
                                provider_id: provider.id.clone(),
                                provider_name: provider.name.clone(),
                                base_url,
                                full_url,
                                proxy_policy: provider.use_system_proxy.into(),
                                api_key: credentials.get(&provider.id).ok().flatten(),
                                priority: endpoint.priority,
                                auth: match protocol {
                                    Protocol::OpenAi => UpstreamAuth::Bearer,
                                    Protocol::Anthropic => UpstreamAuth::AnthropicApiKey,
                                },
                                capabilities: Vec::new(),
                                provider_order: 0,
                            })
                        })
                        .flatten()
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{RouterLifecycle, RouterStatus, RouterToggleKind};

    #[test]
    fn keeps_previous_stable_status_during_start_and_stop() {
        let mut lifecycle = RouterLifecycle::default();

        assert_eq!(lifecycle.begin(false), Some(RouterToggleKind::Start));
        assert_eq!(lifecycle.status(), RouterStatus::Stopped);
        let generation = lifecycle.finish_running();

        assert_eq!(lifecycle.begin(true), Some(RouterToggleKind::Stop));
        assert_eq!(lifecycle.status(), RouterStatus::Running);
        lifecycle.finish_stopped();

        assert_eq!(lifecycle.status(), RouterStatus::Stopped);
        assert_eq!(generation, 1);
    }

    #[test]
    fn current_unexpected_exit_fails_but_stale_exit_keeps_running() {
        let mut lifecycle = RouterLifecycle::default();
        lifecycle.begin(false);
        let generation = lifecycle.finish_running();

        assert!(!lifecycle.mark_unexpected_exit(generation + 1));
        assert_eq!(lifecycle.status(), RouterStatus::Running);
        assert!(lifecycle.mark_unexpected_exit(generation));

        assert_eq!(lifecycle.status(), RouterStatus::Failed);
    }

    #[test]
    fn failed_state_recovers_existing_runtime_or_starts_without_one() {
        let mut failed_with_runtime = RouterLifecycle::default();
        failed_with_runtime.begin(false);
        failed_with_runtime.finish_running();
        failed_with_runtime.mark_unexpected_exit(1);

        assert_eq!(
            failed_with_runtime.begin(true),
            Some(RouterToggleKind::Recover)
        );

        let mut failed_without_runtime = RouterLifecycle::default();
        failed_without_runtime.finish_failed();

        assert_eq!(
            failed_without_runtime.begin(false),
            Some(RouterToggleKind::Start)
        );
    }

    #[test]
    fn second_toggle_is_ignored_while_transition_is_in_progress() {
        let mut lifecycle = RouterLifecycle::default();

        assert_eq!(lifecycle.begin(false), Some(RouterToggleKind::Start));
        assert_eq!(lifecycle.begin(false), None);
    }
}
