use crate::platform::lifecycle::LifecycleController;
use crate::router::runtime::RouterRuntimeState;
use serde::Serialize;
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSnapshot {
    pub openai_addr: String,
    pub anthropic_addr: String,
    pub router_running: bool,
    pub login_start: bool,
}

#[derive(Default)]
pub struct SettingsState {
    pub lifecycle: Mutex<LifecycleController>,
    pub login_start: Mutex<bool>,
}

pub fn settings_snapshot(
    app: &tauri::AppHandle,
    runtime: &RouterRuntimeState,
) -> Result<SettingsSnapshot, String> {
    use tauri_plugin_autostart::ManagerExt;
    Ok(SettingsSnapshot {
        openai_addr: "127.0.0.1:8317".into(),
        anthropic_addr: "127.0.0.1:8318".into(),
        router_running: runtime.is_running(),
        login_start: app
            .autolaunch()
            .is_enabled()
            .map_err(|error| error.to_string())?,
    })
}

#[tauri::command]
pub fn get_settings(
    app: tauri::AppHandle,
    runtime: tauri::State<'_, RouterRuntimeState>,
) -> Result<SettingsSnapshot, String> {
    settings_snapshot(&app, &runtime)
}

#[tauri::command]
pub fn set_router_running(
    running: bool,
    app: tauri::AppHandle,
    runtime: tauri::State<'_, RouterRuntimeState>,
) -> Result<SettingsSnapshot, String> {
    let result = crate::router::control::set_router_running(&app, running);
    if let Err(error) = &result {
        let _ = runtime.finish_failed(error.clone());
    }
    #[cfg(target_os = "macos")]
    crate::platform::macos::tray::sync_tray_status(&app).map_err(|error| error.to_string())?;
    let result = result?;
    #[cfg(target_os = "macos")]
    if let Some((generation, exits)) = result.monitor {
        crate::platform::macos::tray::monitor_runtime(app.clone(), generation, exits);
    }
    settings_snapshot(&app, &runtime)
}

#[tauri::command]
pub fn set_login_start(
    enabled: bool,
    app: tauri::AppHandle,
    state: tauri::State<'_, SettingsState>,
) -> Result<(), String> {
    use tauri_plugin_autostart::ManagerExt;
    if enabled {
        app.autolaunch()
            .enable()
            .map_err(|error| error.to_string())?;
    } else {
        app.autolaunch()
            .disable()
            .map_err(|error| error.to_string())?;
    }
    *state
        .login_start
        .lock()
        .map_err(|_| "settings lock poisoned")? = enabled;
    Ok(())
}
