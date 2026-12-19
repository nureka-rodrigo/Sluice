//! Running `sluiced.exe` elevated for the banner's Set up and Start buttons:
//! one UAC prompt, started by a click, never by the app on its own.

use std::path::{Path, PathBuf};

use serde::Serialize;

/// How an elevated run ended, for the webview.
#[derive(Serialize, Debug, PartialEq, Eq)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum Elevated {
    Done,
    /// The user said no at the UAC prompt. Not an error.
    Cancelled,
    /// Setup or Start ran and failed, or could not be run: the exit code, or
    /// the Win32 error.
    Failed {
        code: u32,
    },
    /// `sluiced.exe` is not where it should be, so nothing was run.
    NoDaemonExe,
}

/// `ERROR_CANCELLED`: what the shell reports when UAC is declined.
const CANCELLED: u32 = 1223;
/// `WAIT_TIMEOUT`, reported as the error when the run takes too long.
const TIMED_OUT: u32 = 258;
/// How long Set up may take: stopping, copying, installing and starting,
/// with room to spare.
const RUN_LIMIT_MS: u32 = 120_000;

/// The result of a launch: `Ok` with the process's exit code, or `Err` with
/// the shell's error code.
pub fn classify(launch: Result<u32, u32>) -> Elevated {
    match launch {
        Ok(0) => Elevated::Done,
        Ok(code) => Elevated::Failed { code },
        Err(CANCELLED) => Elevated::Cancelled,
        Err(code) => Elevated::Failed { code },
    }
}

/// `sluiced.exe` in the folder of the app's own exe.
pub fn daemon_next_to(app_exe: &Path) -> PathBuf {
    app_exe.with_file_name("sluiced.exe")
}

/// Run `exe` with `args` through `launch`, unless the file is not there.
fn run(exe: &Path, args: &str, launch: impl FnOnce(&Path, &str) -> Result<u32, u32>) -> Elevated {
    if !exe.is_file() {
        return Elevated::NoDaemonExe;
    }
    classify(launch(exe, args))
}

/// Install the service from the exe next to the app, copying it to Program
/// Files first if it is not already somewhere safe. One UAC prompt.
#[tauri::command]
pub async fn setup_service() -> Elevated {
    tauri::async_runtime::spawn_blocking(|| match std::env::current_exe() {
        Ok(app) => run(&daemon_next_to(&app), "setup", launch_elevated),
        Err(_) => Elevated::NoDaemonExe,
    })
    .await
    .unwrap_or(Elevated::Failed { code: 0 })
}

/// Start the installed service. One UAC prompt.
#[tauri::command]
pub async fn start_service() -> Elevated {
    tauri::async_runtime::spawn_blocking(|| match crate::service::registered_exe() {
        Some(exe) => run(&exe, "start", launch_elevated),
        None => Elevated::NoDaemonExe,
    })
    .await
    .unwrap_or(Elevated::Failed { code: 0 })
}

/// Run `exe` with `args` under the `runas` verb, hidden, and wait for it.
#[cfg(windows)]
fn launch_elevated(exe: &Path, args: &str) -> Result<u32, u32> {
    use std::os::windows::ffi::OsStrExt;

    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
    use windows_sys::Win32::UI::Shell::{
        ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

    let wide = |s: &std::ffi::OsStr| -> Vec<u16> { s.encode_wide().chain(Some(0)).collect() };
    let verb = wide("runas".as_ref());
    let file = wide(exe.as_os_str());
    let parameters = wide(args.as_ref());

    // SAFETY: all-zero is a valid SHELLEXECUTEINFOW (null pointers, zero flags).
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.lpParameters = parameters.as_ptr();
    info.nShow = SW_HIDE;
    // SAFETY: `info` is filled in as documented and the three strings are
    // NUL-terminated and outlive the call.
    if unsafe { ShellExecuteExW(&mut info) } == 0 {
        return Err(std::io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32);
    }
    let process = info.hProcess;
    if process.is_null() {
        return Err(0);
    }
    // SAFETY: `process` is the handle the shell returned for us to close.
    let waited = unsafe { WaitForSingleObject(process, RUN_LIMIT_MS) };
    let result = if waited == 0 {
        let mut code = 0;
        // SAFETY: `process` is a live process handle.
        if unsafe { GetExitCodeProcess(process, &mut code) } == 0 {
            Err(std::io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32)
        } else {
            Ok(code)
        }
    } else {
        Err(TIMED_OUT)
    };
    // SAFETY: closed once, here.
    unsafe { CloseHandle(process) };
    result
}

#[cfg(not(windows))]
fn launch_elevated(_exe: &Path, _args: &str) -> Result<u32, u32> {
    Err(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_zero_is_done() {
        assert_eq!(classify(Ok(0)), Elevated::Done);
    }

    #[test]
    fn classify_cancelled_is_not_a_failure() {
        assert_eq!(classify(Err(1223)), Elevated::Cancelled);
    }

    #[test]
    fn classify_other_codes_fail_with_the_code() {
        assert_eq!(classify(Ok(1)), Elevated::Failed { code: 1 });
        assert_eq!(classify(Err(5)), Elevated::Failed { code: 5 });
    }

    #[test]
    fn daemon_is_found_next_to_the_app() {
        assert_eq!(
            daemon_next_to(Path::new(r"C:\Apps\Sluice\sluice-app.exe")),
            Path::new(r"C:\Apps\Sluice").join("sluiced.exe")
        );
    }

    #[test]
    fn a_missing_daemon_is_reported_without_prompting() {
        let missing = Path::new(r"C:\no\such\folder\sluiced.exe");
        let result = run(missing, "setup", |_, _| {
            panic!("the shell must not be asked to run a file that is not there")
        });
        assert_eq!(result, Elevated::NoDaemonExe);
    }

    #[test]
    fn a_present_daemon_is_launched_with_the_fixed_argument() {
        let here = std::env::current_exe().unwrap();
        let seen = std::cell::RefCell::new(None);
        let result = run(&here, "start", |exe, args| {
            *seen.borrow_mut() = Some((exe.to_path_buf(), args.to_string()));
            Ok(0)
        });
        assert_eq!(result, Elevated::Done);
        assert_eq!(seen.into_inner(), Some((here, "start".to_string())));
    }

    #[test]
    fn results_serialise_with_a_result_tag() {
        let json = |e: Elevated| serde_json::to_string(&e).unwrap();
        assert_eq!(json(Elevated::Done), r#"{"result":"done"}"#);
        assert_eq!(json(Elevated::Cancelled), r#"{"result":"cancelled"}"#);
        assert_eq!(
            json(Elevated::Failed { code: 5 }),
            r#"{"result":"failed","code":5}"#
        );
        assert_eq!(json(Elevated::NoDaemonExe), r#"{"result":"no_daemon_exe"}"#);
    }
}
