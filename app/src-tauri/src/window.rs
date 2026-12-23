//! The main window: opening it, and whether closing it ends the program.
//!
//! A closed window is destroyed, web view and all. Opening it again builds a
//! new one from the window config.

use std::sync::{Mutex, MutexGuard};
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
        // One at a time. Tauri takes note of a window only once it is built, so
        // two calls at once would build two, one of them never to be seen.
        static BUILDING: Mutex<()> = Mutex::new(());
        let building = BUILDING.lock().unwrap_or_else(|e| e.into_inner());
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
        let built = WebviewWindowBuilder::from_config(&app, config).and_then(|b| b.build());
        drop(building);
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

/// Lets the web view rest while the window is minimised. It does not notice by
/// itself, and would go on painting the river for nobody. Called whenever the
/// size of the window changes.
#[cfg(windows)]
pub fn on_resized(window: &tauri::Window) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static MINIMISED: AtomicBool = AtomicBool::new(false);

    let Ok(minimised) = window.is_minimized() else {
        return;
    };
    if MINIMISED.swap(minimised, Ordering::Relaxed) == minimised {
        return;
    }
    let Some(page) = window.app_handle().get_webview_window(MAIN) else {
        return;
    };
    let _ = page.with_webview(move |view| {
        if let Err(e) = rest(&view.controller(), minimised) {
            eprintln!("could not let the window rest: {e}");
        }
    });
}

/// Hides the page and asks for as little memory as it can do with, or brings
/// both back. The page still gets the traffic meanwhile, so nothing is missing.
#[cfg(windows)]
fn rest(
    controller: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller,
    on: bool,
) -> windows_core::Result<()> {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    };
    use windows_core::Interface;

    let level = if on {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
    } else {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
    };
    // SAFETY: plain COM calls on a live controller, made on the thread that
    // owns the web view, which is where `with_webview` runs its closure.
    unsafe {
        controller.SetIsVisible(!on)?;
        // A WebView2 that is too old for this keeps its memory, as before.
        if let Ok(view) = controller.CoreWebView2()?.cast::<ICoreWebView2_19>() {
            view.SetMemoryUsageTargetLevel(level)?;
        }
    }
    Ok(())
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

/// The check for updates made as Sluice opens: once per run, however often the
/// window is opened.
#[derive(Default)]
struct OpenCheck {
    claimed: bool,
    /// The newer version it found, until the user puts it away.
    offer: Option<String>,
}

impl OpenCheck {
    fn claim(&mut self) -> Claim {
        let first = !self.claimed;
        self.claimed = true;
        Claim {
            first,
            offer: self.offer.clone(),
        }
    }

    /// What the check came to. One that failed may be made again.
    fn done(&mut self, offer: Option<String>, failed: bool) {
        self.claimed = !failed;
        self.offer = offer;
    }
}

/// What a new window is to do about the check.
#[derive(serde::Serialize, Debug, PartialEq)]
pub struct Claim {
    /// It is this window's to make.
    first: bool,
    offer: Option<String>,
}

fn open_check() -> MutexGuard<'static, OpenCheck> {
    static CHECK: Mutex<OpenCheck> = Mutex::new(OpenCheck {
        claimed: false,
        offer: None,
    });
    CHECK.lock().unwrap_or_else(|e| e.into_inner())
}

#[tauri::command]
pub fn claim_open_check() -> Claim {
    open_check().claim()
}

#[tauri::command]
pub fn open_check_done(offer: Option<String>, failed: bool) {
    open_check().done(offer, failed);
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
    fn the_update_check_is_made_once_and_its_offer_is_kept() {
        let mut check = OpenCheck::default();
        assert!(check.claim().first);
        assert!(!check.claim().first);
        check.done(None, true); // it failed, so the next window tries again
        assert!(check.claim().first);
        check.done(Some("9.0.0".into()), false);
        assert_eq!(
            check.claim(),
            Claim {
                first: false,
                offer: Some("9.0.0".into())
            }
        );
        check.done(None, false); // put away
        assert_eq!(check.claim().offer, None);
    }
}
