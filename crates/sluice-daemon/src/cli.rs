//! The `sluiced` command line: run as a console program, or manage the
//! Windows service. Five fixed words, so no argument-parsing crate.

// Windows-only callers: the service commands and service mode.
#![cfg_attr(not(windows), allow(dead_code))]

use std::fmt;
use std::path::PathBuf;

/// The command finished.
pub const EXIT_OK: u8 = 0;
/// The command failed; the reason is on stderr.
pub const EXIT_FAILED: u8 = 1;
/// The arguments were not understood.
pub const EXIT_USAGE: u8 = 2;
/// The command needs administrator rights.
pub const EXIT_NEEDS_ADMIN: u8 = 3;

/// What this run of `sluiced` was asked to do.
#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    /// No arguments: run in this console until Ctrl+C.
    Console,
    /// Internal: run under the service manager.
    Service,
    Install {
        allow_any_path: bool,
    },
    Uninstall {
        purge_data: bool,
    },
    /// Copy the exe into Program Files if it is elsewhere, then install and
    /// start the service: the first-run path of the GUI's Set up button.
    Setup {
        allow_any_path: bool,
        /// Dev and test only: the destination folder, in place of Program
        /// Files. Needs `allow_any_path`.
        dir: Option<PathBuf>,
    },
    Start,
    Stop,
    Status {
        json: bool,
    },
}

/// The arguments were not understood. The text says what is accepted.
#[derive(Debug, PartialEq, Eq)]
pub struct UsageError(pub String);

impl fmt::Display for UsageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

const USAGE: &str = "usage: sluiced [install [--allow-any-path] | uninstall [--purge-data] | \
                     setup [--allow-any-path [--dir <path>]] | start | stop | status [--json]]\n\
                     With no arguments, runs in this console until Ctrl+C.";

fn usage(problem: &str) -> UsageError {
    UsageError(format!("{problem}\n{USAGE}"))
}

/// Read the arguments after the program name.
pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Command, UsageError> {
    let mut args = args.into_iter();
    let Some(word) = args.next() else {
        return Ok(Command::Console);
    };
    let rest: Vec<String> = args.collect();
    // Every flag a command takes, as a list; anything else is refused.
    let flag = |name: &str| -> Result<bool, UsageError> {
        match rest.as_slice() {
            [] => Ok(false),
            [one] if one == name => Ok(true),
            [other, ..] => Err(usage(&format!("unexpected argument: {other}"))),
        }
    };
    let none = || -> Result<(), UsageError> {
        match rest.first() {
            None => Ok(()),
            Some(other) => Err(usage(&format!("unexpected argument: {other}"))),
        }
    };
    match word.as_str() {
        "service" => none().map(|()| Command::Service),
        "install" => {
            flag("--allow-any-path").map(|allow_any_path| Command::Install { allow_any_path })
        }
        "uninstall" => flag("--purge-data").map(|purge_data| Command::Uninstall { purge_data }),
        "setup" => parse_setup(&rest),
        "start" => none().map(|()| Command::Start),
        "stop" => none().map(|()| Command::Stop),
        "status" => flag("--json").map(|json| Command::Status { json }),
        "--help" | "-h" | "help" => Err(usage("")),
        other => Err(usage(&format!("unknown command: {other}"))),
    }
}

