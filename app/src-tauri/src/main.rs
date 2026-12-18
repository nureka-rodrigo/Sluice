// Hide the console window in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod daemon;
mod icons;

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
            icons::app_icon,
            icons::open_support_page
        ])
        .run(tauri::generate_context!())
        .expect("error while running Sluice");
}
