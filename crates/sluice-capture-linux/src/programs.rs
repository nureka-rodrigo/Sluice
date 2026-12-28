//! What a process counts as: which app its executable is, and what that app
//! is called. Only text comes in here. Reading `/proc` and finding the
//! `.desktop` files is up to [`crate::process`].

use std::collections::HashMap;

use sluice_core::DesktopEntry;

/// Folders that hold programs of many packages, so that being in one of them
/// says nothing about belonging together.
const SHARED: [&str; 9] = [
    "/usr/bin",
    "/usr/sbin",
    "/usr/local/bin",
    "/usr/local/sbin",
    "/usr/games",
    "/bin",
    "/sbin",
    "/snap/bin",
    "/usr/libexec",
];

/// The path as an app is known by, from what `/proc/<pid>/exe` links to: the
/// mark of a file that an update replaced is taken off, and the revision of a
/// Snap turned into `current`, which leads to the same file.
pub fn app_path(exe: &str) -> String {
    let exe = exe.strip_suffix(" (deleted)").unwrap_or(exe);
    if let Some(rest) = exe.strip_prefix("/snap/") {
        let mut parts = rest.splitn(3, '/');
        if let (Some(name), Some(revision), Some(file)) = (parts.next(), parts.next(), parts.next())
        {
            // `x12` is one that was installed from a file.
            let number = revision.strip_prefix('x').unwrap_or(revision);
            if !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()) {
                return format!("/snap/{name}/current/{file}");
            }
        }
    }
    exe.to_owned()
}

/// The path of a Flatpak's program outside its sandbox. Inside, `exe` starts
/// with `/app/`, and `info` is the sandbox's `/.flatpak-info`.
pub fn flatpak_path(exe: &str, info: &str) -> Option<String> {
    let exe = exe.strip_suffix(" (deleted)").unwrap_or(exe);
    let file = exe.strip_prefix("/app/")?;
    let (mut id, mut place) = (None, None);
    let mut group = "";
    for line in info.lines() {
        if line.starts_with('[') {
            group = line;
            continue;
        }
        match (group, line.split_once('=')) {
            ("[Application]", Some(("name", value))) => id = Some(value),
            ("[Instance]", Some(("app-path", value))) => place = Some(value),
            _ => {}
        }
    }
    let id = id.filter(|id| {
        !id.is_empty()
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    })?;
    // `<installation>/app/<id>/<arch>/<branch>/<commit>/files`
    let place = place.filter(|p| p.starts_with('/') && !p.contains(char::is_control))?;
    let root = &place[..place.find(&format!("/app/{id}/"))?];
    Some(format!("{root}/app/{id}/current/active/files/{file}"))
}

/// The AppImage a program was started from, out of its environment. The
/// program itself runs from a folder that is another one at every start.
pub fn appimage_path(exe: &str, environ: &[u8]) -> Option<String> {
    if !exe.starts_with("/tmp/.mount_") {
        return None;
    }
    environ
        .split(|b| *b == 0)
        .find_map(|var| var.strip_prefix(b"APPIMAGE="))
        .and_then(|path| std::str::from_utf8(path).ok())
        .filter(|path| path.starts_with('/') && !path.contains(char::is_control))
        // Nothing the system installed is an AppImage.
        .filter(|path| !path.starts_with("/usr/"))
        .map(str::to_owned)
}

/// Whether `/proc/<pid>/stat` is that of a kernel thread.
pub fn is_kernel_thread(stat: &str) -> bool {
    const PF_KTHREAD: u32 = 0x0020_0000;
    // The name is in brackets and may hold brackets and spaces itself.
    stat.rsplit_once(')')
        .and_then(|(_, fields)| fields.split_ascii_whitespace().nth(6))
        .and_then(|flags| flags.parse::<u32>().ok())
        .is_some_and(|flags| flags & PF_KTHREAD != 0)
}

/// Names of apps, from the system's `.desktop` files.
#[derive(Debug, Default)]
pub struct Names {
    /// `None` where entries disagree about it.
    by_key: HashMap<String, Option<String>>,
}

