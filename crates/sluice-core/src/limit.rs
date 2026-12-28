//! Which apps may be limited, and which paths are the same app.

use serde::{Deserialize, Serialize};

use crate::types::AppId;

/// The lowest upload cap, in bytes per second (64 Kbps).
pub const MIN_CAP_BPS: u64 = 8_000;
/// The highest upload cap, in bytes per second (10 Gbps).
pub const MAX_CAP_BPS: u64 = 1_250_000_000;

/// Longest path a rule may name, in characters.
const MAX_PATH_CHARS: usize = 1024;

/// Minutes in a day.
const DAY_MINUTES: u16 = 1440;

/// When a limit is in force, in the PC's local time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Schedule {
    /// Minutes after midnight it starts and ends. An end before the start is
    /// on the next day.
    pub from: u16,
    pub to: u16,
    /// The days it starts on: bit 0 is Monday, bit 6 Sunday.
    pub days: u8,
}

impl Schedule {
    pub fn valid(&self) -> bool {
        self.from < DAY_MINUTES
            && self.to < DAY_MINUTES
            && self.from != self.to
            && (1..=0x7f).contains(&self.days)
    }

    /// Whether it is in force at `minute` of `weekday` (0 is Monday).
    pub fn covers(&self, weekday: u8, minute: u16) -> bool {
        let on = |day: u8| self.days & (1 << (day % 7)) != 0;
        if self.from < self.to {
            on(weekday) && (self.from..self.to).contains(&minute)
        } else {
            (on(weekday) && minute >= self.from) || (on(weekday + 6) && minute < self.to)
        }
    }
}

/// The stretch a quota is counted over, by the PC's own calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Period {
    Day,
    Month,
}

/// The smallest quota, one megabyte, and the largest, a petabyte.
pub const MIN_QUOTA: u64 = 1_000_000;
pub const MAX_QUOTA: u64 = 1_000_000_000_000_000;

/// A limit that waits until its app has used this much internet traffic in
/// the day or month, up and down together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quota {
    pub bytes: u64,
    pub period: Period,
}

impl Quota {
    pub fn valid(&self) -> bool {
        (MIN_QUOTA..=MAX_QUOTA).contains(&self.bytes)
    }
}

/// All that one app is held to, to set it in one change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Limit {
    pub blocked: bool,
    /// Upload cap in bytes per second.
    pub up_bps: Option<u64>,
    /// When it is in force. `None` is always.
    pub schedule: Option<Schedule>,
    /// How much the app uses before it applies. `None` is nothing.
    pub quota: Option<Quota>,
}

impl Limit {
    pub fn valid(&self) -> bool {
        self.up_bps
            .is_none_or(|rate| (MIN_CAP_BPS..=MAX_CAP_BPS).contains(&rate))
            && self.schedule.is_none_or(|s| s.valid())
            && self.quota.is_none_or(|q| q.valid())
    }

    /// Whether it limits nothing. Times and an amount alone do not.
    pub fn is_none(&self) -> bool {
        !self.blocked && self.up_bps.is_none()
    }
}

/// Programs that are never limited: Windows' shared service host, and Sluice's
/// own programs.
const NEVER: [&str; 4] = ["svchost.exe", "sluiced.exe", "sluice-app.exe", "sluice.exe"];

/// The same on Linux, where files have no extension.
const NEVER_LINUX: [&str; 3] = ["sluiced", "sluice-app", "sluice"];

/// Programs of a Linux system that keep it online and let people sign in. A
/// limit on one could not be lifted without them.
const NEEDED: [&str; 31] = [
    "NetworkManager",
    "wpa_supplicant",
    "iwd",
    "dhclient",
    "dhcpcd",
    "dnsmasq",
    "systemd",
    "init",
    "dbus-daemon",
    "dbus-broker",
    "dbus-broker-launch",
    "login",
    "su",
    "sudo",
    "sudo-rs",
    "pkexec",
    "polkitd",
    "polkit-agent-helper-1",
    "unix_chkpwd",
    "sssd",
    "sssd_be",
    "sshd",
    "sshd-session",
    "sshd-auth",
    "gdm",
    "gdm3",
    "gdm-session-worker",
    "sddm",
    "sddm-helper",
    "lightdm",
    "agetty",
];

/// Where a Linux system has its own programs.
const SYSTEM_FOLDERS: [&str; 5] = ["/usr/", "/bin/", "/sbin/", "/lib/", "/lib64/"];

