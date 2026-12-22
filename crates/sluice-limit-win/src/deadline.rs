//! A limit on how long a call may take. WMI, when it is broken, has calls that
//! do not return and cannot be cancelled.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

#[derive(Debug, Default)]
pub(crate) struct Deadline {
    /// Set while a call that ran out of time is still running.
    busy: Arc<AtomicBool>,
}

/// Clears the mark when the call ends, a panic included.
struct Free(Arc<AtomicBool>);

impl Drop for Free {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl Deadline {
    /// Run `work` on a thread of its own, and give up on it after `wait`.
    /// Until a call given up on returns, no other starts, so at most one
    /// thread is ever left behind.
    pub fn run<T: Send + 'static>(
        &self,
        wait: Duration,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Option<T> {
        if self.busy.swap(true, Ordering::SeqCst) {
            return None;
        }
        let free = Free(Arc::clone(&self.busy));
        let (done, result) = mpsc::sync_channel(1);
        // A thread that cannot start drops `free` with the closure.
        std::thread::Builder::new()
            .name("wmi".into())
            .spawn(move || {
                let value = work();
                drop(free);
                let _ = done.send(value);
            })
            .ok()?;
        result.recv_timeout(wait).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn a_call_that_hangs_is_given_up_on_and_holds_back_the_next() {
        let deadline = Deadline::default();
        let (release, held) = mpsc::channel::<()>();
        let hung = deadline.run(Duration::from_millis(50), move || {
            let _ = held.recv_timeout(Duration::from_secs(5));
            1
        });
        assert_eq!(hung, None);
        // While it is still out nothing else starts, and the answer comes at once.
        assert_eq!(deadline.run(Duration::from_secs(5), || 2), None);
        release.send(()).unwrap();
        // Once it returns, calls run again.
        let back = (0..100).find_map(|_| {
            std::thread::sleep(Duration::from_millis(10));
            deadline.run(Duration::from_secs(1), || 3)
        });
        assert_eq!(back, Some(3));
    }
}
