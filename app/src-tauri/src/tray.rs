//! The icon next to the clock: live rates as its tooltip and the last minute
//! as its picture.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard};

use sluice_ipc::Snapshot;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

use crate::daemon::DaemonStatus;
use crate::look::{light_taskbar, Flow};
use crate::prefs::{PrefsState, RateUnit};
use crate::tray_icon::{render, SAMPLES, SIZE};
use crate::window::open_main;

const ID: &str = "sluice";
const OPEN: &str = "open";
const QUICK_LOOK: &str = "quick-look";
const QUIT: &str = "quit";

/// What the icon is showing. Managed state: register `TrayState::default()`.
#[derive(Default)]
pub struct TrayState(Mutex<Shown>);

#[derive(Default)]
struct Shown {
    /// `(down, up)` bytes per second, oldest first.
    samples: VecDeque<(u64, u64)>,
    /// The graph on the icon, `None` for the app's own icon.
    graph: Option<Vec<u8>>,
}

impl Shown {
    /// Add a second and say what the icon should be now, `None` when it
    /// already is.
    fn push(&mut self, sample: (u64, u64), wears: Flow) -> Option<Option<Vec<u8>>> {
        if self.samples.len() == SAMPLES {
            self.samples.pop_front();
        }
        self.samples.push_back(sample);
        let graph = render(self.samples.make_contiguous(), wears);
        self.draw(graph)
    }

    /// Forget the last minute: it is not news any more.
    fn clear(&mut self) -> Option<Option<Vec<u8>>> {
        self.samples.clear();
        self.draw(None)
    }

    fn draw(&mut self, graph: Option<Vec<u8>>) -> Option<Option<Vec<u8>>> {
        (graph != self.graph).then(|| {
            self.graph.clone_from(&graph);
            graph
        })
    }
}

fn lock(state: &TrayState) -> MutexGuard<'_, Shown> {
    state.0.lock().unwrap_or_else(|e| e.into_inner())
}

/// A speed as the window writes it: `formatRate` in `app/src/format.ts`.
pub fn format_rate(bytes_per_sec: u64, unit: RateUnit) -> String {
    let (mut value, units) = match unit {
        RateUnit::Bits => (
            bytes_per_sec as f64 * 8.0,
            ["bps", "Kbps", "Mbps", "Gbps", "Tbps"],
        ),
        RateUnit::Bytes => (
            bytes_per_sec as f64,
            ["B/s", "KB/s", "MB/s", "GB/s", "TB/s"],
        ),
    };
    let mut step = 0;
    while value >= 1000.0 && step < units.len() - 1 {
        value /= 1000.0;
        step += 1;
    }
    let digits = usize::from(step > 0 && value < 100.0);
    format!("{value:.digits$} {}", units[step])
}

/// The text on hover. Rates only while the service is there to give them.
pub fn tooltip(status: &DaemonStatus, down: u64, up: u64, unit: RateUnit) -> String {
    match status {
        DaemonStatus::Connected => format!(
            "Sluice\nDownload {}\nUpload {}",
            format_rate(down, unit),
            format_rate(up, unit)
        ),
        DaemonStatus::NotRunning => "Sluice\nService not running".to_owned(),
        DaemonStatus::VersionMismatch { .. } => "Sluice\nService needs an update".to_owned(),
    }
}

/// The total rate of every app, as `(down, up)`.
fn totals(snapshot: &Snapshot) -> (u64, u64) {
    snapshot.apps.iter().fold((0, 0), |(down, up), a| {
        (
            u64::saturating_add(down, a.rate.down_bps),
            u64::saturating_add(up, a.rate.up_bps),
        )
    })
}

/// Show a second of traffic.
pub fn on_snapshot(app: &AppHandle, snapshot: &Snapshot) {
    let prefs = app.state::<PrefsState>().get();
    if !prefs.keep_in_tray {
        return;
    }
    let (down, up) = totals(snapshot);
    let wears = prefs.tray_look.on(light_taskbar());
    let graph = lock(&app.state::<TrayState>()).push((down, up), wears);
    let text = tooltip(&DaemonStatus::Connected, down, up, prefs.rate_unit);
    show(app, &text, graph);
}

/// Say that the service went away, or that it is back and about to report.
pub fn on_status(app: &AppHandle, status: &DaemonStatus) {
    if *status == DaemonStatus::Connected {
        return;
    }
    let graph = lock(&app.state::<TrayState>()).clear();
    show(app, &tooltip(status, 0, 0, RateUnit::default()), graph);
}

fn show(app: &AppHandle, text: &str, graph: Option<Option<Vec<u8>>>) {
    let Some(tray) = app.tray_by_id(ID) else {
        return;
    };
    let mut result = tray.set_tooltip(Some(text));
    if let Some(graph) = graph {
        let icon = match graph {
            Some(rgba) => Some(Image::new_owned(rgba, SIZE as u32, SIZE as u32)),
            None => app.default_window_icon().cloned(),
        };
        result = result.and(tray.set_icon(icon));
    }
    if let Err(e) = result {
        eprintln!("could not update the tray icon: {e}");
    }
}

