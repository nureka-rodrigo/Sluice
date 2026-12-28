//! Reading `.desktop` files, which is how Linux programs say what they are
//! called and which icon they have. The daemon takes names from them and the
//! GUI takes icons.

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// What Sluice uses of one application's `.desktop` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopEntry {
    /// The untranslated name.
    pub name: String,
    /// The program it starts: a path, or a name to look up in `PATH`.
    pub program: String,
    /// A path, or a name to look up in the icon themes.
    pub icon: Option<String>,
}

/// Programs that run other programs. An entry that starts one of these says
/// nothing about it: `python3` is not called what one Python script is called.
const RUNNERS: [&str; 16] = [
    "sh", "bash", "dash", "zsh", "env", "python", "perl", "ruby", "java", "node", "gjs", "mono",
    "wine", "electron", "pkexec", "snap",
];

impl DesktopEntry {
    /// The entry in `text`, or `None` when it is not an application, is
    /// marked as deleted, or does not tell which program it starts.
    pub fn parse(text: &str) -> Option<Self> {
        let (mut name, mut exec, mut icon) = (None, None, None);
        let mut application = false;
        let mut inside = false;
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                // The groups after it are actions, with names of their own.
                if inside {
                    break;
                }
                inside = line == "[Desktop Entry]";
                continue;
            }
            if !inside || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim_start();
            match key.trim_end() {
                "Type" => application = value == "Application",
                "Hidden" if value == "true" => return None,
                "Name" => name = Some(unescape(value)),
                "Exec" => exec = Some(unescape(value)),
                "Icon" => icon = Some(unescape(value)),
                _ => {}
            }
        }
        if !application {
            return None;
        }
        Some(Self {
            name: name.filter(|n| !n.is_empty())?,
            program: program(&exec?)?,
            icon: icon.filter(|i| !i.is_empty()),
        })
    }
}

/// The escapes every string in a `.desktop` file may have.
fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            // Not one of them: `\"` and the like belong to `Exec`'s quotes.
            Some(other) => out.extend(['\\', other]),
            None => out.push('\\'),
        }
    }
    out
}

/// The program an `Exec` line starts, seen through `env` and `flatpak run`.
fn program(exec: &str) -> Option<String> {
    let mut words = words(exec).into_iter().peekable();
    if words.peek().is_some_and(|w| file_name(w) == "env") {
        words.next();
        while words.peek().is_some_and(|w| w.contains('=')) {
            words.next();
        }
    }
    let first = words.next()?;
    if file_name(&first) == "flatpak" {
        return words
            .find_map(|w| w.strip_prefix("--command=").map(str::to_owned))
            .filter(|w| !is_runner(w));
    }
    (!is_runner(&first)).then_some(first)
}

fn is_runner(program: &str) -> bool {
    let name = file_name(program);
    // `python3.12` and `ruby3.2` are `python` and `ruby`.
    let name = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    name.is_empty() || RUNNERS.contains(&name)
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The arguments of an `Exec` line. An argument may be in double quotes, where
/// a backslash keeps the next character as it is.
fn words(exec: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quoted = false;
    let mut chars = exec.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                word.get_or_insert_default();
            }
            '\\' if quoted => word.get_or_insert_default().extend(chars.next()),
            c if c.is_whitespace() && !quoted => words.extend(word.take()),
            c => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    words
}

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

/// Where the program of an entry was found.
#[derive(Debug, Clone, Copy)]
pub struct Found<'a> {
    /// Its path, with no links in it.
    pub path: &'a str,
    /// Whether it is a script, which starts the real program.
    pub script: bool,
}

/// What `.desktop` files say about the programs they start: a name, or an
/// icon.
#[derive(Debug)]
pub struct Programs<T> {
    /// `None` where entries disagree about it.
    by_key: HashMap<String, Option<T>>,
}

impl<T> Default for Programs<T> {
    fn default() -> Self {
        Self {
            by_key: HashMap::new(),
        }
    }
}

impl<T: Clone + PartialEq> Programs<T> {
    /// Reads every entry in `folders`. A program without a folder is looked
    /// for in `path`, and `what` picks what to keep of an entry.
    pub fn read<F, P>(folders: &[F], path: &[P], what: impl Fn(DesktopEntry) -> Option<T>) -> Self
    where
        F: AsRef<Path>,
        P: AsRef<Path>,
    {
        let mut programs = Self::default();
        for file in folders
            .iter()
            .filter_map(|folder| fs::read_dir(folder).ok())
            .flat_map(|files| files.flatten())
        {
            let file = file.path();
            if file.extension().is_none_or(|e| e != "desktop") {
                continue;
            }
            // Flatpak and others put links here, so these are followed.
            let Some(entry) = fs::read_to_string(&file)
                .ok()
                .and_then(|text| DesktopEntry::parse(&text))
            else {
                continue;
            };
            let stem = file.file_stem().unwrap_or_default().to_string_lossy();
            let program = entry.program.clone();
            let at = find(&program, path);
            let found = at.as_ref().and_then(|(path, script)| {
                Some(Found {
                    path: path.to_str()?,
                    script: *script,
                })
            });
            if let Some(what) = what(entry) {
                programs.add(&stem, &program, found, &what);
            }
        }
        programs
    }