/// Whether `path` is written as on Linux. Paths tell by themselves which
/// system they are from, so the rules for both are tested on each.
fn is_unix(path: &str) -> bool {
    path.starts_with('/')
}

/// Whether a Linux system cannot do without the program at `path`.
fn needed(path: &str) -> bool {
    let system =
        SYSTEM_FOLDERS.iter().any(|f| path.starts_with(f)) && !path.starts_with("/usr/local/");
    let file = path.rsplit('/').next().unwrap_or_default();
    system && (NEEDED.contains(&file) || path.contains("/lib/systemd/"))
}

/// Whether a rule may name `app`: an ordinary program path on a local drive,
/// written the one way the system reports it, that is not on the never list.
/// Anything else (System, Unknown, a disguised spelling) is refused.
pub fn limitable(app: &AppId) -> bool {
    let path = app.0.as_str();
    if is_unix(path) {
        return path.chars().count() <= MAX_PATH_CHARS
            && !path.chars().any(char::is_control)
            // An empty part, "." and ".." name the same file in another way.
            && path[1..].split('/').all(|part| !matches!(part, "" | "." | ".."))
            && !path.rsplit('/').next().is_some_and(|f| NEVER_LINUX.contains(&f))
            && !needed(path);
    }
    let mut parts = path.split('\\');
    let drive = parts.next().unwrap_or_default().as_bytes();
    if !(drive.len() == 2 && drive[0].is_ascii_alphabetic() && drive[1] == b':') {
        return false;
    }
    if path.chars().count() > MAX_PATH_CHARS || path.chars().any(char::is_control) {
        return false;
    }
    let mut file = "";
    for part in parts {
        // An empty part, ".", ".." and a trailing dot or space all name the
        // same file in another way. The other characters cannot be in a name.
        if part.is_empty()
            || part.ends_with(['.', ' '])
            || part.contains(['"', '/', ':', '*', '?', '<', '>', '|'])
        {
            return false;
        }
        file = part;
    }
    !file.is_empty() && !NEVER.iter().any(|n| file.eq_ignore_ascii_case(n))
}

/// The most saved sets of limits.
pub const MAX_PROFILES: usize = 20;

/// Whether `name` may name a saved set of limits. It goes into a command line
/// in quotes, so it has no quote and no backslash.
pub fn profile_name_ok(name: &str) -> bool {
    (1..=40).contains(&name.chars().count())
        && name.trim() == name
        && !name
            .chars()
            .any(|c| c.is_control() || c == '"' || c == '\\')
}

/// `path` in lower case, one character for one. A character whose lower case
/// would not turn back into it is kept, because Windows takes the result for
/// another file (İ, the Kelvin sign). A Linux path is kept as it is, as case
/// tells files apart there.
pub fn lower_path(path: &str) -> String {
    if is_unix(path) {
        return path.to_owned();
    }
    path.chars()
        .map(|c| {
            let mut lower = c.to_lowercase();
            match (lower.next(), lower.next()) {
                (Some(l), None) if l.to_uppercase().eq([c]) || l == c => l,
                _ => c,
            }
        })
        .collect()
}

/// The path with version numbers in folder names replaced by `*`, so an app
/// that updates into a new folder is still recognised. The file name is kept.
pub fn version_key(app: &AppId) -> String {
    let path = app.0.as_str();
    let separator = if is_unix(path) { '/' } else { '\\' };
    let Some((folders, file)) = path.rsplit_once(separator) else {
        return path.to_owned();
    };
    let mut key = String::with_capacity(path.len());
    // The server of `\\server\share` may be an address, not a version.
    let server = if folders.starts_with(r"\\") {
        2
    } else {
        usize::MAX
    };
    for (depth, folder) in folders.split(separator).enumerate() {
        if depth == server {
            key.push_str(folder);
            key.push(separator);
            continue;
        }
        // `name_1.2.3_x64` carries the version between underscores.
        for (i, piece) in folder.split('_').enumerate() {
            if i > 0 {
                key.push('_');
            }
            push_without_version(&mut key, piece);
        }
        key.push(separator);
    }
    key.push_str(file);
    key
}