/// `setup [--allow-any-path] [--dir <path>]`, the flags in either order and
/// each at most once. `--dir` only makes sense with `--allow-any-path`: a
/// destination of the caller's choosing skips the safe-location rule.
fn parse_setup(rest: &[String]) -> Result<Command, UsageError> {
    let mut allow_any_path = false;
    let mut dir = None;
    let mut rest = rest.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--allow-any-path" if !allow_any_path => allow_any_path = true,
            "--dir" if dir.is_none() => match rest.next() {
                Some(path) => dir = Some(PathBuf::from(path)),
                None => return Err(usage("--dir needs a folder")),
            },
            other => return Err(usage(&format!("unexpected argument: {other}"))),
        }
    }
    if dir.is_some() && !allow_any_path {
        return Err(usage("--dir needs --allow-any-path"));
    }
    Ok(Command::Setup {
        allow_any_path,
        dir,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| (*w).to_string()).collect()
    }

    #[test]
    fn no_arguments_is_console() {
        assert_eq!(parse(args(&[])), Ok(Command::Console));
    }

    #[test]
    fn service_word_is_service() {
        assert_eq!(parse(args(&["service"])), Ok(Command::Service));
    }

    #[test]
    fn install_flag() {
        assert_eq!(
            parse(args(&["install"])),
            Ok(Command::Install {
                allow_any_path: false
            })
        );
        assert_eq!(
            parse(args(&["install", "--allow-any-path"])),
            Ok(Command::Install {
                allow_any_path: true
            })
        );
    }

    #[test]
    fn uninstall_flag() {
        assert_eq!(
            parse(args(&["uninstall"])),
            Ok(Command::Uninstall { purge_data: false })
        );
        assert_eq!(
            parse(args(&["uninstall", "--purge-data"])),
            Ok(Command::Uninstall { purge_data: true })
        );
    }

    #[test]
    fn start_and_stop() {
        assert_eq!(parse(args(&["start"])), Ok(Command::Start));
        assert_eq!(parse(args(&["stop"])), Ok(Command::Stop));
    }

    #[test]
    fn status_json() {
        assert_eq!(
            parse(args(&["status"])),
            Ok(Command::Status { json: false })
        );
        assert_eq!(
            parse(args(&["status", "--json"])),
            Ok(Command::Status { json: true })
        );
    }

    #[test]
    fn setup_alone() {
        assert_eq!(
            parse(args(&["setup"])),
            Ok(Command::Setup {
                allow_any_path: false,
                dir: None
            })
        );
    }

    #[test]
    fn setup_with_allow_any_path() {
        assert_eq!(
            parse(args(&["setup", "--allow-any-path"])),
            Ok(Command::Setup {
                allow_any_path: true,
                dir: None
            })
        );
    }

    #[test]
    fn setup_with_dir_and_flag_in_either_order() {
        let want = Ok(Command::Setup {
            allow_any_path: true,
            dir: Some(std::path::PathBuf::from(r"C:\x")),
        });
        assert_eq!(
            parse(args(&["setup", "--allow-any-path", "--dir", r"C:\x"])),
            want
        );
        assert_eq!(
            parse(args(&["setup", "--dir", r"C:\x", "--allow-any-path"])),
            want
        );
    }

    #[test]
    fn setup_dir_without_allow_any_path_is_refused() {
        let err = parse(args(&["setup", "--dir", r"C:\x"])).unwrap_err();
        assert!(err.0.contains("--allow-any-path"), "{}", err.0);
    }

    #[test]
    fn setup_dir_needs_a_value() {
        assert!(parse(args(&["setup", "--allow-any-path", "--dir"])).is_err());
    }

    #[test]
    fn setup_repeated_flag_is_refused() {
        assert!(parse(args(&["setup", "--allow-any-path", "--allow-any-path"])).is_err());
        assert!(parse(args(&[
            "setup",
            "--allow-any-path",
            "--dir",
            "a",
            "--dir",
            "b"
        ]))
        .is_err());
    }

    #[test]
    fn unknown_word_is_usage_error() {
        assert!(parse(args(&["frobnicate"])).is_err());
    }

    #[test]
    fn unknown_flag_is_usage_error() {
        assert!(parse(args(&["start", "--now"])).is_err());
        assert!(parse(args(&["install", "--purge-data"])).is_err());
    }

    #[test]
    fn extra_argument_is_usage_error() {
        assert!(parse(args(&["stop", "now"])).is_err());
        assert!(parse(args(&["service", "--json"])).is_err());
    }

    #[test]
    fn help_is_usage_error_with_the_command_list() {
        for word in ["--help", "-h", "help"] {
            let err = parse(args(&[word])).unwrap_err();
            for command in ["install", "uninstall", "start", "stop", "status"] {
                assert!(err.0.contains(command), "{word}: {}", err.0);
            }
        }
    }
}
