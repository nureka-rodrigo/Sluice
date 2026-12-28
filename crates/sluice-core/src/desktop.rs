//! Reading `.desktop` files, which is how Linux programs say what they are
//! called and which icon they have. The daemon takes names from them and the
//! GUI takes icons. Only text comes in here: finding the files is up to the
//! caller.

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
}