/// Append `piece`, with a dotted number at its end turned into `*` when it
/// stands alone or follows `-` or `v`.
fn push_without_version(key: &mut String, piece: &str) {
    // A build number after the version, as in Defender's `4.18.24090.11-0`.
    let piece = match piece.rsplit_once('-') {
        Some((version, build))
            if version.contains('.')
                && version.ends_with(|c: char| c.is_ascii_digit())
                && !build.is_empty()
                && build.bytes().all(|b| b.is_ascii_digit()) =>
        {
            version
        }
        _ => piece,
    };
    let start = piece
        .rfind(|c: char| !c.is_ascii_digit() && c != '.')
        .map_or(0, |i| {
            i + piece[i..].chars().next().map_or(1, char::len_utf8)
        });
    let (prefix, number) = piece.split_at(start);
    let dotted = number.contains('.') && number.split('.').all(|n| !n.is_empty());
    if dotted && (prefix.is_empty() || prefix.ends_with(['-', 'v'])) {
        key.push_str(prefix);
        key.push('*');
    } else {
        key.push_str(piece);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(s: &str) -> AppId {
        AppId(s.to_owned())
    }

    #[test]
    fn a_schedule_covers_its_times_and_runs_over_midnight() {
        // 09:00 to 17:00 on Mondays.
        let office = Schedule {
            from: 540,
            to: 1020,
            days: 1,
        };
        assert!(office.covers(0, 540) && office.covers(0, 1019));
        assert!(!office.covers(0, 539) && !office.covers(0, 1020) && !office.covers(1, 600));
        // 22:00 on Sunday to 06:00 on Monday.
        let night = Schedule {
            from: 1320,
            to: 360,
            days: 0x40,
        };
        assert!(night.covers(6, 1320) && night.covers(0, 359));
        assert!(!night.covers(0, 360) && !night.covers(0, 1320) && !night.covers(6, 100));
        assert!(office.valid() && night.valid());
        for (from, to, days) in [
            (60, 60, 1),
            (1440, 0, 1),
            (0, 1440, 1),
            (0, 60, 0),
            (0, 60, 128),
        ] {
            assert!(!Schedule { from, to, days }.valid(), "{from} {to} {days}");
        }
    }

    #[test]
    fn a_limit_is_valid_only_when_each_part_is() {
        let cap = |up_bps| Limit {
            up_bps: Some(up_bps),
            ..Limit::default()
        };
        assert!(cap(MIN_CAP_BPS).valid() && cap(MAX_CAP_BPS).valid());
        assert!(!cap(MIN_CAP_BPS - 1).valid() && !cap(MAX_CAP_BPS + 1).valid());
        let night = Schedule {
            from: 1320,
            to: 360,
            days: 0x7f,
        };
        let block = Limit {
            blocked: true,
            schedule: Some(night),
            quota: Some(Quota {
                bytes: MIN_QUOTA,
                period: Period::Day,
            }),
            ..Limit::default()
        };
        assert!(block.valid());
        let never = Limit {
            schedule: Some(Schedule { days: 0, ..night }),
            ..block
        };
        let tiny = Limit {
            quota: Some(Quota {
                bytes: MIN_QUOTA - 1,
                period: Period::Day,
            }),
            ..block
        };
        assert!(!never.valid() && !tiny.valid());
    }

    #[test]
    fn times_without_a_block_or_cap_limit_nothing() {
        let times = Limit {
            schedule: Some(Schedule {
                from: 0,
                to: 60,
                days: 1,
            }),
            ..Limit::default()
        };
        assert!(times.is_none() && Limit::default().is_none());
        let block = Limit {
            blocked: true,
            ..times
        };
        let cap = Limit {
            up_bps: Some(MIN_CAP_BPS),
            ..times
        };
        assert!(!block.is_none() && !cap.is_none());
    }

    #[test]
    fn lower_casing_a_path_never_names_another_file() {
        assert_eq!(
            lower_path(r"C:\Program Files\A.EXE"),
            r"c:\program files\a.exe"
        );
        // The lower case of İ and of the Kelvin sign are other file names.
        assert_eq!(
            lower_path("C:\\\u{130}brahim\\\u{212a}.exe"),
            "c:\\\u{130}brahim\\\u{212a}.exe"
        );
        // Σ is σ wherever it stands, not the word-final ς.
        assert_eq!(lower_path("ΟΔΟΣ"), "οδοσ");
    }

    #[test]
    fn only_an_ordinary_program_path_is_limitable() {
        for ok in [r"c:\program files\steam\steam.exe", r"d:\games\x.exe"] {
            assert!(limitable(&id(ok)), "{ok}");
        }
        let long = format!(r"c:\{}.exe", "a".repeat(1024));
        for no in [
            "system",
            "unknown",
            "registry",
            r"\\server\share\x.exe",
            r"c:\dir\",
            "c:\\a\"b.exe",
            "c:\\a\nb.exe",
            long.as_str(),
            r"c:\windows\system32\svchost.exe",
            r"c:\program files\sluice\sluiced.exe",
            r"d:\portable\sluice-app.exe",
            r"c:\program files\sluice\sluice.exe",
            // Other spellings Windows would accept for the same file.
            r"c:\windows\system32\svchost.exe.",
            r"c:\windows\system32\svchost.exe ",
            r"c:\windows\system32\svchost.exe::$data",
            r"c:\windows\.\system32\a.exe",
            r"c:\a\..\a.exe",
            r"c:\a\\a.exe",
            "c:/a.exe",
            r"c:\a\*.exe",
        ] {
            assert!(!limitable(&id(no)), "{no:?}");
        }
    }

    #[test]
    fn on_linux_the_system_and_sluice_itself_are_never_limited() {
        for ok in [
            "/usr/lib/firefox/firefox",
            "/opt/google/chrome/chrome",
            "/snap/firefox/current/usr/lib/firefox/firefox",
            "/home/nimal/My Apps/Obsidian.AppImage",
            "/usr/bin/curl",
            // Only a name that a program gave itself.
            "/home/nimal/sudo",
            "/usr/local/bin/systemd",
        ] {
            assert!(limitable(&id(ok)), "{ok}");
        }
        let long = format!("/{}", "a".repeat(1024));
        for no in [
            "/",
            "/usr/bin/",
            "/usr//bin/curl",
            "/usr/bin/../bin/curl",
            "/./curl",
            "/a\nb",
            long.as_str(),
            "usr/bin/curl",
            "/usr/bin/sluiced",
            "/home/nimal/sluice/sluice-app",
            "/usr/lib/systemd/systemd-resolved",
            "/lib/systemd/systemd-networkd",
            "/usr/sbin/NetworkManager",
            "/usr/bin/NetworkManager",
            "/usr/bin/sudo",
            "/usr/lib/polkit-1/polkitd",
        ] {
            assert!(!limitable(&id(no)), "{no:?}");
        }
    }

    #[test]
    fn linux_paths_keep_their_case_and_lose_their_version() {
        assert_eq!(lower_path("/opt/Discord/Discord"), "/opt/Discord/Discord");
        for (path, key) in [
            ("/home/a/.config/app-1.0.9/App", "/home/a/.config/app-*/App"),
            ("/opt/tool/v1.2.3/tool", "/opt/tool/v*/tool"),
            ("/usr/bin/python3.12", "/usr/bin/python3.12"),
            ("/usr/lib/python3.12/a", "/usr/lib/python3.12/a"),
            (r"/opt/a\b-1.2/c", r"/opt/a\b-*/c"),
            ("/a", "/a"),
        ] {
            assert_eq!(version_key(&id(path)), key);
        }
    }

    #[test]
    fn a_build_number_goes_with_the_version_and_a_server_stays() {
        assert_eq!(
            version_key(&id(r"c:\p\platform\4.18.24090.11-0\a.exe")),
            r"c:\p\platform\*\a.exe"
        );
        assert_eq!(
            version_key(&id(r"\\10.0.0.5\share\1.2\a.exe")),
            r"\\10.0.0.5\share\*\a.exe"
        );
    }

    #[test]
    fn a_new_version_folder_is_the_same_app() {
        for (a, b) in [
            (
                r"c:\u\discord\app-1.0.9\discord.exe",
                r"c:\u\discord\app-1.0.10\discord.exe",
            ),
            (
                r"c:\p\chrome\131.0.6778.86\a.exe",
                r"c:\p\chrome\132.0.1\a.exe",
            ),
            (r"c:\p\tool\v1.2.3\a.exe", r"c:\p\tool\v1.3\a.exe"),
            (
                r"c:\program files\windowsapps\v.app_1.2.3.0_x64__abc\a.exe",
                r"c:\program files\windowsapps\v.app_1.3.0.0_x64__abc\a.exe",
            ),
        ] {
            assert_eq!(version_key(&id(a)), version_key(&id(b)), "{a}");
        }
    }

    #[test]
    fn different_apps_stay_apart() {
        for (a, b) in [
            (r"c:\x\app-1.2\a.exe", r"c:\y\app-1.2\a.exe"),
            // A file name is never changed.
            (r"c:\x\tool-1.2.exe", r"c:\x\tool-1.3.exe"),
            (
                r"c:\games\half-life 2\hl2.exe",
                r"c:\games\half-life 3\hl2.exe",
            ),
        ] {
            assert_ne!(version_key(&id(a)), version_key(&id(b)), "{a}");
        }
    }
}
