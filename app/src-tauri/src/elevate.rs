//! Running `sluiced` elevated for the banner, the Settings screen and the
//! block switches (limits.rs): one UAC prompt, or the desktop's password
//! prompt on Linux, started by a click, never by the app on its own.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde::{Deserialize, Serialize};

/// How an elevated run ended, for the webview.
#[derive(Serialize, Debug, PartialEq, Eq)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum Elevated {
    Done,
    /// The user said no at the prompt. Not an error.
    Cancelled,
    /// Setup or Start ran and failed, or could not be run: the exit code, or
    /// the system's error.
    Failed {
        code: u32,
    },
    /// `sluiced` is not where it should be, so nothing was run.
    NoDaemonExe,
}

/// `ERROR_CANCELLED`: what the shell reports when UAC is declined.
const CANCELLED: u32 = 1223;

/// Counts the elevated runs under way. The prompt of each takes the focus from
/// whatever window asked for it.
pub struct Prompts(AtomicUsize);

/// One run, for as long as it lives.
struct Prompt<'a>(&'a Prompts);

pub static PROMPTS: Prompts = Prompts(AtomicUsize::new(0));

impl Prompts {
    pub fn up(&self) -> bool {
        self.0.load(Ordering::SeqCst) > 0
    }

    fn show(&self) -> Prompt<'_> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Prompt(self)
    }
}

impl Drop for Prompt<'_> {
    fn drop(&mut self) {
        self.0 .0.fetch_sub(1, Ordering::SeqCst);
    }
}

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

/// `sluiced` in the folder of the app's own exe.
pub fn daemon_next_to(app_exe: &Path) -> PathBuf {
    app_exe.with_file_name(format!("sluiced{}", std::env::consts::EXE_SUFFIX))
}

/// Run `exe` with `args` through `launch`, unless the file is not there.
pub(crate) fn run(
    exe: &Path,
    args: &[String],
    launch: impl FnOnce(&Path, &[String]) -> Result<u32, u32>,
) -> Elevated {
    if !exe.is_file() {
        return Elevated::NoDaemonExe;
    }
    let _prompt = PROMPTS.show();
    classify(launch(exe, args))
}

/// What a button may ask for. The webview sends one of these names and
/// nothing else: each maps to fixed arguments, so no text from the page ever
/// becomes part of a command line that runs elevated.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// Install, or repair: copy the exe into Program Files, register, start.
    Setup,
    Start,
    Stop,
    /// Remove the service and keep the history.
    Uninstall,
    /// Remove the service and delete the history.
    UninstallPurge,
}

