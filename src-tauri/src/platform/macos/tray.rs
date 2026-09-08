use serde::Serialize;
use tauri::Emitter;

#[cfg(target_os = "macos")]
pub const TRAY_TITLE: &str = "LocalGate";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayIconKind {
    Running,
    Stopped,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrayPresentation {
    pub icon: TrayIconKind,
    pub tooltip: &'static str,
    pub toggle_label: &'static str,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RouterStatusEvent {
    pub status: &'static str,
}

pub const fn presentation(kind: TrayIconKind) -> TrayPresentation {
    match kind {
        TrayIconKind::Running => TrayPresentation {
            icon: kind,
            tooltip: "LocalGate：运行中",
            toggle_label: "停止 Router",
        },
        TrayIconKind::Stopped => TrayPresentation {
            icon: kind,
            tooltip: "LocalGate：已停止",
            toggle_label: "启动 Router",
        },
        TrayIconKind::Failed => TrayPresentation {
            icon: kind,
            tooltip: "LocalGate：运行异常",
            toggle_label: "启动 Router",
        },
    }
}

pub fn icon_for(kind: TrayIconKind) -> tauri::image::Image<'static> {
    match kind {
        TrayIconKind::Running => tauri::include_image!("./icons/tray/localgate-running@2x.png"),
        TrayIconKind::Stopped => tauri::include_image!("./icons/tray/localgate-stopped@2x.png"),
        TrayIconKind::Failed => tauri::include_image!("./icons/tray/localgate-failed@2x.png"),
    }
}

pub const fn icon_kind_for_status(status: crate::router::runtime::RouterStatus) -> TrayIconKind {
    match status {
        crate::router::runtime::RouterStatus::Running => TrayIconKind::Running,
        crate::router::runtime::RouterStatus::Stopped => TrayIconKind::Stopped,
        crate::router::runtime::RouterStatus::Failed => TrayIconKind::Failed,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    OpenDashboard,
    RefreshBalances,
    ToggleRouter,
    ToggleLoginStart,
    Quit,
}

#[cfg(target_os = "macos")]
struct TrayMenuState {
    toggle: tauri::menu::MenuItem<tauri::Wry>,
}

#[cfg(target_os = "macos")]
struct TrayContextMenuState {
    menu: tauri::menu::Menu<tauri::Wry>,
}

#[cfg(target_os = "macos")]
pub fn install_tray(app: &tauri::AppHandle) -> tauri::Result<()> {
    use crate::router::runtime::RouterRuntimeState;
    use tauri::Manager;
    use tauri::menu::{MenuBuilder, MenuItemBuilder, PredefinedMenuItem};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    let initial = presentation(icon_kind_for_status(
        app.state::<RouterRuntimeState>().status(),
    ));
    let open = MenuItemBuilder::with_id("open", "打开控制台").build(app)?;
    let refresh = MenuItemBuilder::with_id("refresh", "刷新余额").build(app)?;
    let toggle = MenuItemBuilder::with_id("toggle", initial.toggle_label).build(app)?;
    let quit = MenuItemBuilder::with_id("quit", "退出").build(app)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let menu = MenuBuilder::new(app)
        .items(&[&open, &refresh, &toggle, &separator, &quit])
        .build()?;
    app.manage(TrayMenuState { toggle });
    app.manage(TrayContextMenuState { menu: menu.clone() });
    TrayIconBuilder::with_id("main")
        .icon(icon_for(initial.icon))
        .icon_as_template(true)
        .show_menu_on_left_click(false)
        .tooltip(initial.tooltip)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                position,
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                toggle_quick_console(tray.app_handle().clone(), position);
            }
            if let TrayIconEvent::Click {
                button: MouseButton::Right,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle().clone();
                tauri::async_runtime::spawn_blocking(move || show_tray_context_menu(app));
            }
        })
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }
            "toggle" => toggle_router(app.clone()),
            "quit" => app.exit(0),
            _ => {}
        })
        .build(app)?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn show_tray_context_menu(app: tauri::AppHandle) {
    use tauri::Manager;
    use tauri::menu::ContextMenu;

    let Some(window) = app.get_webview_window("main") else {
        eprintln!("Tray 右键菜单宿主窗口缺失");
        return;
    };
    let window = window.as_ref().window();
    if let Err(error) = app.state::<TrayContextMenuState>().menu.popup(window) {
        eprintln!("Tray 右键菜单弹出失败：{error}");
    }
}