    /// Takes in what the file `stem.desktop` says of `program`. `found` is
    /// where that is, if anywhere.
    pub fn add(&mut self, stem: &str, program: &str, found: Option<Found>, what: &T) {
        if let Some(snap) = program.strip_prefix("/snap/bin/") {
            // `name.app` for the others that a Snap brings along.
            if !snap.contains('.') {
                self.put(format!("/snap/{snap}/"), what);
            }
            return;
        }
        // The files of Flatpaks are named after them. For others this key is
        // never looked for.
        self.put(format!("/app/{stem}/"), what);
        let Some(found) = found else { return };
        self.put(found.path.to_owned(), what);
        // `/opt/google/chrome/google-chrome` is a script that starts `chrome`
        // beside it.
        if let Some((folder, _)) = found.path.rsplit_once('/').filter(|_| found.script) {
            if !folder.is_empty() && !SHARED.contains(&folder) {
                self.put(format!("{folder}/"), what);
            }
        }
    }

    fn put(&mut self, key: String, what: &T) {
        self.by_key
            .entry(key)
            .and_modify(|known| {
                if known.as_ref() != Some(what) {
                    *known = None;
                }
            })
            .or_insert_with(|| Some(what.clone()));
    }

    /// What the entries say of the app at `path`.
    pub fn of(&self, path: &str) -> Option<&T> {
        let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
        let known = |key: &str| self.by_key.get(key).and_then(Option::as_ref);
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
    }
}

