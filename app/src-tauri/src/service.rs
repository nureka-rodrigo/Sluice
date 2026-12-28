//! The Sluice service as the GUI sees it: where it is, read from the Windows
//! Service Control Manager with query rights only, or from systemd, so it needs
//! no admin.

use std::path::PathBuf;

use serde::Serialize;

/// The service's name in the Service Control Manager, or its systemd unit.
#[cfg(windows)]
const SERVICE_NAME: &str = "Sluice";
#[cfg(not(windows))]
const SERVICE_NAME: &str = "sluiced.service";

/// Where the service is, as far as the banner cares.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ServiceState {
    NotInstalled,
    Stopped,
    Starting,
    Running,
    Stopping,
    /// The state could not be read, or is not one Sluice knows.
    Unknown,
}

/// The state for a `dwCurrentState` value from the Service Control Manager.
/// A paused service is alive, so it counts as running.
#[cfg(any(windows, test))]
pub fn state_from_raw(current_state: u32) -> ServiceState {
    match current_state {
        1 => ServiceState::Stopped,
        2 | 5 => ServiceState::Starting,
        3 => ServiceState::Stopping,
        4 | 6 | 7 => ServiceState::Running,
        _ => ServiceState::Unknown,
    }
}

/// The exe in a service's command line: the quoted part, or else the text up
/// to the first space.
pub fn exe_from_command_line(cmd: &str) -> Option<PathBuf> {
    let cmd = cmd.trim();
    let path = match cmd.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?,
        None => cmd.split_whitespace().next()?,
    };
    (!path.is_empty()).then(|| PathBuf::from(path))
}

/// Where the Sluice service stands, for the banner.
#[tauri::command]
pub fn service_state() -> ServiceState {
    query_state(SERVICE_NAME)
}

/// The exe the Sluice service is registered to run, if it is installed.
pub fn registered_exe() -> Option<PathBuf> {
    registered_command_line(SERVICE_NAME).and_then(|cmd| exe_from_command_line(&cmd))
}

#[cfg(windows)]
use scm::{query_state, registered_command_line};

#[cfg(windows)]
mod scm {
    use windows_sys::Win32::System::Services::{
        CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceConfigW,
        QueryServiceStatusEx, QUERY_SERVICE_CONFIGW, SC_HANDLE, SC_MANAGER_CONNECT,
        SC_STATUS_PROCESS_INFO, SERVICE_QUERY_CONFIG, SERVICE_QUERY_STATUS, SERVICE_STATUS_PROCESS,
    };

    use super::{state_from_raw, ServiceState};

    /// `ERROR_SERVICE_DOES_NOT_EXIST`.
    const DOES_NOT_EXIST: u32 = 1060;
    /// `ERROR_INSUFFICIENT_BUFFER`.
    const INSUFFICIENT_BUFFER: u32 = 122;

    /// A Service Control Manager handle, closed when dropped.
    struct Handle(SC_HANDLE);

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: the handle came from OpenSCManagerW or OpenServiceW and
            // is closed only here.
            unsafe { CloseServiceHandle(self.0) };
        }
    }

    fn last_error() -> u32 {
        std::io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// The named service opened with `access`; `Err` carries the Win32 error.
    fn open(name: &str, access: u32) -> Result<Handle, u32> {
        // SAFETY: null machine and database names mean the local manager.
        let manager =
            unsafe { OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT) };
        if manager.is_null() {
            return Err(last_error());
        }
        let manager = Handle(manager);
        let name = wide(name);
        // SAFETY: `name` is NUL-terminated and outlives the call.
        let service = unsafe { OpenServiceW(manager.0, name.as_ptr(), access) };
        if service.is_null() {
            return Err(last_error());
        }
        Ok(Handle(service))
    }

    pub fn query_state(name: &str) -> ServiceState {
        let service = match open(name, SERVICE_QUERY_STATUS) {
            Ok(service) => service,
            Err(DOES_NOT_EXIST) => return ServiceState::NotInstalled,
            Err(_) => return ServiceState::Unknown,
        };
        // SAFETY: SERVICE_STATUS_PROCESS is plain data, all zero is valid.
        let mut status: SERVICE_STATUS_PROCESS = unsafe { std::mem::zeroed() };
        let mut needed = 0;
        // SAFETY: the buffer is `status`, and its size is passed with it.
        let ok = unsafe {
            QueryServiceStatusEx(
                service.0,
                SC_STATUS_PROCESS_INFO,
                (&raw mut status).cast(),
                size_of::<SERVICE_STATUS_PROCESS>() as u32,
                &mut needed,
            )
        };
        if ok == 0 {
            return ServiceState::Unknown;
        }
        state_from_raw(status.dwCurrentState)
    }

    /// The service's configured command line, if it is installed.
    pub fn registered_command_line(name: &str) -> Option<String> {
        let service = open(name, SERVICE_QUERY_CONFIG).ok()?;
        let mut needed = 0;
        // SAFETY: a null buffer of size 0 asks only for the size needed.
        let first = unsafe { QueryServiceConfigW(service.0, std::ptr::null_mut(), 0, &mut needed) };
        if first != 0 || last_error() != INSUFFICIENT_BUFFER {
            return None;
        }
        // u64 elements keep the buffer aligned for QUERY_SERVICE_CONFIGW.
        let mut buffer = vec![0u64; (needed as usize).div_ceil(8)];
        let config = buffer.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>();
        // SAFETY: `buffer` is at least `needed` bytes and aligned.
        let ok = unsafe { QueryServiceConfigW(service.0, config, needed, &mut needed) };
        if ok == 0 {
            return None;
        }
        // SAFETY: on success `config` is initialised and its path is a
        // NUL-terminated string inside `buffer`.
        let path = unsafe { (*config).lpBinaryPathName };
        if path.is_null() {
            return None;
        }
        let mut len = 0;
        // SAFETY: the string ends in a NUL inside the buffer.
        while unsafe { *path.add(len) } != 0 {
            len += 1;
        }
        // SAFETY: `len` code units were just read from `path`.
        Some(String::from_utf16_lossy(unsafe {
            std::slice::from_raw_parts(path, len)
        }))
    }
}

