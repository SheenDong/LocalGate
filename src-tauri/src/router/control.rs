use super::listener::RouterServiceExit;
use super::runtime::{RouterRuntime, RouterRuntimeState, RouterStatus, RouterToggle};
use crate::commands::providers::{CredentialRegistry, ProviderRegistry};
use crate::network::client::OutboundHttpClient;
use crate::request_lifecycle::RequestLifecycleHub;
use crate::storage::request_store::RequestStore;
use tauri::Manager;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ControlAction {
    Start,
    Recover,
    Stop,
    Noop,
}

fn action_for(status: RouterStatus, has_runtime: bool, target_running: bool) -> ControlAction {
    match (target_running, status, has_runtime) {
        (true, RouterStatus::Stopped, _) => ControlAction::Start,
        (true, RouterStatus::Failed, true) => ControlAction::Recover,
        (true, RouterStatus::Failed, false) => ControlAction::Start,
        (true, RouterStatus::Running, _) => ControlAction::Noop,
        (false, RouterStatus::Running, _) => ControlAction::Stop,
        (false, RouterStatus::Stopped | RouterStatus::Failed, _) => ControlAction::Noop,
    }
}

pub struct RouterControlResult {
    pub status: RouterStatus,
    pub monitor: Option<(u64, std::sync::mpsc::Receiver<RouterServiceExit>)>,
}

pub fn set_router_running(
    app: &tauri::AppHandle,
    running: bool,
) -> Result<RouterControlResult, String> {
    let state = app.state::<RouterRuntimeState>();
    let action = action_for(state.status(), state.has_runtime()?, running);
    match action {
        ControlAction::Noop => Ok(RouterControlResult {
            status: state.status(),
            monitor: None,
        }),
        ControlAction::Stop => match state.begin_toggle()? {
            Some(RouterToggle::Stop(runtime)) => {
                tauri::async_runtime::block_on(runtime.shutdown());
                state.finish_stopped()?;
                Ok(RouterControlResult {
                    status: state.status(),
                    monitor: None,
                })
            }
            _ => Err("Router 当前状态与目标操作不一致".into()),
        },
        ControlAction::Start | ControlAction::Recover => {
            if matches!(action, ControlAction::Recover) {
                if let Some(RouterToggle::Recover(runtime)) = state.begin_toggle()? {
                    tauri::async_runtime::block_on(runtime.shutdown());
                }
            } else if !matches!(state.begin_toggle()?, Some(RouterToggle::Start)) {
                return Err("Router 当前状态与目标操作不一致".into());
            }
            start_router(app).map(|(generation, exits)| RouterControlResult {
                status: state.status(),
                monitor: Some((generation, exits)),
            })
        }
    }
}

fn start_router(
    app: &tauri::AppHandle,
) -> Result<(u64, std::sync::mpsc::Receiver<RouterServiceExit>), String> {
    let registry = app.state::<ProviderRegistry>();
    let store = registry
        .0
        .lock()
        .map_err(|_| "无法锁定 Router 配置".to_string())?;
    let credentials = app.state::<CredentialRegistry>();
    let request_store = app.state::<RequestStore>().inner().clone();
    let lifecycle = app.state::<RequestLifecycleHub>().inner().clone();
    let outbound = app.state::<OutboundHttpClient>().inner().clone();
    let image_root = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?
        .join("generated-images");
    let started = tauri::async_runtime::block_on(RouterRuntime::start_observed(
        &store,
        credentials.0.as_ref(),
        request_store,
        lifecycle,
        outbound,
        image_root,
    ))
    .map_err(|error| error.to_string())?;
    let generation = app
        .state::<RouterRuntimeState>()
        .finish_running(started.runtime)?;
    Ok((generation, started.exits))
}

#[cfg(test)]
mod tests {
    use super::{ControlAction, action_for};
    use crate::router::runtime::RouterStatus;

    #[test]
    fn running_target_only_starts_stopped_or_failed_runtime() {
        assert_eq!(
            action_for(RouterStatus::Stopped, false, true),
            ControlAction::Start
        );
        assert_eq!(
            action_for(RouterStatus::Failed, true, true),
            ControlAction::Recover
        );
        assert_eq!(
            action_for(RouterStatus::Failed, false, true),
            ControlAction::Start
        );
        assert_eq!(
            action_for(RouterStatus::Running, true, true),
            ControlAction::Noop
        );
    }

    #[test]
    fn stopped_target_only_stops_running_runtime() {
        assert_eq!(
            action_for(RouterStatus::Running, true, false),
            ControlAction::Stop
        );
        assert_eq!(
            action_for(RouterStatus::Stopped, false, false),
            ControlAction::Noop
        );
    }
}
