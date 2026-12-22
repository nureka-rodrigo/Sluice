//! The main window: opening it, and whether closing it ends the program.
//!
//! A closed window is destroyed, web view and all. Opening it again builds a
//! new one from the window config.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::{AppHandle, Manager, WebviewWindowBuilder};

use crate::autostart::TRAY_ARG;
use crate::prefs::{Prefs, PrefsState};

/// The main window's label, as in `tauri.conf.json`.
pub const MAIN: &str = "main";

/// How long the window may stay hidden if the page never says it is ready, so a
/// broken page can never leave the app with no window at all.
const SHOW_FALLBACK: Duration = Duration::from_secs(5);

/// Whether the program stays when the last window closes. An exit code means
/// something asked to quit.
pub fn keeps_running(keep_in_tray: bool, exit_code: Option<i32>) -> bool {
    keep_in_tray && exit_code.is_none()
}

/// Whether to start with no window: at sign-in, while there is a tray icon to
/// open one from.
pub fn starts_hidden(args: &[String], keep_in_tray: bool) -> bool {
    keep_in_tray && args.iter().any(|a| a == TRAY_ARG)
}

/// Bring the main window up, building it if it was closed.
pub fn open_main(app: &AppHandle) {
    let app = app.clone();
    // Building a web view on the event thread deadlocks on Windows.
    std::thread::spawn(move || {
        if let Some(window) = app.get_webview_window(MAIN) {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
            return;
        }
        let Some(config) = app.config().app.windows.iter().find(|w| w.label == MAIN) else {
            eprintln!("no main window in the config");
            return;
        };
        // Fails when another call built it first, which is just as good.
        let built = WebviewWindowBuilder::from_config(&app, config).and_then(|b| b.build());
        if let Err(e) = built {
            eprintln!("could not open the window: {e}");
            return;
        }
        std::thread::sleep(SHOW_FALLBACK);
        if let Some(window) = app.get_webview_window(MAIN) {
            let _ = window.show();
        }
    });
}

/// Shows the window that calls it. Windows are created hidden so the user never
/// sees an empty frame, and the page calls this after its first paint.
#[tauri::command]
pub fn show_main_window(window: tauri::WebviewWindow) {
    let _ = window.show();
    let _ = window.set_focus();
}

/// [`open_main`] for the popup's button.
#[tauri::command]
pub fn open_main_window(app: AppHandle) {
    open_main(&app);
}

/// Switch staying next to the clock on or off.
#[tauri::command]
pub fn prefs_set_keep_in_tray(
    app: AppHandle,
    state: tauri::State<'_, PrefsState>,
    on: bool,
) -> Result<Prefs, String> {
    let prefs = state.update(|p| p.keep_in_tray = on)?;
    crate::tray::set_shown(&app, on);
    crate::autostart::refresh_own(on);
    Ok(prefs)
}

/// `true` the first time in this process, so a window that is opened again does
/// not check for updates again.
#[tauri::command]
pub fn claim_open_check() -> bool {
    static CLAIMED: AtomicBool = AtomicBool::new(false);
    !CLAIMED.swap(true, Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_closed_window_keeps_the_program_running() {
        assert!(keeps_running(true, None));
        assert!(!keeps_running(true, Some(0))); // Quit
        assert!(!keeps_running(false, None));
    }

    #[test]
    fn starts_hidden_only_when_asked_and_the_tray_is_on() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(starts_hidden(&args(&["app.exe", "--tray"]), true));
        assert!(!starts_hidden(&args(&["app.exe", "--tray"]), false));
        assert!(!starts_hidden(&args(&["app.exe"]), true));
    }

    #[test]
    fn the_update_check_is_claimed_once() {
        assert!(claim_open_check());
        assert!(!claim_open_check());
    }
}
