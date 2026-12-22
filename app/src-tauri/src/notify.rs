//! Windows notifications. A click on one opens the window.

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
pub fn show(_app: &AppHandle, _title: &str, _body: &str) -> Result<(), String> {
    Ok(())
}
