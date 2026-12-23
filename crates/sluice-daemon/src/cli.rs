//! The `sluiced` command line: run as a console program, or manage the
//! Windows service. A few fixed words, so no argument-parsing crate.

// Windows-only callers: the service commands and service mode.
#![cfg_attr(not(windows), allow(dead_code))]

use std::fmt;
use std::path::PathBuf;

use sluice_core::{Limit, Period, Quota, Schedule, MAX_CAP_BPS, MIN_CAP_BPS};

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
    /// Change a limit through the running service: the app runs this elevated
    /// while limit changes need admin approval.
    Limit(LimitCommand),
}

/// A `sluiced limit` change.
#[derive(Debug, PartialEq, Eq)]
pub enum LimitCommand {
    /// Block the app at this executable path.
    Block(String),
    Unblock(String),
    /// Cap the app's upload at this many bytes per second.
    Cap(String, u64),
    Uncap(String),
    /// Set when the app's limit is in force, or `None` for always.
    Schedule(String, Option<Schedule>),
    /// Set how much the app uses before its limit applies, or `None`.
    Quota(String, Option<Quota>),
    /// Hold the app to exactly this, all in one change.
    Set(String, Limit),
    /// Cut every program off from the network, or restore it.
    Lockdown(bool),
    SaveProfile(String),
    ApplyProfile(String),
    DeleteProfile(String),
    /// Whether to switch to it on the network of now.
    BindProfile(String, bool),
    /// Block programs when they first go online, or stop.
    BlockNew(bool),
    /// Switch admin approval for limit changes on or off.
    Prompt(bool),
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
                     setup [--allow-any-path [--dir <path>]] | start | stop | status [--json] | \
                     limit block <path> | limit unblock <path> |\n\
                     limit cap <path> <bytes-per-second> | limit uncap <path> |\n\
                     limit schedule <path> off|<from-minute> <to-minute> <days>, |\n\
                     limit quota <path> off|<bytes> day|month |\n\
                     limit set <path> off|[block] [cap <bytes-per-second>]\n\
                     [between <from-minute> <to-minute> <days>] [after <bytes> day|month] |\n\
                     limit lockdown on|off | limit new block|allow | limit prompt on|off]\n\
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
        "limit" => parse_limit(&rest),
        "--help" | "-h" | "help" => Err(usage("")),
        other => Err(usage(&format!("unknown command: {other}"))),
    }
}

/// A cap in bytes per second, when it is one the service accepts.
fn cap_rate(text: &str) -> Option<u64> {
    let rate = text.parse().ok()?;
    (MIN_CAP_BPS..=MAX_CAP_BPS).contains(&rate).then_some(rate)
}

/// A schedule from its three numbers, when the service would accept it.
fn schedule(from: &str, to: &str, days: &str) -> Option<Schedule> {
    let schedule = Schedule {
        from: from.parse().ok()?,
        to: to.parse().ok()?,
        days: days.parse().ok()?,
    };
    schedule.valid().then_some(schedule)
}

/// A quota from its two words, when the service would accept it.
fn quota(bytes: &str, period: &str) -> Option<Quota> {
    let quota = Quota {
        bytes: bytes.parse().ok()?,
        period: match period {
            "day" => Period::Day,
            "month" => Period::Month,
            _ => return None,
        },
    };
    quota.valid().then_some(quota)
}

/// The words after `limit set <path>`: `off`, or a block, a cap or both, and
/// what they wait for. Each at most once.
fn whole_limit(words: &[&str]) -> Option<Limit> {
    if words == ["off"] {
        return Some(Limit::default());
    }
    let mut limit = Limit::default();
    let mut rest = words;
    while !rest.is_empty() {
        rest = match rest {
            ["block", rest @ ..] if !limit.blocked => {
                limit.blocked = true;
                rest
            }
            ["cap", rate, rest @ ..] if limit.up_bps.is_none() => {
                limit.up_bps = Some(cap_rate(rate)?);
                rest
            }
            ["between", from, to, days, rest @ ..] if limit.schedule.is_none() => {
                limit.schedule = Some(schedule(from, to, days)?);
                rest
            }
            ["after", bytes, period, rest @ ..] if limit.quota.is_none() => {
                limit.quota = Some(quota(bytes, period)?);
                rest
            }
            _ => return None,
        };
    }
    (!limit.is_none()).then_some(limit)
}

