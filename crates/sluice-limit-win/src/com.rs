//! COM, set up inside each call so a limiter can move between threads.

use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

/// COM, for as long as this lives. Declare it before any COM pointer, so the
/// pointers are released first.
pub(crate) struct Com {
    uninitialize: bool,
}

impl Com {
    pub fn new() -> Self {
        // SAFETY: no reserved pointer; balanced by `drop` when it succeeds. A
        // thread already set up another way is used as it is.
        let result = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self {
            uninitialize: result.is_ok(),
        }
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.uninitialize {
            // SAFETY: pairs with the successful CoInitializeEx in `new`.
            unsafe { CoUninitialize() }
        }
    }
}
