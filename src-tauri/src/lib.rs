pub mod balance;
pub mod clients;
pub mod commands;
pub mod domain;
pub mod events;
pub mod images;
pub mod network;
pub mod platform;
mod provider_deletion;
pub mod provider_logo;
pub mod provider_probe;
pub mod request_lifecycle;
pub mod request_metrics;
pub mod router;
pub mod storage;

use std::sync::Arc;
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .manage(router::runtime::RouterRuntimeState::new())
        .manage(balance::runtime::BalanceRuntime::default())
        .manage(commands::settings::SettingsState::default())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            let store = storage::config_store::ConfigStore::open(data_dir.join("router.sqlite3"))?;
            let initial_balance_configs = store.list_enabled_balance_configs()?;
            let credentials = storage::encrypted_credentials::EncryptedCredentialStore::open(
                data_dir.join("credentials.enc"),
            )
            .map_err(|error| -> Box<dyn std::error::Error> { Box::new(error) })?;
            let request_store =
                storage::request_store::RequestStore::open(data_dir.join("router.sqlite3"))?;
            let lifecycle = request_lifecycle::RequestLifecycleHub::new(std::sync::Arc::new(
                platform::request_events::TauriRequestLifecycleSink::new(app.handle().clone()),
            ));
            app.manage(lifecycle.clone());
            let outbound = network::client::OutboundHttpClient::system()
                .map_err(|error| -> Box<dyn std::error::Error> { Box::new(error) })?;
            let runtime_state = app.state::<router::runtime::RouterRuntimeState>();
            let initial_monitor = match tauri::async_runtime::block_on(
                router::runtime::RouterRuntime::start_observed(
                    &store,
                    &credentials,
                    request_store.clone(),
                    lifecycle,
                    outbound.clone(),
                    data_dir.join("generated-images"),
                ),
            ) {
                Ok(started) => {
                    let generation = runtime_state
                        .finish_running(started.runtime)
                        .map_err(|error| -> Box<dyn std::error::Error> { error.into() })?;
                    Some((generation, started.exits))
                }
                Err(error) => {
                    eprintln!("Router startup failed; dashboard will remain available: {error}");
                    runtime_state
                        .finish_failed(error.to_string())
                        .map_err(|error| -> Box<dyn std::error::Error> { error.into() })?;
                    None
                }
            };
            app.manage(commands::providers::ProviderRegistry(
                std::sync::Mutex::new(store),
            ));
            app.manage(commands::providers::CredentialRegistry(Box::new(
                credentials,
            )));
            app.manage(request_store);
            app.manage(provider_logo::ProviderLogoService::new(
                data_dir.join("provider-logos"),
                outbound.clone(),
            ));
            app.manage(outbound);
            let balance_runner = Arc::new(commands::balance::TauriBalanceQueryRunner::new(
                app.handle().clone(),
            ));
            app.manage(tauri::async_runtime::block_on(
                balance::scheduler::start_scheduler(initial_balance_configs, balance_runner),
            ));
            #[cfg(target_os = "macos")]
            {
                if let Err(error) = platform::macos::tray::install_tray(app.handle()) {
                    eprintln!("Tray 安装失败；主窗口仍可使用：{error}");
                }
                if let Some((generation, exits)) = initial_monitor {
                    platform::macos::tray::monitor_runtime(app.handle().clone(), generation, exits);
                }
            }
            #[cfg(not(target_os = "macos"))]
            drop(initial_monitor);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::providers::list_providers,
            commands::providers::read_provider_api_key,
            commands::providers::create_provider,
            commands::providers::update_provider,
            commands::providers::set_provider_enabled,
            commands::providers::delete_provider,
            commands::providers::discover_provider_models,
            commands::providers::inspect_provider_endpoint,
            commands::providers::read_provider_logo,
            commands::app::open_console,
            commands::app::exit_app,
            commands::overview::get_overview,
            commands::requests::list_request_events,
            commands::requests::query_request_events,
            commands::requests::list_request_filter_options,
            commands::requests::get_active_requests,
            commands::balance::get_balance_config,
            commands::balance::validate_balance_config,
            commands::balance::query_balance,
            commands::balance::list_balance_states,
            commands::balance::delete_balance_config,
            commands::clients::list_clients,
            commands::clients::list_client_model_candidates,
            commands::clients::save_client_model_publications,
            commands::clients::get_client_model_mappings,
            commands::clients::save_client_model_mappings,
            commands::clients::preview_client_takeover,
            commands::clients::apply_client_takeover,
            commands::clients::restore_client,
            commands::images::list_image_records,
            commands::images::get_image_record,
            commands::images::delete_image_record,
            commands::routing::get_routing_policy,
            commands::routing::set_routing_provider_order,
            commands::settings::get_settings,
            commands::settings::set_router_running,
            commands::settings::set_login_start,
        ])
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                let _ = window.hide();
            }
            tauri::WindowEvent::Focused(false) if window.label() == "quick" => {
                let _ = window.hide();
            }
            _ => {}
        });
    let app = builder
        .build(tauri::generate_context!())
        .expect("error while building LocalGate");
    app.run(|app, event| {
        if let tauri::RunEvent::Exit = event {
            tauri::async_runtime::block_on(
                app.state::<balance::scheduler::BalanceSchedulerHandle>()
                    .shutdown(),
            );
            if let Some(runtime) = app
                .state::<router::runtime::RouterRuntimeState>()
                .take_for_exit()
            {
                tauri::async_runtime::block_on(runtime.shutdown());
            }
        }
    });
}