/// Where the program of an entry was found.
#[derive(Debug, Clone, Copy)]
pub struct Found<'a> {
    /// Its path, with no links in it.
    pub path: &'a str,
    /// Whether it is a script, which starts the real program.
    pub script: bool,
}

impl Names {
    /// Takes in the entry of the file `stem.desktop`. `found` is where its
    /// program is, if anywhere.
    pub fn add(&mut self, stem: &str, entry: &DesktopEntry, found: Option<Found>) {
        if let Some(snap) = entry.program.strip_prefix("/snap/bin/") {
            // `name.app` for the others that a Snap brings along.
            if !snap.contains('.') {
                self.name(format!("/snap/{snap}/"), &entry.name);
            }
            return;
        }
        // The files of Flatpaks are named after them. For others this key is
        // never looked for.
        self.name(format!("/app/{stem}/"), &entry.name);
        let Some(found) = found else { return };
        self.name(found.path.to_owned(), &entry.name);
        // `/opt/google/chrome/google-chrome` is a script that starts `chrome`
        // beside it.
        if let Some((folder, _)) = found.path.rsplit_once('/').filter(|_| found.script) {
            if !folder.is_empty() && !SHARED.contains(&folder) {
                self.name(format!("{folder}/"), &entry.name);
            }
        }
    }

    fn name(&mut self, key: String, name: &str) {
        self.by_key
            .entry(key)
            .and_modify(|known| {
                if known.as_deref() != Some(name) {
                    *known = None;
                }
            })
            .or_insert_with(|| Some(name.to_owned()));
    }

