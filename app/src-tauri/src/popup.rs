//! The small window a left click on the tray icon opens. It closes, web view
//! and all, when it loses focus.

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use tauri::{
    AppHandle, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};

pub const LABEL: &str = "popup";
/// Logical pixels.
const SIZE: (f64, f64) = (320.0, 380.0);
/// A click on the icon takes the focus from the popup first, which closes it.
/// The click that follows must not open it again.
const JUST_CLOSED: Duration = Duration::from_millis(300);

/// When the popup last closed. Managed state: register `PopupState::default()`.
#[derive(Default)]
pub struct PopupState(Mutex<Option<Instant>>);

fn lock(state: &PopupState) -> MutexGuard<'_, Option<Instant>> {
    state.0.lock().unwrap_or_else(|e| e.into_inner())
}

/// Where the popup goes: centred on the click, above it when it fits there,
/// else below, and inside the work area `(x, y, width, height)` either way.
/// Physical pixels.
pub fn place(click: (f64, f64), size: (f64, f64), area: (f64, f64, f64, f64)) -> (f64, f64) {
    let (x, y) = click;
    let (width, height) = size;
    let (left, top, area_width, area_height) = area;
    let above = y - height;
    let wanted = (x - width / 2.0, if above >= top { above } else { y });
    // `max` last: a popup bigger than the area starts at its top left.
    (
        wanted.0.min(left + area_width - width).max(left),
        wanted.1.min(top + area_height - height).max(top),
    )
}

/// Whether a click on the icon opens the popup.
pub fn click_opens(open: bool, since_closed: Option<Duration>) -> bool {
    !open && since_closed.is_none_or(|since| since >= JUST_CLOSED)
}

/// A left click on the tray icon at `click`.
pub fn on_tray_click(app: &AppHandle, click: PhysicalPosition<f64>) {
    let open = app.get_webview_window(LABEL);
    let since = lock(&app.state::<PopupState>()).map(|at| at.elapsed());
    if !click_opens(open.is_some(), since) {
        if let Some(window) = open {
            close(&window);
        }
        return;
    }
    let app = app.clone();
    // Building a web view on the event thread deadlocks on Windows.
    std::thread::spawn(move || {
        if let Err(e) = build(&app, click) {
            eprintln!("could not open the popup: {e}");
        }
    });
}

fn build(app: &AppHandle, click: PhysicalPosition<f64>) -> tauri::Result<()> {
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html".into()))
        .title("Sluice")
        .inner_size(SIZE.0, SIZE.1)
        .decorations(false)
        .resizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        // Shown by the page after its first paint, like the main window.
        .visible(false)
        .build()?;
    let monitor = match app.monitor_from_point(click.x, click.y)? {
        Some(monitor) => Some(monitor),
        None => app.primary_monitor()?,
    };
    if let Some(monitor) = monitor {
        let area = monitor.work_area();
        let scale = monitor.scale_factor();
        let (x, y) = place(
            (click.x, click.y),
            (SIZE.0 * scale, SIZE.1 * scale),
            (
                f64::from(area.position.x),
                f64::from(area.position.y),
                f64::from(area.size.width),
                f64::from(area.size.height),
            ),
        );
        window.set_position(PhysicalPosition::new(x, y))?;
    }
    Ok(())
}

/// Close the popup and remember when.
pub fn close(window: &WebviewWindow) {
    *lock(&window.state::<PopupState>()) = Some(Instant::now());
    if let Err(e) = window.close() {
        eprintln!("could not close the popup: {e}");
    }
}

#[tauri::command]
pub fn close_popup(app: AppHandle) {
    if let Some(window) = app.get_webview_window(LABEL) {
        close(&window);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_that_just_closed_the_popup_does_not_reopen_it() {
        assert!(click_opens(false, None));
        assert!(!click_opens(true, None));
        assert!(!click_opens(false, Some(Duration::from_millis(80))));
        assert!(click_opens(false, Some(Duration::from_millis(400))));
    }

    #[test]
    fn the_popup_stays_on_screen() {
        let size = (320.0, 380.0);
        let area = (0.0, 0.0, 1920.0, 1040.0);
        assert_eq!(place((1900.0, 1060.0), size, area), (1600.0, 660.0)); // bottom right
        assert_eq!(place((960.0, 20.0), size, area), (800.0, 20.0)); // top taskbar
        assert_eq!(place((10.0, 500.0), size, area), (0.0, 120.0)); // left taskbar
        let left = (-1920.0, 0.0, 1920.0, 1040.0); // a monitor left of the first
        assert_eq!(place((-1900.0, 1060.0), size, left), (-1920.0, 660.0));
        // Smaller than the popup: its top left corner stays in sight.
        let tiny = (0.0, 0.0, 200.0, 200.0);
        assert_eq!(place((100.0, 100.0), size, tiny), (0.0, 0.0));
    }
}