/// The file that `program` stands for, and whether it is a script.
fn find<P: AsRef<Path>>(program: &str, path: &[P]) -> Option<(PathBuf, bool)> {
    let path = if program.starts_with('/') {
        PathBuf::from(program)
    } else {
        path.iter()
            .map(|folder| folder.as_ref().join(program))
            .find(|path| path.is_file())?
    };
    let path = fs::canonicalize(path).ok()?;
    let mut start = [0; 2];
    let script = fs::File::open(&path)
        .and_then(|mut file| file.read_exact(&mut start))
        .is_ok_and(|()| &start == b"#!");
    Some((path, script))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn starts(exec: &str) -> Option<String> {
        DesktopEntry::parse(&format!(
            "[Desktop Entry]\nType=Application\nName=A\nExec={exec}\n"
        ))
        .map(|e| e.program)
    }

    #[test]
    fn an_ordinary_entry_is_read() {
        let text = "# a comment\n[Desktop Entry]\nVersion=1.0\nType=Application\n\
                    Name=Firefox\nName[de]=Feuerfuchs\nIcon=firefox\n\
                    Exec=/usr/lib/firefox/firefox %u\n\n\
                    [Desktop Action new-window]\nName=New Window\nExec=other\n";
        assert_eq!(
            DesktopEntry::parse(text),
            Some(DesktopEntry {
                name: "Firefox".into(),
                program: "/usr/lib/firefox/firefox".into(),
                icon: Some("firefox".into()),
            })
        );
    }

    #[test]
    fn what_is_not_a_program_is_left_out() {
        for text in [
            "",
            "Type=Application\nName=A\nExec=a",
            "[Desktop Entry]\nType=Link\nName=A\nExec=a",
            "[Desktop Entry]\nType=Application\nName=A",
            "[Desktop Entry]\nType=Application\nExec=a",
            "[Desktop Entry]\nType=Application\nName=\nExec=a",
            "[Desktop Entry]\nType=Application\nName=A\nExec=",
            "[Desktop Entry]\nType=Application\nName=A\nExec=a\nHidden=true",
        ] {
            assert_eq!(DesktopEntry::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn quotes_and_escapes_are_undone() {
        assert_eq!(
            starts(r#""/opt/My App/run" --x"#).as_deref(),
            Some("/opt/My App/run")
        );
        // A backslash is escaped once as a string and once in the quotes.
        assert_eq!(starts(r#""/opt/a\\\\b" x"#).as_deref(), Some(r"/opt/a\b"));
        assert_eq!(starts(r"/opt/a\sb").as_deref(), Some("/opt/a"));
        // Broken ones end somewhere and do not panic.
        assert_eq!(starts(r#""/opt/a"#).as_deref(), Some("/opt/a"));
        assert_eq!(starts(r#""a\"#).as_deref(), Some("a"));
    }

    #[test]
    fn the_program_behind_env_and_flatpak_is_found() {
        assert_eq!(
            starts("env GDK_BACKEND=x11 A=b /usr/bin/zoom %U").as_deref(),
            Some("/usr/bin/zoom")
        );
        assert_eq!(
            starts("/usr/bin/flatpak run --branch=stable --command=spotify com.spotify.Client")
                .as_deref(),
            Some("spotify")
        );
        assert_eq!(starts("flatpak run com.example.App"), None);
    }

    #[test]
    fn a_program_that_runs_others_is_not_named_after_one_of_them() {
        for exec in [
            "python3 /usr/share/tool/tool.py",
            "/usr/bin/python3.12 -m tool",
            "sh -c 'tool'",
            "java -jar /opt/tool.jar",
            "env A=b bash tool",
            "flatpak run --command=sh com.example.App",
        ] {
            assert_eq!(starts(exec), None, "{exec}");
        }
    }

    fn add(names: &mut Programs<String>, stem: &str, entry: &DesktopEntry, found: Option<Found>) {
        names.add(stem, &entry.program, found, &entry.name);
    }

    fn entry(name: &str, exec: &str) -> DesktopEntry {
        DesktopEntry::parse(&format!(
            "[Desktop Entry]\nType=Application\nName={name}\nExec={exec}\n"
        ))
        .unwrap()
    }

    #[test]
    fn programs_are_found_by_their_entries() {
        let mut names = Programs::default();
        let at = |path| {
            Some(Found {
                path,
                script: false,
            })
        };
        add(
            &mut names,
            "org.gnome.Epiphany",
            &entry("Web", "epiphany %U"),
            at("/usr/bin/epiphany"),
        );
        add(
            &mut names,
            "google-chrome",
            &entry("Google Chrome", "/usr/bin/google-chrome-stable %U"),
            Some(Found {
                path: "/opt/google/chrome/google-chrome",
                script: true,
            }),
        );
        add(
            &mut names,
            "firefox_firefox",
            &entry("Firefox", "/snap/bin/firefox %u"),
            None,
        );
        add(
            &mut names,
            "org.gimp.GIMP",
            &entry(
                "GIMP",
                "/usr/bin/flatpak run --command=gimp-3.0 org.gimp.GIMP",
            ),
            None,
        );
        for (path, name) in [
            ("/usr/bin/epiphany", Some("Web")),
            ("/opt/google/chrome/chrome", Some("Google Chrome")),
            (
                "/snap/firefox/current/usr/lib/firefox/firefox",
                Some("Firefox"),
            ),
            (
                "/var/lib/flatpak/app/org.gimp.GIMP/current/active/files/bin/gimp-3.0",
                Some("GIMP"),
            ),
            ("/usr/bin/python3.12", None),
            ("/usr/bin/curl", None),
        ] {
            assert_eq!(names.of(path).map(String::as_str), name, "{path}");
        }
    }

    #[test]
    fn a_name_that_entries_disagree_on_is_not_used() {
        let mut names = Programs::default();
        let office = Some(Found {
            path: "/usr/lib/libreoffice/program/soffice",
            script: true,
        });
        add(
            &mut names,
            "writer",
            &entry("LibreOffice Writer", "libreoffice --writer"),
            office,
        );
        add(
            &mut names,
            "calc",
            &entry("LibreOffice Calc", "libreoffice --calc"),
            office,
        );
        assert_eq!(names.of("/usr/lib/libreoffice/program/soffice.bin"), None);
        // A script in a shared folder names nothing else in it.
        let script = Some(Found {
            path: "/usr/bin/tool",
            script: true,
        });
        add(&mut names, "tool", &entry("Tool", "tool"), script);
        assert_eq!(names.of("/usr/bin/tool").map(String::as_str), Some("Tool"));
        assert_eq!(names.of("/usr/bin/other"), None);
    }

    #[test]
    fn entries_are_read_from_folders() {
        let folder = std::env::temp_dir().join(format!("sluice-entries-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let write = |name: &str, text: &str| fs::write(folder.join(name), text).unwrap();
        write(
            "org.example.Paint.desktop",
            "[Desktop Entry]\nType=Application\nName=Paint\nIcon=paint\nExec=paint\n",
        );
        write(
            "notes.txt",
            "[Desktop Entry]\nType=Application\nName=B\nIcon=b\nExec=b\n",
        );
        let missing = folder.join("missing");
        let icons = Programs::read(&[&missing, &folder], &[&folder], |entry| entry.icon);
        fs::remove_dir_all(&folder).unwrap();
        let of = |path| icons.of(path).map(String::as_str);
        assert_eq!(of("/x/app/org.example.Paint/bin/paint"), Some("paint"));
        assert_eq!(of("/x/app/notes/b"), None);
    }
}
