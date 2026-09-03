use tauri::Emitter;
use tauri::Manager;

#[tauri::command]
pub fn open_console(page: String, app: tauri::AppHandle) -> Result<(), String> {
    if page != "overview" && page != "requests" {
        return Err("不支持的控制台页面".to_string());
    }

    app.emit("localgate://console-navigation", page)
        .map_err(|error| error.to_string())?;
    if let Some(window) = app.get_webview_window("main") {
        window.show().map_err(|error| error.to_string())?;
        window.set_focus().map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub fn exit_app(app: tauri::AppHandle) {
    app.exit(0);
}
