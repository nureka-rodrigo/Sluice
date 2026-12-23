//! The settings the Rust side needs while there is no window. They live in a
//! small JSON file in the app's config folder, not in web storage.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::look::TrayLook;
use crate::plan::{Plan, Told};

/// How speeds are written, as `RateUnit` in the front end.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum RateUnit {
    #[default]
    Bits,
    Bytes,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct Prefs {
    /// Closing the window leaves Sluice next to the clock.
    pub keep_in_tray: bool,
    pub rate_unit: RateUnit,
    pub tray_look: TrayLook,
    pub plan: Plan,
    pub plan_told: Option<Told>,
    pub notify_new_app: bool,
    pub notify_upload: bool,
    pub notify_weekly: bool,
    /// Changes to DNS, the proxy and the hosts file.
    pub notify_system: bool,
    /// A notification for a new device. Off until asked for.
    pub notify_device: bool,
    /// Ping the router and the internet, and keep a log. Off until asked for.
    pub ping_watch: bool,
    /// Watch for look-alike Wi-Fi. Off until asked for.
    pub wifi_watch: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            keep_in_tray: true,
            rate_unit: RateUnit::default(),
            tray_look: TrayLook::default(),
            plan: Plan::default(),
            plan_told: None,
            notify_new_app: true,
            notify_upload: true,
            notify_weekly: true,
            notify_system: true,
            notify_device: false,
            ping_watch: false,
            wifi_watch: false,
        }
    }
}

/// What the file says, or the defaults when it is missing or broken.
pub fn load(path: &Path) -> Prefs {
    load_json(path)
}

pub fn load_json<T: DeserializeOwned + Default>(path: &Path) -> T {
    std::fs::read(path)
        .ok()
        // A struct would also parse from an array, which is not ours.
        .filter(|bytes| bytes.trim_ascii_start().starts_with(b"{"))
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Write the file, whole or not at all.
pub fn save(path: &Path, prefs: Prefs) -> std::io::Result<()> {
    save_json(path, &prefs)
}

pub fn save_json<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let part = path.with_extension("json.part");
    // On disk before it takes the old one's place, so a power cut leaves one of them.
    let mut file = std::fs::File::create(&part)?;
    std::io::Write::write_all(&mut file, &serde_json::to_vec(value)?)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&part, path)
}

/// The preferences in use, and the file they are kept in. Managed state.
pub struct PrefsState {
    path: PathBuf,
    now: Mutex<Prefs>,
}

impl PrefsState {
    pub fn new(path: PathBuf) -> Self {
        let now = Mutex::new(load(&path));
        Self { path, now }
    }

    fn lock(&self) -> MutexGuard<'_, Prefs> {
        self.now.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn get(&self) -> Prefs {
        *self.lock()
    }

    /// Change and save. A change that cannot be saved is not made.
    pub fn update(&self, change: impl FnOnce(&mut Prefs)) -> Result<Prefs, String> {
        let mut now = self.lock();
        let mut next = *now;
        change(&mut next);
        if next != *now {
            save(&self.path, next).map_err(|e| format!("could not save the setting: {e}"))?;
            *now = next;
        }
        Ok(next)
    }

    /// Change even if it cannot be saved: for what only stops repeats, which
    /// is still worth keeping for the rest of this run.
    pub fn remember(&self, change: impl FnOnce(&mut Prefs)) {
        let mut now = self.lock();
        let mut next = *now;
        change(&mut next);
        if next != *now {
            *now = next;
            if let Err(e) = save(&self.path, next) {
                eprintln!("could not save the preferences: {e}");
            }
        }
    }
}

#[tauri::command]
pub fn prefs_get(state: tauri::State<'_, PrefsState>) -> Prefs {
    state.get()
}

#[tauri::command]
pub fn prefs_set_rate_unit(
    state: tauri::State<'_, PrefsState>,
    unit: RateUnit,
) -> Result<(), String> {
    state.update(|p| p.rate_unit = unit).map(|_| ())
}

/// What the tray wears. The page sends it whenever the look changes.
#[tauri::command]
pub fn prefs_set_tray_look(
    state: tauri::State<'_, PrefsState>,
    look: TrayLook,
) -> Result<(), String> {
    state.update(|p| p.tray_look = look.checked()).map(|_| ())
}

#[tauri::command]
pub fn prefs_set_notify(
    state: tauri::State<'_, PrefsState>,
    new_app: bool,
    upload: bool,
    weekly: bool,
    system: bool,
    device: bool,
) -> Result<(), String> {
    state
        .update(|p| {
            p.notify_new_app = new_app;
            p.notify_upload = upload;
            p.notify_weekly = weekly;
            p.notify_system = system;
            p.notify_device = device;
        })
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh folder of this test's own, removed on drop.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("sluice-prefs-{label}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn missing_and_broken_files_give_the_defaults() {
        let dir = TempDir::new("broken");
        let path = dir.0.join("prefs.json");
        let defaults = Prefs {
            keep_in_tray: true,
            rate_unit: RateUnit::Bits,
            ..Prefs::default()
        };
        assert_eq!(load(&path), defaults);
        for text in ["", "{", "[false,\"bytes\"]", r#"{"keep_in_tray":"yes"}"#] {
            std::fs::write(&path, text).unwrap();
            assert_eq!(load(&path), defaults, "{text:?}");
        }
    }

    #[test]
    fn a_saved_choice_comes_back_and_unknown_fields_are_ignored() {
        let dir = TempDir::new("saved");
        let path = dir.0.join("sub").join("prefs.json");
        let chosen = Prefs {
            keep_in_tray: false,
            rate_unit: RateUnit::Bytes,
            tray_look: TrayLook {
                light: TrayLook::default().dark,
                size: 125,
                ..TrayLook::default()
            },
            plan: Plan {
                enabled: true,
                ..Plan::default()
            },
            plan_told: Some(Told {
                cycle: 2_026_120_500,
                percent: 50,
            }),
            notify_weekly: false,
            ..Prefs::default()
        };
        save(&path, chosen).unwrap(); // creates the folder
        assert_eq!(load(&path), chosen);
        std::fs::write(&path, r#"{"rate_unit":"bytes","later":1}"#).unwrap();
        assert_eq!(
            load(&path),
            Prefs {
                rate_unit: RateUnit::Bytes,
                ..Prefs::default()
            }
        );
    }

    #[test]
    fn a_change_that_cannot_be_saved_is_not_made() {
        let dir = TempDir::new("unsaved");
        // A folder where the file should be.
        let path = dir.0.join("prefs.json");
        std::fs::create_dir(&path).unwrap();
        let state = PrefsState::new(path);
        assert!(state.update(|p| p.keep_in_tray = false).is_err());
        assert!(state.get().keep_in_tray);
        state.remember(|p| p.keep_in_tray = false);
        assert!(!state.get().keep_in_tray);
    }
}
