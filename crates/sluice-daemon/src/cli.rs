//! The `sluiced` command line: run as a console program, or manage the
//! Windows service. Five fixed words, so no argument-parsing crate.

use std::fmt;

/// The command finished.
#[allow(dead_code)] // used by the service commands (Task 6)
pub const EXIT_OK: u8 = 0;
/// The command failed; the reason is on stderr.
pub const EXIT_FAILED: u8 = 1;
/// The arguments were not understood.
pub const EXIT_USAGE: u8 = 2;
/// The command needs administrator rights.
#[allow(dead_code)] // used by the service commands (Task 6)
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
                     start | stop | status [--json]]\n\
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
        "start" => none().map(|()| Command::Start),
        "stop" => none().map(|()| Command::Stop),
        "status" => flag("--json").map(|json| Command::Status { json }),
        "--help" | "-h" | "help" => Err(usage("")),
        other => Err(usage(&format!("unknown command: {other}"))),
    }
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