#[cfg(not(windows))]
fn query_state(name: &str) -> ServiceState {
    use std::process::{Command, Stdio};

    let shown = Command::new("systemctl")
        .args(["show", name, "--property=LoadState,ActiveState"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    match shown {
        Ok(out) if out.status.success() => {
            state_from_systemd(&String::from_utf8_lossy(&out.stdout))
        }
        _ => ServiceState::Unknown,
    }
}

/// The state in what `systemctl show` prints, one `Name=value` a line.
#[cfg(any(not(windows), test))]
fn state_from_systemd(shown: &str) -> ServiceState {
    let value = |name: &str| {
        shown
            .lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
            .unwrap_or_default()
    };
    match (value("LoadState"), value("ActiveState")) {
        ("not-found", _) => ServiceState::NotInstalled,
        (_, "active" | "reloading") => ServiceState::Running,
        (_, "activating") => ServiceState::Starting,
        (_, "deactivating") => ServiceState::Stopping,
        (_, "inactive" | "failed") => ServiceState::Stopped,
        _ => ServiceState::Unknown,
    }
}

/// The program that the package puts in place, whatever the unit was changed
/// to: it is run as root.
#[cfg(not(windows))]
fn registered_command_line(_name: &str) -> Option<String> {
    const INSTALLED: &str = "/usr/bin/sluiced";
    std::path::Path::new(INSTALLED)
        .is_file()
        .then(|| INSTALLED.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_from_raw_maps_every_scm_state() {
        let want = [
            (1, ServiceState::Stopped),
            (2, ServiceState::Starting),
            (3, ServiceState::Stopping),
            (4, ServiceState::Running),
            (5, ServiceState::Starting),
            (6, ServiceState::Running),
            (7, ServiceState::Running),
            (0, ServiceState::Unknown),
            (99, ServiceState::Unknown),
        ];
        for (raw, state) in want {
            assert_eq!(state_from_raw(raw), state, "raw {raw}");
        }
    }

    #[test]
    fn systemd_states_are_read() {
        for (load, active, state) in [
            ("loaded", "active", ServiceState::Running),
            ("loaded", "activating", ServiceState::Starting),
            ("loaded", "deactivating", ServiceState::Stopping),
            ("loaded", "inactive", ServiceState::Stopped),
            ("loaded", "failed", ServiceState::Stopped),
            ("not-found", "inactive", ServiceState::NotInstalled),
            ("loaded", "new to us", ServiceState::Unknown),
        ] {
            let shown = format!("LoadState={load}\nActiveState={active}\n");
            assert_eq!(state_from_systemd(&shown), state, "{shown}");
        }
        assert_eq!(state_from_systemd(""), ServiceState::Unknown);
    }

    #[test]
    fn exe_from_command_line_reads_a_quoted_path() {
        assert_eq!(
            exe_from_command_line(r#""C:\Program Files\Sluice\sluiced.exe" service"#),
            Some(PathBuf::from(r"C:\Program Files\Sluice\sluiced.exe"))
        );
    }

    #[test]
    fn exe_from_command_line_reads_an_unquoted_path() {
        assert_eq!(
            exe_from_command_line(r"C:\Sluice\sluiced.exe service"),
            Some(PathBuf::from(r"C:\Sluice\sluiced.exe"))
        );
        assert_eq!(
            exe_from_command_line(r"C:\Sluice\sluiced.exe"),
            Some(PathBuf::from(r"C:\Sluice\sluiced.exe"))
        );
    }

    #[test]
    fn exe_from_command_line_of_nothing_is_none() {
        assert_eq!(exe_from_command_line(""), None);
        assert_eq!(exe_from_command_line("   "), None);
        assert_eq!(exe_from_command_line(r#""" service"#), None);
    }

    #[test]
    fn state_serialises_as_a_snake_case_string() {
        assert_eq!(
            serde_json::to_string(&ServiceState::NotInstalled).unwrap(),
            r#""not_installed""#
        );
        assert_eq!(
            serde_json::to_string(&ServiceState::Starting).unwrap(),
            r#""starting""#
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_missing_service_is_not_installed() {
        let name = format!("SluiceNoSuchService-{}", std::process::id());
        assert_eq!(query_state(&name), ServiceState::NotInstalled);
    }

    /// The Event Log service exists on every Windows and runs, so this
    /// reads the real Service Control Manager without needing Sluice.
    #[cfg(windows)]
    #[test]
    fn a_real_service_reads_as_running_with_a_command_line() {
        assert_eq!(query_state("EventLog"), ServiceState::Running);
        let cmd = registered_command_line("EventLog").expect("command line");
        assert!(cmd.to_lowercase().contains("svchost"), "{cmd}");
        assert!(exe_from_command_line(&cmd).is_some());
    }
}