    /// What the app at `path` is called: by its entry, or else its file.
    pub fn of(&self, path: &str) -> String {
        let (folder, file) = path.rsplit_once('/').unwrap_or(("", path));
        let known = |key: &str| self.by_key.get(key).cloned().flatten();
        known(path)
            .or_else(|| {
                let snap = path.strip_prefix("/snap/")?.split('/').next()?;
                known(&format!("/snap/{snap}/"))
            })
            .or_else(|| {
                let (_, rest) = path.split_once("/app/")?;
                known(&format!("/app/{}/", rest.split('/').next()?))
            })
            .or_else(|| known(&format!("{folder}/")))
            .unwrap_or_else(|| if file.is_empty() { path } else { file }.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, exec: &str) -> DesktopEntry {
        DesktopEntry::parse(&format!(
            "[Desktop Entry]\nType=Application\nName={name}\nExec={exec}\n"
        ))
        .unwrap()
    }

    #[test]
    fn an_update_does_not_make_another_app() {
        for (exe, app) in [
            ("/usr/bin/curl", "/usr/bin/curl"),
            (
                "/usr/lib/firefox/firefox (deleted)",
                "/usr/lib/firefox/firefox",
            ),
            (
                "/snap/firefox/4793/usr/lib/firefox/firefox",
                "/snap/firefox/current/usr/lib/firefox/firefox",
            ),
            ("/snap/mine/x2/bin/mine", "/snap/mine/current/bin/mine"),
            (
                "/snap/firefox/current/firefox",
                "/snap/firefox/current/firefox",
            ),
            ("/snap/odd", "/snap/odd"),
        ] {
            assert_eq!(app_path(exe), app, "{exe}");
        }
    }

    const INFO: &str = "[Application]\nname=org.mozilla.firefox\nruntime=runtime/org.freedesktop.Platform/x86_64/24.08\n\n[Instance]\ninstance-id=1\napp-path=/var/lib/flatpak/app/org.mozilla.firefox/x86_64/stable/0a1b2c/files\n";

    #[test]
    fn a_flatpak_is_found_outside_its_sandbox() {
        assert_eq!(
            flatpak_path("/app/lib/firefox/firefox", INFO).as_deref(),
            Some(
                "/var/lib/flatpak/app/org.mozilla.firefox/current/active/files/lib/firefox/firefox"
            )
        );
        assert_eq!(flatpak_path("/usr/bin/python3.12", INFO), None);
        assert_eq!(flatpak_path("/app/a", ""), None);
        // A sandbox that somebody else made up.
        let odd = INFO.replace("name=org.mozilla.firefox", "name=../../bin");
        assert_eq!(flatpak_path("/app/a", &odd), None);
        let elsewhere = INFO.replace(
            "app-path=/var/lib/flatpak/app/org.mozilla",
            "app-path=/usr/org",
        );
        assert_eq!(flatpak_path("/app/a", &elsewhere), None);
    }

    #[test]
    fn an_appimage_is_its_own_file() {
        let env = b"HOME=/home/a\0APPIMAGE=/home/a/Apps/Obsidian.AppImage\0PATH=/bin\0";
        assert_eq!(
            appimage_path("/tmp/.mount_ObsidiAb12Cd/obsidian", env).as_deref(),
            Some("/home/a/Apps/Obsidian.AppImage")
        );
        assert_eq!(appimage_path("/usr/bin/curl", env), None);
        assert_eq!(
            appimage_path("/tmp/.mount_a/a", b"APPIMAGE=/usr/bin/apt\0"),
            None
        );
        assert_eq!(appimage_path("/tmp/.mount_a/a", b"APPIMAGE=a\0"), None);
        assert_eq!(appimage_path("/tmp/.mount_a/a", b""), None);
    }

    #[test]
    fn kernel_threads_are_told_from_programs() {
        assert!(is_kernel_thread("2 (kthreadd) S 0 0 0 0 -1 2129984 0 0"));
        assert!(is_kernel_thread("9 (a) b (c)) I 2 0 0 0 -1 69238880 0 0"));
        assert!(!is_kernel_thread(
            "900 (bash) S 1 900 900 34816 900 4194304 0"
        ));
        assert!(!is_kernel_thread(""));
    }

    #[test]
    fn names_come_from_entries_and_else_from_the_file() {
        let mut names = Names::default();
        let at = |path| {
            Some(Found {
                path,
                script: false,
            })
        };
        names.add(
            "org.gnome.Epiphany",
            &entry("Web", "epiphany %U"),
            at("/usr/bin/epiphany"),
        );
        names.add(
            "google-chrome",
            &entry("Google Chrome", "/usr/bin/google-chrome-stable %U"),
            Some(Found {
                path: "/opt/google/chrome/google-chrome",
                script: true,
            }),
        );
        names.add(
            "firefox_firefox",
            &entry("Firefox", "/snap/bin/firefox %u"),
            None,
        );
        names.add(
            "org.gimp.GIMP",
            &entry(
                "GIMP",
                "/usr/bin/flatpak run --command=gimp-3.0 org.gimp.GIMP",
            ),
            None,
        );
        for (path, name) in [
            ("/usr/bin/epiphany", "Web"),
            ("/opt/google/chrome/chrome", "Google Chrome"),
            ("/snap/firefox/current/usr/lib/firefox/firefox", "Firefox"),
            (
                "/var/lib/flatpak/app/org.gimp.GIMP/current/active/files/bin/gimp-3.0",
                "GIMP",
            ),
            ("/usr/bin/python3.12", "python3.12"),
            ("/usr/bin/curl", "curl"),
        ] {
            assert_eq!(names.of(path), name, "{path}");
        }
    }

    #[test]
    fn a_name_that_entries_disagree_on_is_not_used() {
        let mut names = Names::default();
        let office = Some(Found {
            path: "/usr/lib/libreoffice/program/soffice",
            script: true,
        });
        names.add(
            "writer",
            &entry("LibreOffice Writer", "libreoffice --writer"),
            office,
        );
        names.add(
            "calc",
            &entry("LibreOffice Calc", "libreoffice --calc"),
            office,
        );
        assert_eq!(
            names.of("/usr/lib/libreoffice/program/soffice.bin"),
            "soffice.bin"
        );
        // A script in a shared folder names nothing else in it.
        let script = Some(Found {
            path: "/usr/bin/tool",
            script: true,
        });
        names.add("tool", &entry("Tool", "tool"), script);
        assert_eq!(names.of("/usr/bin/tool"), "Tool");
        assert_eq!(names.of("/usr/bin/other"), "other");
    }
}