impl Action {
    /// The arguments `sluiced` is run with.
    pub fn arguments(self) -> Vec<String> {
        let words: &[&str] = match self {
            Action::Setup => &["setup"],
            Action::Start => &["start"],
            Action::Stop => &["stop"],
            Action::Uninstall => &["uninstall"],
            Action::UninstallPurge => &["uninstall", "--purge-data"],
        };
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    /// Setup copies the exe that sits next to the app, so it runs that one.
    /// Every other action runs the exe the service is registered to.
    pub fn runs_from_app_folder(self) -> bool {
        self == Action::Setup
    }
}

/// Run a service action with one prompt. Set up and Repair install the
/// exe next to the app, copying it to Program Files first if it is not
/// already somewhere safe. The rest run the installed exe.
#[tauri::command]
pub async fn run_service_action(app: tauri::AppHandle, action: Action) -> Elevated {
    let result = tauri::async_runtime::spawn_blocking(move || {
        let exe = if action.runs_from_app_folder() {
            match std::env::current_exe() {
                Ok(app) => Some(daemon_next_to(&app)),
                Err(_) => None,
            }
        } else {
            crate::service::registered_exe()
        };
        match exe {
            Some(exe) => run(&exe, &action.arguments(), launch_elevated),
            None => Elevated::NoDaemonExe,
        }
    })
    .await
    .unwrap_or(Elevated::Failed { code: 0 });
    crate::popup::take_focus(&app);
    result
}

/// The arguments as one Windows command line. Anything but a plain word goes
/// in quotes. `None` for one that the quotes would not hold together: what is
/// run elevated is checked before it gets here, so there is no such argument.
#[cfg(any(windows, test))]
pub(crate) fn command_line(args: &[String]) -> Option<String> {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-';
    let mut line = Vec::new();
    for arg in args {
        if arg.contains('"') || arg.ends_with('\\') {
            return None;
        }
        line.push(if !arg.is_empty() && arg.chars().all(plain) {
            arg.clone()
        } else {
            format!("\"{arg}\"")
        });
    }
    Some(line.join(" "))
}

/// Run `exe` with `args` under the `runas` verb, hidden, and wait for it.
#[cfg(windows)]
pub(crate) fn launch_elevated(exe: &Path, args: &[String]) -> Result<u32, u32> {
    use std::os::windows::ffi::OsStrExt;

    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
    use windows_sys::Win32::UI::Shell::{
        ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

    /// `ERROR_INVALID_PARAMETER`.
    const BAD_ARGUMENT: u32 = 87;
    /// `WAIT_TIMEOUT`, reported as the error when the run takes too long.
    const TIMED_OUT: u32 = 258;
    /// How long Set up may take: stopping, copying, installing and starting,
    /// with room to spare.
    const RUN_LIMIT_MS: u32 = 120_000;

    let args = command_line(args).ok_or(BAD_ARGUMENT)?;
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

/// Run `exe` with `args` as root, after the desktop has asked for a password,
/// and wait for it. There is no limit on the wait: it includes the typing.
#[cfg(not(windows))]
pub(crate) fn launch_elevated(exe: &Path, args: &[String]) -> Result<u32, u32> {
    use std::process::{Command, Stdio};

    let ended = Command::new("pkexec")
        .arg(exe)
        .args(args)
        .stdin(Stdio::null())
        .status()
        .map_err(|e| e.raw_os_error().unwrap_or(0) as u32)?;
    pkexec_result(ended.code())
}

/// `pkexec` ends with the program's own code, or with 126 when the prompt was
/// dismissed. No code means that a signal ended it.
#[cfg(any(not(windows), test))]
fn pkexec_result(code: Option<i32>) -> Result<u32, u32> {
    match code {
        Some(126) => Err(CANCELLED),
        Some(code) => Ok(code as u32),
        None => Err(0),
    }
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
        let name = if cfg!(windows) {
            "sluiced.exe"
        } else {
            "sluiced"
        };
        let folder = Path::new("Apps").join("Sluice");
        assert_eq!(
            daemon_next_to(&folder.join("sluice-app")),
            folder.join(name)
        );
    }

    #[test]
    fn a_dismissed_password_prompt_is_not_a_failure() {
        assert_eq!(classify(pkexec_result(Some(126))), Elevated::Cancelled);
        assert_eq!(classify(pkexec_result(Some(0))), Elevated::Done);
        let failed = |code| Elevated::Failed { code };
        assert_eq!(classify(pkexec_result(Some(1))), failed(1));
        assert_eq!(classify(pkexec_result(Some(127))), failed(127));
        assert_eq!(classify(pkexec_result(None)), failed(0));
    }

    #[test]
    fn a_command_line_keeps_each_argument_whole() {
        let line = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
            command_line(&args)
        };
        assert_eq!(
            line(&["limit", "cap", r"c:\a b.exe", "8000"]).unwrap(),
            r#"limit cap "c:\a b.exe" 8000"#
        );
        assert_eq!(line(&["a", ""]).unwrap(), r#"a """#);
        assert_eq!(line(&["a\" b"]), None);
        assert_eq!(line(&[r"c:\dir\"]), None);
    }

    #[test]
    fn a_missing_daemon_is_reported_without_prompting() {
        let missing = Path::new(r"C:\no\such\folder\sluiced.exe");
        let result = run(missing, &Action::Setup.arguments(), |_, _| {
            panic!("the shell must not be asked to run a file that is not there")
        });
        assert_eq!(result, Elevated::NoDaemonExe);
    }

    #[test]
    fn a_present_daemon_is_launched_with_the_fixed_argument() {
        let here = std::env::current_exe().unwrap();
        let seen = std::cell::RefCell::new(None);
        let result = run(&here, &Action::Start.arguments(), |exe, args| {
            *seen.borrow_mut() = Some((exe.to_path_buf(), args.to_vec()));
            Ok(0)
        });
        assert_eq!(result, Elevated::Done);
        assert_eq!(seen.into_inner(), Some((here, vec!["start".to_owned()])));
    }

    #[test]
    fn a_prompt_counts_until_its_run_is_over() {
        let prompts = Prompts(AtomicUsize::new(0));
        assert!(!prompts.up());
        let first = prompts.show();
        let second = prompts.show();
        drop(first);
        assert!(prompts.up());
        drop(second);
        assert!(!prompts.up());
    }

    #[test]
    fn arguments_are_fixed_words() {
        let want = [
            (Action::Setup, "setup"),
            (Action::Start, "start"),
            (Action::Stop, "stop"),
            (Action::Uninstall, "uninstall"),
            (Action::UninstallPurge, "uninstall --purge-data"),
        ];
        for (action, args) in want {
            assert_eq!(action.arguments().join(" "), args);
        }
    }

    #[test]
    fn only_setup_runs_from_the_app_folder() {
        assert!(Action::Setup.runs_from_app_folder());
        for action in [
            Action::Start,
            Action::Stop,
            Action::Uninstall,
            Action::UninstallPurge,
        ] {
            assert!(!action.runs_from_app_folder(), "{action:?}");
        }
    }

    #[test]
    fn an_unknown_action_is_refused() {
        for name in [
            "format_disk",
            "Setup",
            "",
            "uninstall --purge-data",
            "setup ",
        ] {
            let json = serde_json::to_string(name).unwrap();
            assert!(serde_json::from_str::<Action>(&json).is_err(), "{name:?}");
        }
    }

    #[test]
    fn actions_parse_from_snake_case() {
        let parse = |s: &str| serde_json::from_str::<Action>(&format!("\"{s}\"")).unwrap();
        assert_eq!(parse("setup"), Action::Setup);
        assert_eq!(parse("uninstall_purge"), Action::UninstallPurge);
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
