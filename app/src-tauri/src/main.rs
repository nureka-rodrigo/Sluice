// Hide the console window in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;
mod daemon;
mod elevate;
mod export;
mod icons;
mod limits;
mod prefs;
mod service;
mod update;

/// How long the window may stay hidden if the page never says it is ready, so a
/// broken page can never leave the app with no window at all.
const SHOW_FALLBACK: std::time::Duration = std::time::Duration::from_secs(5);

/// Shows the main window. The window is created hidden (and maximised) so the
/// user never sees an empty frame, and the page calls this after its first paint.
#[tauri::command]
fn show_main_window(window: tauri::WebviewWindow) {
    let _ = window.show();
}

fn main() {
    tauri::Builder::default()
        // Managed before `setup` so the state exists before any command runs.
        .manage(daemon::initial_status())
        .manage(icons::IconCache::default())
        .manage(daemon::ConnectionsTask::default())
        .setup(|app| {
            let config = tauri::Manager::path(app).app_config_dir()?;
            let prefs = prefs::PrefsState::new(config.join("prefs.json"));
            // An entry written by an earlier version gains the tray argument.
            let keep = prefs.get().keep_in_tray;
            if let Err(e) = std::env::current_exe()
                .map_err(|e| e.to_string())
                .and_then(|exe| autostart::refresh(autostart::RUN_KEY, &exe, keep))
            {
                eprintln!("could not update the sign-in entry: {e}");
            }
            tauri::Manager::manage(app, prefs);
            daemon::spawn(app.handle().clone());
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(SHOW_FALLBACK);
                if let Some(w) = tauri::Manager::get_webview_window(&handle, "main") {
                    let _ = w.show();
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            show_main_window,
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
            autostart::autostart_state,
            autostart::autostart_set,
            prefs::prefs_get,
            prefs::prefs_set_rate_unit
        ])
        .run(tauri::generate_context!())
        .expect("error while running Sluice");
}
