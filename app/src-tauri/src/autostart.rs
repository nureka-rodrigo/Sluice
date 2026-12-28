//! "Open Sluice when I sign in": one value in the current user's Run key. It
//! needs no administrator rights and affects only this user.

use std::path::Path;

use crate::prefs::PrefsState;

/// The Run key: programs listed here start when this user signs in.
pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// The value's name.
#[cfg_attr(not(windows), allow(dead_code))]
const VALUE: &str = "Sluice";

/// The text stored for `exe`: its path in double quotes, so a path with
/// spaces is not split into a program and arguments.
fn quoted(exe: &Path) -> String {
    format!("\"{}\"", exe.display())
}

/// Starts Sluice next to the clock, with no window.
pub const TRAY_ARG: &str = "--tray";

/// The whole entry: the exe, and [`TRAY_ARG`] when it is to start hidden.
fn entry(exe: &Path, tray: bool) -> String {
    if tray {
        format!("{} {TRAY_ARG}", quoted(exe))
    } else {
        quoted(exe)
    }
}

/// Whether the entry in `key` starts exactly this exe, with or without
/// [`TRAY_ARG`]. An entry for another exe (a portable folder that moved) does
/// not count.
pub fn is_on(key: &str, exe: &Path) -> bool {
    read_value(key).is_some_and(|v| {
        [false, true]
            .iter()
            .any(|&tray| v.eq_ignore_ascii_case(&entry(exe, tray)))
    })
}

/// Add the entry for `exe`, replacing any other, or remove it. Removing an
/// entry that is not there is fine.
pub fn set(key: &str, exe: &Path, on: bool, tray: bool) -> Result<(), String> {
    if on {
        write_value(key, &entry(exe, tray))
    } else {
        remove_value(key)
    }
}

/// Bring this exe's entry in line with the tray setting. It never switches the
/// entry on, and never touches another exe's.
pub fn refresh(key: &str, exe: &Path, tray: bool) -> Result<(), String> {
    if is_on(key, exe) {
        set(key, exe, true, tray)
    } else {
        Ok(())
    }
}

/// [`refresh`] for this app's own exe. A failure is only reported: the old
/// entry still starts Sluice.
pub fn refresh_own(tray: bool) {
    if let Err(e) = std::env::current_exe()
        .map_err(|e| e.to_string())
        .and_then(|exe| refresh(RUN_KEY, &exe, tray))
    {
        eprintln!("could not update the sign-in entry: {e}");
    }
}

/// Whether Sluice opens at sign-in, for this app's own exe.
#[tauri::command]
pub fn autostart_state() -> bool {
    std::env::current_exe().is_ok_and(|exe| is_on(RUN_KEY, &exe))
}

/// Turn the entry on or off, and report what is stored afterwards.
#[tauri::command]
pub fn autostart_set(prefs: tauri::State<'_, PrefsState>, on: bool) -> Result<bool, String> {
    let exe = std::env::current_exe().map_err(|e| format!("could not find the app: {e}"))?;
    set(RUN_KEY, &exe, on, prefs.get().keep_in_tray)?;
    Ok(is_on(RUN_KEY, &exe))
}

#[cfg(windows)]
use registry::{read_value, remove_value, write_value};

#[cfg(windows)]
#[cfg(test)]
use registry::delete_key;

