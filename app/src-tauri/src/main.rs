// Hide the console window in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod alerts;
mod autostart;
mod daemon;
mod elevate;
mod export;
#[cfg(target_os = "linux")]
mod gtk_main;
mod icons;
mod limits;
mod lists;
mod look;
mod notify;
#[cfg(any(target_os = "linux", test))]
mod package;
mod ping;
#[cfg(any(target_os = "linux", test))]
mod ping_linux;
mod plan;
mod popup;
mod prefs;
mod region;
mod service;
mod services;
mod signature;
mod tray;
mod tray_icon;
mod update;
mod wifi;
mod window;

use tauri::{Manager, RunEvent, WindowEvent};

fn main() {
    tauri::Builder::default()
        // First, so a second launch stops before it does anything else.
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if !args.iter().any(|a| a == autostart::TRAY_ARG) {
                window::open_main(app);
            }
        }))
        // Managed before `setup` so the state exists before any command runs.
        .manage(daemon::initial_status())
        .manage(icons::IconCache::default())
        .manage(daemon::ConnectionsTask::default())
        .manage(tray::TrayState::default())
        .manage(popup::PopupState::default())
        .setup(|app| {
            let config = app.path().app_config_dir()?;
            let prefs = prefs::PrefsState::new(config.join("prefs.json"));
            let keep = prefs.get().keep_in_tray;
            // An entry written by an earlier version gains the tray argument.
            autostart::refresh_own(keep);
            app.manage(prefs);
            app.manage(alerts::AlertsState::new(config.join("alerts.json")));
            daemon::spawn(app.handle().clone());
            plan::spawn(app.handle().clone());
            alerts::spawn(app.handle().clone());
            app.manage(ping::PingState::new(config.join("ping.json")));
            tauri::async_runtime::spawn(ping::run(app.handle().clone()));
            app.manage(wifi::WifiState::new(config.join("wifi.json")));
            tauri::async_runtime::spawn(wifi::run(app.handle().clone()));
            // No icon is no reason not to start: a second launch still opens the window.
            let icon = tray::build(app.handle())
                .inspect_err(|e| eprintln!("could not add the tray icon: {e}"))
                .is_ok();
            tray::set_shown(app.handle(), keep);
            let args: Vec<String> = std::env::args().collect();
            if !(icon && window::starts_hidden(&args, keep) && tray::is_there_soon()) {
                window::open_main(app.handle());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // The connection stream is for an open screen only.
            if window.label() == window::MAIN && matches!(event, WindowEvent::Destroyed) {
                window.state::<daemon::ConnectionsTask>().stop();
            }
            #[cfg(windows)]
            if window.label() == window::MAIN && matches!(event, WindowEvent::Resized(_)) {
                window::on_resized(window);
            }
            if window.label() == popup::LABEL && matches!(event, WindowEvent::Focused(false)) {
                popup::on_blur(window.app_handle());
            }
        })
        .invoke_handler(tauri::generate_handler![
            window::show_main_window,
            alerts::alerts_list,
            alerts::alert_ignore,
            alerts::alerts_clear,
            alerts::alert_mute,
            alerts::alert_unmute,
            alerts::alerts_muted,
            signature::app_signature,
            ping::ping_status,
            ping::ping_set,
            ping::ping_host,
            services::service_names,
            lists::list_fetch,
            region::home_country,
            wifi::wifi_status,
            wifi::wifi_check,
            wifi::wifi_set,
            wifi::wifi_trust,
            wifi::open_location_settings,
            prefs::prefs_set_notify,
            plan::plan_status,
            plan::prefs_set_plan,
            window::claim_open_check,
            window::open_check_done,
            window::prefs_set_keep_in_tray,
            window::open_main_window,
            tray::tray_is_there,
            popup::close_popup,
            daemon::daemon_status,
            daemon::connections_start,
            daemon::connections_stop,
            daemon::history_query,
            daemon::traffic_query,
            daemon::recent_query,
            export::save_export,
            icons::app_icon,
            icons::open_support_page,
            update::open_release_page,
            service::service_state,
            elevate::run_service_action,
            limits::limits_list,
            limits::limits_change,
            limits::lockdown_state,
            limits::own_network_set,
            autostart::autostart_state,
            autostart::autostart_set,
            prefs::prefs_get,
            prefs::prefs_set_rate_unit,
            prefs::prefs_set_tray_look,
            look::window_tint,
            look::fonts_list
        ])
        .build(tauri::generate_context!())
        .expect("error while running Sluice")
        .run(|app, event| {
            if let RunEvent::ExitRequested { code, api, .. } = event {
                let keep = app.state::<prefs::PrefsState>().get().keep_in_tray;
                // Without a tray there would be no way back to it.
                if window::keeps_running(keep, code) && tray::is_there() {
                    api.prevent_exit();
                }
            }
        });
}
