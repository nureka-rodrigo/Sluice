// Hide the console window in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;
mod daemon;
mod elevate;
mod export;
mod icons;
mod service;

fn main() {
    tauri::Builder::default()
        // Managed before `setup` so the state exists before any command runs.
        .manage(daemon::initial_status())
        .manage(icons::IconCache::default())
        .manage(daemon::ConnectionsTask::default())
        .setup(|app| {
            daemon::spawn(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            daemon::daemon_status,
            daemon::connections_start,
            daemon::connections_stop,
            daemon::history_query,
            daemon::traffic_query,
            daemon::recent_query,
            export::save_export,
            icons::app_icon,
            icons::open_support_page,
            service::service_state,
            elevate::run_service_action,
            autostart::autostart_state,
            autostart::autostart_set
        ])
        .run(tauri::generate_context!())
        .expect("error while running Sluice");
}