#[cfg(windows)]
mod registry {
    use windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegGetValueW, RegOpenKeyExW, RegSetValueExW,
        HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
        RRF_RT_REG_SZ,
    };

    use super::VALUE;

    /// An open registry key, closed when dropped.
    struct Key(HKEY);

    impl Drop for Key {
        fn drop(&mut self) {
            // SAFETY: the key came from a successful open or create and is
            // closed only here.
            unsafe { RegCloseKey(self.0) };
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Open `key` under the current user, for reading or writing.
    fn open(key: &str, write: bool) -> Result<Key, u32> {
        let name = wide(key);
        let mut handle: HKEY = std::ptr::null_mut();
        let access = if write { KEY_WRITE } else { KEY_READ };
        // SAFETY: `name` is NUL-terminated and `handle` receives the key.
        let status =
            unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, name.as_ptr(), 0, access, &mut handle) };
        if status == 0 {
            Ok(Key(handle))
        } else {
            Err(status)
        }
    }

    /// Open `key`, creating it if it is not there.
    fn create(key: &str) -> Result<Key, u32> {
        let name = wide(key);
        let mut handle: HKEY = std::ptr::null_mut();
        // SAFETY: `name` is NUL-terminated, the optional pointers are null,
        // and `handle` receives the key.
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                name.as_ptr(),
                0,
                std::ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                std::ptr::null(),
                &mut handle,
                std::ptr::null_mut(),
            )
        };
        if status == 0 {
            Ok(Key(handle))
        } else {
            Err(status)
        }
    }

    /// The text of the Sluice value in `key`, if there is one.
    pub fn read_value(key: &str) -> Option<String> {
        let key = open(key, false).ok()?;
        let name = wide(VALUE);
        let mut bytes = 0u32;
        // SAFETY: a null buffer asks only for the size.
        let status = unsafe {
            RegGetValueW(
                key.0,
                std::ptr::null(),
                name.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut bytes,
            )
        };
        if status != 0 {
            return None;
        }
        let mut buffer = vec![0u16; (bytes as usize).div_ceil(2)];
        let mut size = (buffer.len() * 2) as u32;
        // SAFETY: `buffer` holds `size` bytes.
        let status = unsafe {
            RegGetValueW(
                key.0,
                std::ptr::null(),
                name.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buffer.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if status != 0 {
            return None;
        }
        let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        Some(String::from_utf16_lossy(&buffer[..end]))
    }

    pub fn write_value(key: &str, text: &str) -> Result<(), String> {
        let key = create(key).map_err(|e| format!("could not open the Run key (code {e})"))?;
        let name = wide(VALUE);
        let data = wide(text);
        // SAFETY: `data` is a NUL-terminated UTF-16 string of the byte length passed.
        let status = unsafe {
            RegSetValueExW(
                key.0,
                name.as_ptr(),
                0,
                REG_SZ,
                data.as_ptr().cast(),
                (data.len() * 2) as u32,
            )
        };
        if status == 0 {
            Ok(())
        } else {
            Err(format!("could not save the setting (code {status})"))
        }
    }

    pub fn remove_value(key: &str) -> Result<(), String> {
        let key = match open(key, true) {
            Ok(key) => key,
            // No key means no value, which is what was asked for.
            Err(e) if e == ERROR_FILE_NOT_FOUND => return Ok(()),
            Err(e) => return Err(format!("could not open the Run key (code {e})")),
        };
        let name = wide(VALUE);
        // SAFETY: `name` is NUL-terminated.
        let status = unsafe { RegDeleteValueW(key.0, name.as_ptr()) };
        match status {
            0 => Ok(()),
            e if e == ERROR_FILE_NOT_FOUND => Ok(()),
            e => Err(format!("could not remove the setting (code {e})")),
        }
    }

    /// Delete a whole key, for tests.
    #[cfg(test)]
    pub fn delete_key(key: &str) {
        use windows_sys::Win32::System::Registry::RegDeleteKeyW;
        let name = wide(key);
        // SAFETY: `name` is NUL-terminated.
        unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, name.as_ptr()) };
    }
}

#[cfg(not(windows))]
fn read_value(_key: &str) -> Option<String> {
    None
}

#[cfg(not(windows))]
fn write_value(_key: &str, _text: &str) -> Result<(), String> {
    Err("Open at sign-in works on Windows only".to_string())
}