#[cfg(target_os = "macos")]
fn toggle_quick_console(app: tauri::AppHandle, cursor: tauri::PhysicalPosition<f64>) {
    use tauri::Manager;
    let Some(window) = app.get_webview_window("quick") else {
        eprintln!("Tray 快捷窗口缺失");
        return;
    };
    if window.is_visible().unwrap_or(false) {
        let _ = window.hide();
        return;
    }

    let scale = window.scale_factor().unwrap_or(1.0);
    let width = 360.0 * scale;
    let x = cursor.x - width + 24.0 * scale;
    let y = cursor.y + 12.0 * scale;
    let _ = window.set_position(tauri::PhysicalPosition::new(x, y));
    let _ = window.show();
    let _ = window.set_focus();
}

#[cfg(target_os = "macos")]
pub fn sync_tray_status(app: &tauri::AppHandle) -> tauri::Result<()> {
    use crate::router::runtime::RouterRuntimeState;
    use tauri::Manager;
    let current = presentation(icon_kind_for_status(
        app.state::<RouterRuntimeState>().status(),
    ));
    let tray = app
        .tray_by_id("main")
        .ok_or_else(|| tauri::Error::AssetNotFound("tray:main".to_string()))?;
    tray.set_icon_with_as_template(Some(icon_for(current.icon)), true)?;
    tray.set_tooltip(Some(current.tooltip))?;
    app.state::<TrayMenuState>()
        .toggle
        .set_text(current.toggle_label)?;
    let status = status_string_for(app.state::<RouterRuntimeState>().status());
    app.emit("localgate://router-status", RouterStatusEvent { status })
        .map_err(|error| error.into())
}

fn status_string_for(status: crate::router::runtime::RouterStatus) -> &'static str {
    match status {
        crate::router::runtime::RouterStatus::Running => "running",
        crate::router::runtime::RouterStatus::Stopped => "stopped",
        crate::router::runtime::RouterStatus::Failed => "failed",
    }
}

#[cfg(target_os = "macos")]
pub fn monitor_runtime(
    app: tauri::AppHandle,
    generation: u64,
    exits: std::sync::mpsc::Receiver<crate::router::listener::RouterServiceExit>,
) {
    use crate::router::runtime::RouterRuntimeState;
    use tauri::Manager;
    tauri::async_runtime::spawn_blocking(move || {
        let Ok(exit) = exits.recv() else {
            return;
        };
        let reason = match exit.error {
            Some(error) => format!("{} 监听异常退出：{error}", exit.protocol),
            None => format!("{} 监听已退出", exit.protocol),
        };
        match app
            .state::<RouterRuntimeState>()
            .fail_if_current(generation, reason)
        {
            Ok(Some(runtime)) => {
                tauri::async_runtime::block_on(runtime.shutdown());
                if let Err(error) = sync_tray_status(&app) {
                    eprintln!("Tray 状态同步失败（监听退出）：{error}");
                }
            }
            Ok(None) => {}
            Err(error) => eprintln!("Router 监听退出处理失败：{error}"),
        }
    });
}

