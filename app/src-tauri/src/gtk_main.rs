//! GTK only works on the main thread. This asks it for something from another.

use std::sync::mpsc;
use std::time::Duration;

/// What `ask` answers on the main thread, or `None` if that does not come to
/// it. Never call it on the main thread itself, which would wait for itself.
pub fn on_main<T: Send + 'static>(ask: impl FnOnce() -> Option<T> + Send + 'static) -> Option<T> {
    let (tx, rx) = mpsc::channel();
    gtk::glib::idle_add_once(move || {
        // Whoever asked may have given up.
        let _ = tx.send(ask());
    });
    rx.recv_timeout(Duration::from_secs(10)).ok().flatten()
}