#[cfg(not(windows))]
fn remove_value(_key: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(all(not(windows), test))]
fn delete_key(_key: &str) {}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// A key of this test's own, deleted again when dropped.
    struct TestKey(String);

    impl TestKey {
        fn new(label: &str) -> Self {
            Self(format!(
                r"Software\Sluice-Test-{label}-{}",
                std::process::id()
            ))
        }
    }

    impl Drop for TestKey {
        fn drop(&mut self) {
            delete_key(&self.0);
        }
    }

    fn exe(path: &str) -> PathBuf {
        PathBuf::from(path)
    }

    #[test]
    fn on_then_off() {
        let key = TestKey::new("on-off");
        let here = exe(r"C:\Apps\Sluice\sluice-app.exe");
        assert!(!is_on(&key.0, &here));
        set(&key.0, &here, true, false).unwrap();
        assert!(is_on(&key.0, &here));
        set(&key.0, &here, false, false).unwrap();
        assert!(!is_on(&key.0, &here));
    }

    #[test]
    fn a_value_for_another_exe_reads_as_off() {
        let key = TestKey::new("other");
        set(&key.0, &exe(r"C:\Old\Sluice\sluice-app.exe"), true, false).unwrap();
        assert!(!is_on(&key.0, &exe(r"C:\New\Sluice\sluice-app.exe")));
    }

    #[test]
    fn turning_on_repoints_a_value_for_another_exe() {
        let key = TestKey::new("repoint");
        let (old, new) = (exe(r"C:\Old\sluice-app.exe"), exe(r"C:\New\sluice-app.exe"));
        set(&key.0, &old, true, false).unwrap();
        set(&key.0, &new, true, false).unwrap();
        assert!(is_on(&key.0, &new));
        assert!(!is_on(&key.0, &old));
    }

    #[test]
    fn off_when_there_is_no_value_is_fine() {
        let key = TestKey::new("absent");
        set(&key.0, &exe(r"C:\x\sluice-app.exe"), false, false).unwrap();
        // The key does not even exist yet, and turning off still succeeds.
        assert!(!is_on(&key.0, &exe(r"C:\x\sluice-app.exe")));
    }

    #[test]
    fn a_path_with_spaces_is_quoted() {
        let key = TestKey::new("quoted");
        set(
            &key.0,
            &exe(r"C:\Program Files\Sluice\sluice-app.exe"),
            true,
            false,
        )
        .unwrap();
        assert_eq!(
            read_value(&key.0).as_deref(),
            Some(r#""C:\Program Files\Sluice\sluice-app.exe""#)
        );
    }

    #[test]
    fn an_old_entry_reads_as_on_and_gains_the_argument() {
        let key = TestKey::new("upgrade");
        let here = exe(r"C:\Program Files\Sluice\sluice-app.exe");
        set(&key.0, &here, true, false).unwrap(); // what 0.4.0 wrote
        assert!(is_on(&key.0, &here));
        refresh(&key.0, &here, true).unwrap();
        assert!(is_on(&key.0, &here));
        assert_eq!(
            read_value(&key.0).as_deref(),
            Some(r#""C:\Program Files\Sluice\sluice-app.exe" --tray"#)
        );
        refresh(&key.0, &here, false).unwrap();
        assert_eq!(
            read_value(&key.0).as_deref(),
            Some(r#""C:\Program Files\Sluice\sluice-app.exe""#)
        );
    }

    #[test]
    fn refresh_never_switches_the_entry_on_or_takes_another_exe() {
        let key = TestKey::new("refresh-off");
        let here = exe(r"C:\New\sluice-app.exe");
        refresh(&key.0, &here, true).unwrap();
        assert!(read_value(&key.0).is_none());
        set(&key.0, &exe(r"C:\Old\sluice-app.exe"), true, false).unwrap();
        refresh(&key.0, &here, true).unwrap();
        assert_eq!(
            read_value(&key.0).as_deref(),
            Some(r#""C:\Old\sluice-app.exe""#)
        );
    }
}
