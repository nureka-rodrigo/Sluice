//! Terminal capabilities: ANSI support and width.

/// Turn on ANSI escape processing for stdout. `false` when stdout is not a
/// console (redirected) or the console cannot do it.
#[cfg(windows)]
pub fn enable_vt() -> bool {
    use windows_sys::Win32::System::Console::{
        GetConsoleMode, GetStdHandle, SetConsoleMode, ENABLE_VIRTUAL_TERMINAL_PROCESSING,
        STD_OUTPUT_HANDLE,
    };

    // SAFETY: `GetStdHandle` has no preconditions; the handle it returns is
    // only passed to console APIs, which reject an invalid one by failing.
    let handle = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
    let mut mode = 0;
    // SAFETY: `mode` is a valid out-pointer for the call's duration.
    if unsafe { GetConsoleMode(handle, &mut mode) } == 0 {
        return false;
    }
    // SAFETY: plain call with a console handle and a mode value.
    unsafe { SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING) != 0 }
}

/// Width of the console window in columns.
#[cfg(windows)]
pub fn width() -> Option<usize> {
    use windows_sys::Win32::System::Console::{
        GetConsoleScreenBufferInfo, GetStdHandle, CONSOLE_SCREEN_BUFFER_INFO, STD_OUTPUT_HANDLE,
    };

    // SAFETY: see `enable_vt`.
    let handle = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
    // SAFETY: the struct is plain integers, so all-zero is a valid value.
    let mut info: CONSOLE_SCREEN_BUFFER_INFO = unsafe { std::mem::zeroed() };
    // SAFETY: `info` is a valid out-pointer for the call's duration.
    if unsafe { GetConsoleScreenBufferInfo(handle, &mut info) } == 0 {
        return None;
    }
    let columns = i32::from(info.srWindow.Right) - i32::from(info.srWindow.Left) + 1;
    usize::try_from(columns).ok().filter(|&c| c > 0)
}

#[cfg(not(windows))]
pub fn enable_vt() -> bool {
    true
}

#[cfg(not(windows))]
pub fn width() -> Option<usize> {
    std::env::var("COLUMNS").ok()?.trim().parse().ok()
}
