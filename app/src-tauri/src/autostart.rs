//! "Open Sluice when I sign in": one value in the current user's Run key, or on
//! Linux one file in their autostart folder. It needs no administrator rights
//! and affects only this user.

use std::path::Path;

use crate::prefs::PrefsState;

/// The Run key: programs listed here start when this user signs in.
#[cfg(windows)]
pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// The value's name.
#[cfg(windows)]
const VALUE: &str = "Sluice";

/// Where the entry of this user goes.
#[cfg(windows)]
fn own_key() -> Option<String> {
    Some(RUN_KEY.to_owned())
}

/// The folder whose `.desktop` files are started when this user signs in.
#[cfg(not(windows))]
fn own_key() -> Option<String> {
    let config = std::env::var("XDG_CONFIG_HOME")
        .ok()
        .filter(|dir| dir.starts_with('/'))
        .or_else(|| Some(format!("{}/.config", std::env::var("HOME").ok()?)))?;
    Some(format!("{config}/autostart"))
}

/// The text stored for `exe`: its path in double quotes, so a path with
/// spaces is not split into a program and arguments.
fn quoted(exe: &Path) -> String {
    let path = exe.display().to_string();
    if cfg!(windows) {
        format!("\"{path}\"")
    } else {
        format!("\"{}\"", for_exec(&path))
    }
}

/// A path between the quotes of an `Exec` line: some characters mean something
/// there, and a backslash is escaped once as a string and once in the quotes.
fn for_exec(path: &str) -> String {
    let mut text = String::with_capacity(path.len());
    for c in path.chars() {
        match c {
            '\\' => text.push_str(r"\\\\"),
            '"' | '`' | '$' => text.extend([r"\\", c.encode_utf8(&mut [0; 4])]),
            '%' => text.push_str("%%"),
            c => text.push(c),
        }
    }
    text
}

const NO_HOME: &str = "could not find your settings folder";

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
        .and_then(|exe| refresh(&own_key().ok_or(NO_HOME)?, &exe, tray))
    {
        eprintln!("could not update the sign-in entry: {e}");
    }
}

/// Whether Sluice opens at sign-in, for this app's own exe.
#[tauri::command]
pub fn autostart_state() -> bool {
    own_key().is_some_and(|key| std::env::current_exe().is_ok_and(|exe| is_on(&key, &exe)))
}

/// Turn the entry on or off, and report what is stored afterwards.
#[tauri::command]
pub fn autostart_set(prefs: tauri::State<'_, PrefsState>, on: bool) -> Result<bool, String> {
    let exe = std::env::current_exe().map_err(|e| format!("could not find the app: {e}"))?;
    let key = own_key().ok_or(NO_HOME)?;
    set(&key, &exe, on, prefs.get().keep_in_tray)?;
    Ok(is_on(&key, &exe))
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
use folder::{read_value, remove_value, write_value};

#[cfg(all(not(windows), test))]
use folder::delete_key;

/// The same as in the registry, with a folder for the key.
#[cfg(not(windows))]
mod folder {
    use std::fs;
    use std::io::ErrorKind;
    use std::path::{Path, PathBuf};

    fn file(folder: &str) -> PathBuf {
        Path::new(folder).join("Sluice.desktop")
    }

    /// What the entry starts, unless it is there but switched off, as the
    /// settings of some desktops do.
    pub fn read_value(folder: &str) -> Option<String> {
        super::exec_of(&fs::read_to_string(file(folder)).ok()?)
    }

    pub fn write_value(folder: &str, text: &str) -> Result<(), String> {
        fs::create_dir_all(folder)
            .and_then(|()| fs::write(file(folder), super::entry_file(text)))
            .map_err(|e| format!("could not save the setting: {e}"))
    }

    pub fn remove_value(folder: &str) -> Result<(), String> {
        match fs::remove_file(file(folder)) {
            Err(e) if e.kind() != ErrorKind::NotFound => {
                Err(format!("could not remove the setting: {e}"))
            }
            _ => Ok(()),
        }
    }

    /// Delete a whole folder, for tests.
    #[cfg(test)]
    pub fn delete_key(folder: &str) {
        let _ = fs::remove_dir_all(folder);
    }
}

/// The `.desktop` file that starts `exec`.
#[cfg(any(not(windows), test))]
fn entry_file(exec: &str) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=Sluice\nIcon=sluice-app\nExec={exec}\n\
         X-GNOME-Autostart-enabled=true\n"
    )
}

/// What a `.desktop` file starts, or `None` when it is switched off.
#[cfg(any(not(windows), test))]
fn exec_of(text: &str) -> Option<String> {
    let mut exec = None;
    for line in text.lines() {
        match line.split_once('=') {
            Some(("Exec", value)) => exec = Some(value.to_owned()),
            Some(("Hidden", "true")) | Some(("X-GNOME-Autostart-enabled", "false")) => return None,
            _ => {}
        }
    }
    exec
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// A key of this test's own, deleted again when dropped.
    struct TestKey(String);

    impl TestKey {
        fn new(label: &str) -> Self {
            let name = format!("Sluice-Test-{label}-{}", std::process::id());
            Self(if cfg!(windows) {
                format!(r"Software\{name}")
            } else {
                std::env::temp_dir().join(name).display().to_string()
            })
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
    fn a_desktop_entry_is_read_back_unless_it_is_switched_off() {
        let file = entry_file(r#""/usr/bin/sluice-app" --tray"#);
        assert_eq!(
            exec_of(&file).as_deref(),
            Some(r#""/usr/bin/sluice-app" --tray"#)
        );
        assert_eq!(
            exec_of(&file.replace("enabled=true", "enabled=false")),
            None
        );
        assert_eq!(exec_of(&format!("{file}Hidden=true\n")), None);
        assert_eq!(exec_of(""), None);
    }

    #[test]
    fn a_path_in_a_desktop_entry_is_escaped() {
        assert_eq!(for_exec("/opt/My Apps/a"), "/opt/My Apps/a");
        assert_eq!(for_exec(r#"/a"b$c`d%e"#), r#"/a\\"b\\$c\\`d%%e"#);
        assert_eq!(for_exec(r"/a\b"), r"/a\\\\b");
    }

    /// The paths in these are written as Windows keeps them.
    #[cfg(windows)]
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

    #[cfg(windows)]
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

    #[cfg(windows)]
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
