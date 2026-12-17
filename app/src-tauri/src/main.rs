// Hide the console window in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod daemon;

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            daemon::spawn(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![daemon::daemon_status])
        .run(tauri::generate_context!())
        .expect("error while running Sluice");
}