/// Add the icon. It is shown or hidden with [`set_shown`].
pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, OPEN, "Open Sluice", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, QUIT, "Quit", true, None::<&str>)?;
    // Many Linux desktops open the menu on every click, so the popup is in it.
    let menu = if cfg!(windows) {
        Menu::with_items(app, &[&open, &quit])?
    } else {
        let look = MenuItem::with_id(app, QUICK_LOOK, "Quick look", true, None::<&str>)?;
        Menu::with_items(app, &[&open, &look, &quit])?
    };
    let mut tray = TrayIconBuilder::with_id(ID)
        .tooltip("Sluice")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            OPEN => open_main(app),
            QUICK_LOOK => crate::popup::on_quick_look(app),
            QUIT => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| match event {
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Down,
                ..
            } => crate::popup::on_tray_press(tray.app_handle()),
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                position,
                ..
            } => crate::popup::on_tray_click(tray.app_handle(), position),
            TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } => crate::popup::on_tray_double_click(tray.app_handle()),
            _ => {}
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    on_status(app, &DaemonStatus::NotRunning);
    Ok(())
}

pub fn set_shown(app: &AppHandle, shown: bool) {
    if let Some(tray) = app.tray_by_id(ID) {
        if let Err(e) = tray.set_visible(shown) {
            eprintln!("could not show or hide the tray icon: {e}");
        }
    }
}

/// Whether the desktop has a place for the icon. Windows always does, and GNOME
/// only with an extension, which Ubuntu brings along.
#[cfg(windows)]
pub fn is_there() -> bool {
    true
}

#[cfg(not(windows))]
pub fn is_there() -> bool {
    let ask = || -> zbus::Result<bool> {
        let bus = zbus::blocking::Connection::session()?;
        let name = "org.kde.StatusNotifierWatcher".try_into()?;
        Ok(zbus::blocking::fdo::DBusProxy::new(&bus)?.name_has_owner(name)?)
    };
    ask().unwrap_or(false)
}

/// [`is_there`], with a little time for a desktop that is still starting.
pub fn is_there_soon() -> bool {
    use std::time::Duration;
    (0..10).any(|_| {
        is_there() || {
            std::thread::sleep(Duration::from_millis(500));
            false
        }
    })
}

/// [`is_there`], for the note in Settings.
#[tauri::command(async)]
pub fn tray_is_there() -> bool {
    is_there()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::TrayLook;

    #[test]
    fn rates_read_like_the_window() {
        use RateUnit::{Bits, Bytes};
        assert_eq!(format_rate(0, Bits), "0 bps");
        assert_eq!(format_rate(1_537_500, Bits), "12.3 Mbps");
        assert_eq!(format_rate(15_000_000, Bits), "120 Mbps");
        assert_eq!(format_rate(999, Bytes), "999 B/s");
        assert_eq!(format_rate(150_000, Bytes), "150 KB/s");
    }

    #[test]
    fn the_tooltip_never_shows_rates_without_a_service() {
        let on = tooltip(&DaemonStatus::Connected, 1_537_500, 150_000, RateUnit::Bits);
        assert_eq!(on, "Sluice\nDownload 12.3 Mbps\nUpload 1.2 Mbps");
        let off = tooltip(
            &DaemonStatus::NotRunning,
            1_537_500,
            150_000,
            RateUnit::Bits,
        );
        assert_eq!(off, "Sluice\nService not running");
        let old = DaemonStatus::VersionMismatch {
            daemon_version: "0.1.0".into(),
            daemon_protocol: 1,
            client_version: "0.2.0".into(),
            client_protocol: 2,
        };
        assert_eq!(
            tooltip(&old, 1, 1, RateUnit::Bits),
            "Sluice\nService needs an update"
        );
    }

    #[test]
    fn the_icon_changes_only_when_the_graph_does() {
        let mut shown = Shown::default();
        let look = TrayLook::default();
        assert_eq!(shown.push((0, 0), look.dark), None); // the app's icon already
        let graph = shown.push((1_000_000, 0), look.dark).expect("a graph now");
        assert!(graph.is_some());
        // The taskbar turned light, or the theme changed: the same traffic in other colours.
        let light = shown.push((0, 0), look.light).expect("another graph");
        assert_ne!(light, graph);
        assert_eq!(shown.clear(), Some(None)); // back to the app's icon
        assert_eq!(shown.clear(), None);
        for _ in 0..200 {
            shown.push((1, 1), look.dark);
        }
        assert_eq!(shown.samples.len(), SAMPLES);
    }
}