#[cfg(target_os = "macos")]
fn toggle_router(app: tauri::AppHandle) {
    use tauri::Manager;
    let toggle = app.state::<TrayMenuState>().toggle.clone();
    if let Err(error) = toggle.set_enabled(false) {
        eprintln!("Tray 启停菜单禁用失败：{error}");
    }
    tauri::async_runtime::spawn_blocking(move || {
        let target_running = !app
            .state::<crate::router::runtime::RouterRuntimeState>()
            .is_running();
        let monitor = match crate::router::control::set_router_running(&app, target_running) {
            Ok(result) => result.monitor,
            Err(error) => {
                eprintln!("Router 启停失败：{error}");
                if let Err(state_error) = app
                    .state::<crate::router::runtime::RouterRuntimeState>()
                    .finish_failed(error)
                {
                    eprintln!("Router 异常状态记录失败：{state_error}");
                }
                None
            }
        };
        if let Err(error) = sync_tray_status(&app) {
            eprintln!("Tray 状态同步失败（启停完成）：{error}");
        }
        if let Err(error) = toggle.set_enabled(true) {
            eprintln!("Tray 启停菜单恢复失败：{error}");
        }
        if let Some((generation, exits)) = monitor {
            monitor_runtime(app, generation, exits);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{
        TrayIconKind, TrayPresentation, icon_for, icon_kind_for_status, presentation,
        status_string_for,
    };
    use crate::router::runtime::RouterStatus;

    fn alpha_mask(icon: &tauri::image::Image<'_>) -> Vec<u8> {
        icon.rgba().chunks_exact(4).map(|pixel| pixel[3]).collect()
    }

    #[test]
    fn maps_icon_kind_to_distinct_tooltip_and_toggle_copy() {
        assert_eq!(
            presentation(TrayIconKind::Running),
            TrayPresentation {
                icon: TrayIconKind::Running,
                tooltip: "LocalGate：运行中",
                toggle_label: "停止 Router",
            }
        );
        assert_eq!(
            presentation(TrayIconKind::Stopped),
            TrayPresentation {
                icon: TrayIconKind::Stopped,
                tooltip: "LocalGate：已停止",
                toggle_label: "启动 Router",
            }
        );
        assert_eq!(
            presentation(TrayIconKind::Failed),
            TrayPresentation {
                icon: TrayIconKind::Failed,
                tooltip: "LocalGate：运行异常",
                toggle_label: "启动 Router",
            }
        );
    }

    #[test]
    fn embeds_distinct_monochrome_retina_assets() {
        let icons = [
            icon_for(TrayIconKind::Running),
            icon_for(TrayIconKind::Stopped),
            icon_for(TrayIconKind::Failed),
        ];

        for icon in &icons {
            assert_eq!((icon.width(), icon.height()), (44, 36));
            assert!(icon.rgba().chunks_exact(4).any(|pixel| pixel[3] > 0));
            assert!(
                icon.rgba()
                    .chunks_exact(4)
                    .all(|pixel| pixel[0] == pixel[1] && pixel[1] == pixel[2])
            );
        }
        assert_ne!(alpha_mask(&icons[0]), alpha_mask(&icons[1]));
        assert_ne!(alpha_mask(&icons[1]), alpha_mask(&icons[2]));
        assert_ne!(alpha_mask(&icons[0]), alpha_mask(&icons[2]));
    }

    #[test]
    fn maps_router_status_to_the_quick_console_event_payload() {
        assert_eq!(status_string_for(RouterStatus::Running), "running");
        assert_eq!(status_string_for(RouterStatus::Stopped), "stopped");
        assert_eq!(status_string_for(RouterStatus::Failed), "failed");
    }

    #[test]
    fn maps_router_status_to_the_approved_tray_shape() {
        assert_eq!(
            icon_kind_for_status(RouterStatus::Running),
            TrayIconKind::Running
        );
        assert_eq!(
            icon_kind_for_status(RouterStatus::Stopped),
            TrayIconKind::Stopped
        );
        assert_eq!(
            icon_kind_for_status(RouterStatus::Failed),
            TrayIconKind::Failed
        );
    }
}
