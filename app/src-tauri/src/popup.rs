//! The small window a left click on the tray icon opens. It closes, web view
//! and all, when it loses focus to anything but a prompt that it asked for. A
//! double click opens the main window instead.

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use tauri::{
    AppHandle, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};

use crate::elevate::PROMPTS;
use crate::prefs::PrefsState;

pub const LABEL: &str = "popup";
/// Logical pixels, at the normal text size.
const SIZE: (f64, f64) = (440.0, 500.0);
/// A click on the icon takes the focus from the popup first, which closes it.
/// The click that follows must not open it again.
const JUST_CLOSED: Duration = Duration::from_millis(300);
/// A click this soon after the one that opened the popup does not close it: two
/// quick clicks that Windows does not count as a double click.
const JUST_OPENED: Duration = Duration::from_millis(500);

/// When the popup was last opened and closed. Managed state: register
/// `PopupState::default()`.
#[derive(Default)]
pub struct PopupState(Mutex<Times>);

#[derive(Default)]
struct Times {
    opened: Option<Instant>,
    closed: Option<Instant>,
    /// A double click is under way, and its last release is still to come.
    doubled: bool,
}

fn lock(state: &PopupState) -> MutexGuard<'_, Times> {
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

/// How large the popup is for a text size in percent, and no larger than the
/// work area. Logical pixels.
pub fn size(percent: u16, area: (f64, f64)) -> (f64, f64) {
    let scale = f64::from(percent) / 100.0;
    ((SIZE.0 * scale).min(area.0), (SIZE.1 * scale).min(area.1))
}

/// What a click on the icon does.
#[derive(Debug, PartialEq)]
pub enum Click {
    Open,
    Close,
    Nothing,
}

/// What a click does, given whether it ends a double click, whether the popup is
/// there and how long ago it was opened and closed.
pub fn on_click(
    doubled: bool,
    open: bool,
    since_opened: Option<Duration>,
    since_closed: Option<Duration>,
) -> Click {
    let within = |since: Option<Duration>, limit| since.is_some_and(|since| since < limit);
    if doubled || within(since_opened, JUST_OPENED) {
        Click::Nothing
    } else if open {
        Click::Close
    } else if within(since_closed, JUST_CLOSED) {
        Click::Nothing
    } else {
        Click::Open
    }
}

/// The left button went down on the tray icon. Every new click starts here, but
/// the second of a double click does not.
pub fn on_tray_press(app: &AppHandle) {
    lock(&app.state::<PopupState>()).doubled = false;
}

/// A double click on the tray icon: the main window, and not the popup that its
/// first click asked for.
pub fn on_tray_double_click(app: &AppHandle) {
    {
        let state = app.state::<PopupState>();
        let mut times = lock(&state);
        times.doubled = true;
        // Tells a popup that is still being built that it is not wanted.
        times.opened = None;
    }
    close_popup(app.clone());
    crate::window::open_main(app);
}

/// "Quick look" in the menu of the icon. The popup opens where the pointer is,
/// or where the desktop puts it if that does not say.
pub fn on_quick_look(app: &AppHandle) {
    let at = app.cursor_position().unwrap_or_default();
    on_tray_press(app);
    on_tray_click(app, at);
}

/// A left click on the tray icon at `click`.
pub fn on_tray_click(app: &AppHandle, click: PhysicalPosition<f64>) {
    let open = app.get_webview_window(LABEL);
    let state = app.state::<PopupState>();
    let now = Instant::now();
    let action = {
        let mut times = lock(&state);
        let action = on_click(
            times.doubled,
            open.is_some(),
            times.opened.map(|at| at.elapsed()),
            times.closed.map(|at| at.elapsed()),
        );
        // Noted here, before the window is there to be seen.
        if action == Click::Open {
            times.opened = Some(now);
        }
        action
    };
    match action {
        Click::Nothing => {}
        Click::Close => {
            if let Some(window) = open {
                close(&window);
            }
        }
        Click::Open => {
            let app = app.clone();
            // Building a web view on the event thread deadlocks on Windows.
            std::thread::spawn(move || {
                if let Err(e) = build(&app, click) {
                    eprintln!("could not open the popup: {e}");
                    lock(&app.state::<PopupState>()).opened = None;
                    return;
                }
                // A double click came while it was being built.
                let wanted = lock(&app.state::<PopupState>()).opened == Some(now);
                if !wanted {
                    close_popup(app);
                }
            });
        }
    }
}

fn build(app: &AppHandle, click: PhysicalPosition<f64>) -> tauri::Result<()> {
    let monitor = match app.monitor_from_point(click.x, click.y)? {
        Some(monitor) => Some(monitor),
        None => app.primary_monitor()?,
    };
    let text = app.state::<PrefsState>().get().tray_look.size;
    let room = monitor.as_ref().map_or((f64::MAX, f64::MAX), |m| {
        let area = m.work_area().size.to_logical(m.scale_factor());
        (area.width, area.height)
    });
    let size = size(text, room);
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html".into()))
        .title("Sluice")
        .inner_size(size.0, size.1)
        .decorations(false)
        .resizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        // Shown by the page after its first paint, like the main window.
        .visible(false)
        .build()?;
    if let Some(monitor) = monitor {
        let area = monitor.work_area();
        let scale = monitor.scale_factor();
        let (x, y) = place(
            (click.x, click.y),
            (size.0 * scale, size.1 * scale),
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
    lock(&window.state::<PopupState>()).closed = Some(Instant::now());
    if let Err(e) = window.close() {
        eprintln!("could not close the popup: {e}");
    }
}

/// It lost the focus. A prompt for the password or for approval takes it too, and what was asked for
/// there has yet to be told.
pub fn on_blur(app: &AppHandle) {
    if !PROMPTS.up() {
        close_popup(app.clone());
    }
}

/// Back to the popup after a prompt, if it is still there. Without the focus
/// it could not lose it, and would stay on top of everything.
pub fn take_focus(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.set_focus();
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
    fn a_click_opens_or_closes_the_popup_once() {
        let ms = |n| Some(Duration::from_millis(n));
        assert_eq!(on_click(false, false, None, None), Click::Open);
        assert_eq!(on_click(false, true, ms(2000), None), Click::Close);
        // The click that took the popup's focus, and so closed it.
        assert_eq!(on_click(false, false, ms(2000), ms(80)), Click::Nothing);
        assert_eq!(on_click(false, false, ms(2000), ms(400)), Click::Open);
        // The second click of a double click, built or not.
        assert_eq!(on_click(false, false, ms(90), None), Click::Nothing);
        assert_eq!(on_click(false, true, ms(90), None), Click::Nothing);
        // The last release of a double click that opened the window, however late.
        assert_eq!(on_click(true, false, None, ms(400)), Click::Nothing);
        assert_eq!(on_click(true, true, ms(2000), None), Click::Nothing);
    }

    #[test]
    fn the_popup_grows_with_the_text_as_far_as_the_screen_goes() {
        assert_eq!(size(100, (1920.0, 1040.0)), SIZE);
        assert_eq!(size(150, (1920.0, 1040.0)), (SIZE.0 * 1.5, SIZE.1 * 1.5));
        assert_eq!(size(150, (1093.0, 560.0)), (SIZE.0 * 1.5, 560.0));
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
