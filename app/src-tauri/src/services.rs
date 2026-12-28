//! Which services each process runs, so that the many processes of one program
//! can be told apart: `svchost` on Windows, and Python and the like on Linux.
//! Asking needs no admin rights.

use std::collections::BTreeMap;

/// A per-user service carries its session's suffix, as in `Clipboard_4f2a1`.
#[cfg(any(windows, test))]
fn without_suffix(name: &str) -> &str {
    match name.rsplit_once('_') {
        Some((stem, end)) if end.len() >= 4 && end.bytes().all(|b| b.is_ascii_hexdigit()) => stem,
        _ => name,
    }
}

/// The running services, by the process that hosts them. `None` when Windows
/// would not list them all.
#[cfg(windows)]
fn running() -> Option<BTreeMap<u32, Vec<String>>> {
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_MORE_DATA};
    use windows_sys::Win32::System::Services::{
        CloseServiceHandle, EnumServicesStatusExW, OpenSCManagerW, ENUM_SERVICE_STATUS_PROCESSW,
        SC_ENUM_PROCESS_INFO, SC_MANAGER_ENUMERATE_SERVICE, SERVICE_ACTIVE, SERVICE_WIN32,
    };

    let mut found = BTreeMap::<u32, Vec<String>>::new();
    // The most one call may fill, aligned for the entries.
    let mut buffer = vec![0u64; 32 * 1024];
    let bytes = size_of_val(&buffer[..]) as u32;
    // SAFETY: the handle is closed below, the buffer is as large as stated, and
    // the call fills `count` entries whose strings point into that buffer,
    // which are copied out before it is filled again.
    unsafe {
        let manager = OpenSCManagerW(
            std::ptr::null(),
            std::ptr::null(),
            SC_MANAGER_ENUMERATE_SERVICE,
        );
        if manager.is_null() {
            return None;
        }
        let mut whole = true;
        let mut resume = 0;
        loop {
            let (mut needed, mut count) = (0, 0);
            let done = EnumServicesStatusExW(
                manager,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                SERVICE_ACTIVE,
                buffer.as_mut_ptr().cast(),
                bytes,
                &mut needed,
                &mut count,
                &mut resume,
                std::ptr::null(),
            ) != 0;
            if !done && GetLastError() != ERROR_MORE_DATA {
                whole = false;
                break;
            }
            let entries = std::slice::from_raw_parts(
                buffer.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>(),
                count as usize,
            );
            for entry in entries {
                let text = entry.lpDisplayName;
                let mut len = 0;
                while *text.add(len) != 0 {
                    len += 1;
                }
                let name = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
                found
                    .entry(entry.ServiceStatusProcess.dwProcessId)
                    .or_default()
                    .push(without_suffix(&name).to_owned());
            }
            if done || count == 0 {
                break;
            }
        }
        CloseServiceHandle(manager);
        whole.then_some(found)
    }
}

/// The systemd service in the text of `/proc/<pid>/cgroup`, without its ending.
#[cfg(any(target_os = "linux", test))]
fn service_in(cgroup: &str) -> Option<String> {
    let path = cgroup.lines().find_map(|line| line.strip_prefix("0::"))?;
    // The service itself, not one that it has below it. That of a user's
    // session is no service of its own.
    let unit = path
        .split('/')
        .rev()
        .find_map(|part| part.strip_suffix(".service"))
        .filter(|unit| !unit.starts_with("user@"))?;
    // A dash within a name is written like this.
    Some(unit.replace("\\x2d", "-"))
}

/// Every process, with the service it belongs to if there is one.
#[cfg(target_os = "linux")]
fn running() -> Option<BTreeMap<u32, Vec<String>>> {
    let service = |pid: u32| {
        let cgroup = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
        Some((pid, service_in(&cgroup).into_iter().collect()))
    };
    let all = std::fs::read_dir("/proc").ok()?;
    Some(
        all.filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
            .filter_map(service)
            .collect(),
    )
}

/// The services of each process that runs any, by name.
#[tauri::command]
pub async fn service_names() -> Result<BTreeMap<u32, Vec<String>>, String> {
    let listed = tauri::async_runtime::spawn_blocking(running)
        .await
        .map_err(|e| e.to_string())?;
    let mut listed = listed.ok_or("could not list the services")?;
    for names in listed.values_mut() {
        names.sort_unstable();
    }
    Ok(listed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_suffix_is_not_part_of_the_name() {
        assert_eq!(
            without_suffix("Clipboard User Service_4f2a1"),
            "Clipboard User Service"
        );
        assert_eq!(without_suffix("snake_case"), "snake_case");
        assert_eq!(without_suffix("DHCP Client"), "DHCP Client");
    }

    #[test]
    fn a_process_belongs_to_the_service_in_its_cgroup() {
        for (cgroup, service) in [
            ("0::/system.slice/fail2ban.service\n", Some("fail2ban")),
            (
                "1:name=systemd:/x.service\n0::/system.slice/my\\x2dtool.service/worker\n",
                Some("my-tool"),
            ),
            (
                "0::/user.slice/user-1000.slice/user@1000.service/app.slice/sync.service\n",
                Some("sync"),
            ),
            (
                "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-x-12.scope\n",
                None,
            ),
            ("0::/\n", None),
            ("", None),
        ] {
            assert_eq!(service_in(cgroup).as_deref(), service, "{cgroup}");
        }
    }

    #[test]
    fn this_pc_runs_services() {
        assert!(running().unwrap().values().any(|names| !names.is_empty()));
    }
}