/// `limit block|unblock|uncap <path>`, `limit cap <path> <bytes-per-second>`
/// or `limit prompt on|off`.
fn parse_limit(rest: &[String]) -> Result<Command, UsageError> {
    let words: Vec<&str> = rest.iter().map(String::as_str).collect();
    let limit = match words.as_slice() {
        ["block", path] => LimitCommand::Block((*path).to_owned()),
        ["unblock", path] => LimitCommand::Unblock((*path).to_owned()),
        ["cap", path, rate] if cap_rate(rate).is_some() => {
            LimitCommand::Cap((*path).to_owned(), cap_rate(rate).unwrap_or_default())
        }
        ["uncap", path] => LimitCommand::Uncap((*path).to_owned()),
        ["schedule", path, "off"] => LimitCommand::Schedule((*path).to_owned(), None),
        ["schedule", path, from, to, days] if schedule(from, to, days).is_some() => {
            LimitCommand::Schedule((*path).to_owned(), schedule(from, to, days))
        }
        ["quota", path, "off"] => LimitCommand::Quota((*path).to_owned(), None),
        ["quota", path, bytes, period] if quota(bytes, period).is_some() => {
            LimitCommand::Quota((*path).to_owned(), quota(bytes, period))
        }
        ["set", path, limit @ ..] if whole_limit(limit).is_some() => {
            LimitCommand::Set((*path).to_owned(), whole_limit(limit).unwrap_or_default())
        }
        ["lockdown", "on"] => LimitCommand::Lockdown(true),
        ["lockdown", "off"] => LimitCommand::Lockdown(false),
        ["profile", "save", name] => LimitCommand::SaveProfile((*name).to_owned()),
        ["profile", "apply", name] => LimitCommand::ApplyProfile((*name).to_owned()),
        ["profile", "delete", name] => LimitCommand::DeleteProfile((*name).to_owned()),
        ["profile", "here", name] => LimitCommand::BindProfile((*name).to_owned(), true),
        ["profile", "away", name] => LimitCommand::BindProfile((*name).to_owned(), false),
        ["new", "block"] => LimitCommand::BlockNew(true),
        ["new", "allow"] => LimitCommand::BlockNew(false),
        ["prompt", "on"] => LimitCommand::Prompt(true),
        ["prompt", "off"] => LimitCommand::Prompt(false),
        _ => {
            return Err(usage(
                "use limit block <path>, limit unblock <path>, \
                 limit cap <path> <bytes-per-second>, limit uncap <path>, \
                 limit profile save|apply|delete|here|away <name>, \
                 limit schedule <path> off|<from-minute> <to-minute> <days> \
                 limit quota <path> off|<bytes> day|month, \
                 limit set <path> off|[block] [cap <bytes-per-second>] \
                 [between <from-minute> <to-minute> <days>] [after <bytes> day|month] \
                 or limit prompt on|off",
            ))
        }
    };
    Ok(Command::Limit(limit))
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
    fn limit_forms() {
        let path = r"C:\Program Files\A B\a.exe";
        let limit = |words: &[&str]| parse(args(words));
        assert_eq!(
            limit(&["limit", "block", path]),
            Ok(Command::Limit(LimitCommand::Block(path.into())))
        );
        assert_eq!(
            limit(&["limit", "unblock", path]),
            Ok(Command::Limit(LimitCommand::Unblock(path.into())))
        );
        assert_eq!(
            limit(&["limit", "cap", path, "125000"]),
            Ok(Command::Limit(LimitCommand::Cap(path.into(), 125_000)))
        );
        assert_eq!(
            limit(&["limit", "uncap", path]),
            Ok(Command::Limit(LimitCommand::Uncap(path.into())))
        );
        assert_eq!(
            limit(&["limit", "prompt", "on"]),
            Ok(Command::Limit(LimitCommand::Prompt(true)))
        );
        assert_eq!(
            limit(&["limit", "prompt", "off"]),
            Ok(Command::Limit(LimitCommand::Prompt(false)))
        );
    }

    #[test]
    fn a_quota_is_read_only_when_it_makes_sense() {
        let path = r"c:\a.exe";
        let of = |words: &[&str]| parse(words.iter().map(|w| (*w).to_owned()));
        assert_eq!(
            of(&["limit", "quota", path, "5000000000", "month"]),
            Ok(Command::Limit(LimitCommand::Quota(
                path.into(),
                Some(Quota {
                    bytes: 5_000_000_000,
                    period: Period::Month
                })
            )))
        );
        assert_eq!(
            of(&["limit", "quota", path, "off"]),
            Ok(Command::Limit(LimitCommand::Quota(path.into(), None)))
        );
        for bad in [["1", "day"], ["5000000", "year"], ["x", "day"]] {
            assert!(of(&["limit", "quota", path, bad[0], bad[1]]).is_err());
        }
    }

    #[test]
    fn a_schedule_is_read_only_when_it_makes_sense() {
        let path = r"c:\a.exe";
        let of = |words: &[&str]| parse(words.iter().map(|w| (*w).to_owned()));
        assert_eq!(
            of(&["limit", "schedule", path, "1320", "360", "127"]),
            Ok(Command::Limit(LimitCommand::Schedule(
                path.into(),
                Some(Schedule {
                    from: 1320,
                    to: 360,
                    days: 127
                })
            )))
        );
        assert_eq!(
            of(&["limit", "schedule", path, "off"]),
            Ok(Command::Limit(LimitCommand::Schedule(path.into(), None)))
        );
        for bad in [["60", "60", "1"], ["0", "60", "0"], ["x", "60", "1"]] {
            assert!(of(&["limit", "schedule", path, bad[0], bad[1], bad[2]]).is_err());
        }
    }

    #[test]
    fn a_whole_limit_is_read_word_by_word() {
        let path = r"C:\Program Files\A B\a.exe";
        let of = |rest: &str| {
            let words = ["limit", "set", path];
            parse(
                args(&words)
                    .into_iter()
                    .chain(rest.split_whitespace().map(str::to_owned)),
            )
        };
        let set = |limit| Ok(Command::Limit(LimitCommand::Set(path.into(), limit)));
        assert_eq!(
            of("block cap 125000 between 1320 360 127 after 5000000 month"),
            set(Limit {
                blocked: true,
                up_bps: Some(125_000),
                schedule: Some(Schedule {
                    from: 1320,
                    to: 360,
                    days: 127
                }),
                quota: Some(Quota {
                    bytes: 5_000_000,
                    period: Period::Month
                }),
            })
        );
        assert_eq!(
            of("cap 8000"),
            set(Limit {
                up_bps: Some(8_000),
                ..Limit::default()
            })
        );
        assert_eq!(of("off"), set(Limit::default()));
        for bad in [
            "",
            "off block",
            "block off",
            "block block",
            "cap",
            "cap 1",
            "cap 8000 cap 9000",
            "between 1320 360 127",
            "after 5000000 day",
            "block between 60 60 1",
            "block between 1320 360",
            "block after 1 day",
            "block after 5000000 year",
            "block maybe",
        ] {
            assert!(of(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_bad_limit_form_is_a_usage_error() {
        for words in [
            &["limit"][..],
            &["limit", "block"],
            &["limit", "block", "a", "b"],
            &["limit", "prompt", "maybe"],
            &["limit", "cap", "a"],
            &["limit", "cap", "a", "-1"],
            &["limit", "cap", "a", "1e6"],
            &["limit", "cap", "a", "7999"],
            &["limit", "cap", "a", "1250000001"],
        ] {
            let err = parse(args(words)).unwrap_err();
            assert!(err.0.contains("limit block <path>"), "{words:?}: {}", err.0);
        }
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
