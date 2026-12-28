//! Notifications of the desktop. A click on one opens the window.

use tauri::AppHandle;

/// Show a notification. Windows shows it only for an installed copy, which has
/// a Start menu entry under this app's identifier.
#[cfg(windows)]
pub fn show(app: &AppHandle, title: &str, body: &str) -> Result<(), String> {
    use tauri_winrt_notification::Toast;

    let handle = app.clone();
    Toast::new(&app.config().identifier)
        .title(title)
        .text1(body)
        .on_activated(move |_| {
            crate::window::open_main(&handle);
            Ok(())
        })
        .show()
        .map_err(|e| format!("could not show a notification: {e}"))
}

#[cfg(not(windows))]
pub fn show(app: &AppHandle, title: &str, body: &str) -> Result<(), String> {
    desktop::show(app, title, body).map_err(|e| format!("could not show a notification: {e}"))
}

/// Text for a desktop that reads it as markup.
#[cfg(any(not(windows), test))]
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(not(windows))]
mod desktop {
    use std::collections::{HashMap, HashSet};
    use std::sync::{Arc, Mutex};

    use tauri::AppHandle;
    use zbus::blocking::Connection;
    use zbus::zvariant::Value;

    #[zbus::proxy(
        default_service = "org.freedesktop.Notifications",
        interface = "org.freedesktop.Notifications",
        default_path = "/org/freedesktop/Notifications"
    )]
    trait Notifications {
        #[allow(clippy::too_many_arguments)]
        fn notify(
            &self,
            app_name: &str,
            replaces_id: u32,
            app_icon: &str,
            summary: &str,
            body: &str,
            actions: &[&str],
            hints: HashMap<&str, Value<'_>>,
            expire_timeout: i32,
        ) -> zbus::Result<u32>;

        fn get_capabilities(&self) -> zbus::Result<Vec<String>>;

        #[zbus(signal)]
        fn action_invoked(&self, id: u32, action: &str) -> zbus::Result<()>;
    }

    /// The connection to the desktop, and the notifications that are ours: it
    /// tells everybody about every click.
    struct Desktop {
        proxy: NotificationsProxyBlocking<'static>,
        markup: bool,
        ours: Arc<Mutex<HashSet<u32>>>,
    }

    /// Made for the first notification, and once more after a failure.
    static DESKTOP: Mutex<Option<Desktop>> = Mutex::new(None);

    fn connect(app: &AppHandle) -> zbus::Result<Desktop> {
        let proxy = NotificationsProxyBlocking::new(&Connection::session()?)?;
        let markup = proxy.get_capabilities()?.iter().any(|c| c == "body-markup");
        let ours = Arc::new(Mutex::new(HashSet::new()));
        let clicks = proxy.receive_action_invoked()?;
        let (app, known) = (app.clone(), Arc::clone(&ours));
        std::thread::spawn(move || {
            // Ends with the connection.
            for click in clicks {
                let Ok(click) = click.args() else { continue };
                let mut known = known.lock().unwrap_or_else(|e| e.into_inner());
                if known.remove(&click.id) {
                    crate::window::open_main(&app);
                }
            }
        });
        Ok(Desktop {
            proxy,
            markup,
            ours,
        })
    }

    pub fn show(app: &AppHandle, title: &str, body: &str) -> zbus::Result<()> {
        let mut desktop = DESKTOP.lock().unwrap_or_else(|e| e.into_inner());
        let to = match &mut *desktop {
            Some(there) => there,
            none => none.insert(connect(app)?),
        };
        let text = if to.markup {
            super::escaped(body)
        } else {
            body.to_owned()
        };
        let entry = HashMap::from([("desktop-entry", Value::from("Sluice"))]);
        // Held while it is sent, so that a quick click finds it.
        let mut ours = to.ours.lock().unwrap_or_else(|e| e.into_inner());
        let sent = to.proxy.notify(
            "Sluice",
            0,
            "sluice-app",
            title,
            &text,
            // What a click on the notification itself is called.
            &["default", "Open Sluice"],
            entry,
            -1,
        );
        match sent {
            Ok(id) => {
                ours.insert(id);
                Ok(())
            }
            Err(e) => {
                drop(ours);
                *desktop = None;
                Err(e)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_not_read_as_markup() {
        assert_eq!(escaped("<b>A & B</b>"), "&lt;b&gt;A &amp; B&lt;/b&gt;");
    }
}
