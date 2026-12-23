//! Limits for the webview: read them and change them. While changes need
//! admin approval, a change runs `sluiced limit ...` elevated, so the service
//! sees an administrator asking.

use std::path::PathBuf;

use serde::Deserialize;
use sluice_core::{
    limitable, profile_name_ok, AppId, Limit, Lockdown, Period, Quota, Schedule, MAX_CAP_BPS,
    MIN_CAP_BPS,
};
use sluice_ipc::{client, LimitsReply, Request};

use crate::elevate::{self, Elevated};

/// A change the webview asks for.
#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Change {
    Block {
        app: String,
    },
    Unblock {
        app: String,
    },
    /// `up_bps` is in bytes per second.
    Cap {
        app: String,
        up_bps: u64,
    },
    Uncap {
        app: String,
    },
    /// `None` is always.
    Schedule {
        app: String,
        schedule: Option<Schedule>,
    },
    /// `None` applies the limit from the start.
    Quota {
        app: String,
        quota: Option<Quota>,
    },
    /// All of an app's limit at once, so there is one question from Windows.
    Set {
        app: String,
        limit: Limit,
    },
    Lockdown {
        on: bool,
    },
    BlockNew {
        on: bool,
    },
    ProfileSave {
        name: String,
    },
    ProfileApply {
        name: String,
    },
    ProfileDelete {
        name: String,
    },
    /// Switch to it when the network of now is joined.
    ProfileHere {
        name: String,
    },
    ProfileAway {
        name: String,
    },
    Prompt {
        on: bool,
    },
}

fn period_word(period: Period) -> &'static str {
    match period {
        Period::Day => "day",
        Period::Month => "month",
    }
}

/// The words of `sluiced limit set` for a valid limit.
fn limit_words(limit: &Limit) -> String {
    if limit.is_none() {
        return "off".to_owned();
    }
    let words = [
        limit.blocked.then(|| "block".to_owned()),
        limit.up_bps.map(|rate| format!("cap {rate}")),
        limit
            .schedule
            .map(|s| format!("between {} {} {}", s.from, s.to, s.days)),
        limit
            .quota
            .map(|q| format!("after {} {}", q.bytes, period_word(q.period))),
    ];
    words.into_iter().flatten().collect::<Vec<_>>().join(" ")
}

/// The elevated command line for a change. An app path from the page goes in
/// only if it is one Sluice would limit: such a path has no quote or control
/// character and does not end in a backslash, so in quotes it stays one
/// argument. `None` otherwise.
fn arguments(change: &Change) -> Option<String> {
    let path = |verb: &str, app: &str| {
        limitable(&AppId(app.to_owned())).then(|| format!("limit {verb} \"{app}\""))
    };
    // A good name has no quote and no backslash, so in quotes it stays one
    // argument too.
    let profile = |verb: &str, name: &str| {
        profile_name_ok(name).then(|| format!("limit profile {verb} \"{name}\""))
    };
    match change {
        Change::ProfileSave { name } => profile("save", name),
        Change::ProfileApply { name } => profile("apply", name),
        Change::ProfileDelete { name } => profile("delete", name),
        Change::ProfileHere { name } => profile("here", name),
        Change::ProfileAway { name } => profile("away", name),
        Change::Block { app } => path("block", app),
        Change::Unblock { app } => path("unblock", app),
        Change::Cap { app, up_bps } => (MIN_CAP_BPS..=MAX_CAP_BPS)
            .contains(up_bps)
            .then(|| path("cap", app))
            .flatten()
            .map(|command| format!("{command} {up_bps}")),
        Change::Uncap { app } => path("uncap", app),
        Change::Schedule {
            app,
            schedule: None,
        } => path("schedule", app).map(|command| format!("{command} off")),
        Change::Schedule {
            app,
            schedule: Some(s),
        } => s
            .valid()
            .then(|| path("schedule", app))
            .flatten()
            .map(|command| format!("{command} {} {} {}", s.from, s.to, s.days)),
        Change::Quota { app, quota: None } => {
            path("quota", app).map(|command| format!("{command} off"))
        }
        Change::Quota {
            app,
            quota: Some(q),
        } => q
            .valid()
            .then(|| path("quota", app))
            .flatten()
            .map(|command| format!("{command} {} {}", q.bytes, period_word(q.period))),
        Change::Set { app, limit } => limit
            .valid()
            .then(|| path("set", app))
            .flatten()
            .map(|command| format!("{command} {}", limit_words(limit))),
        Change::Lockdown { on } => {
            Some(format!("limit lockdown {}", if *on { "on" } else { "off" }))
        }
        Change::BlockNew { on } => {
            Some(format!("limit new {}", if *on { "block" } else { "allow" }))
        }
        Change::Prompt { on } => Some(format!("limit prompt {}", if *on { "on" } else { "off" })),
    }
}

/// What to send over the pipe when the user switched the prompt off. `None`
/// for the setting itself, which always needs admin.
fn unelevated_request(change: &Change) -> Option<Request> {
    match change {
        Change::Block { app } => Some(Request::SetBlocked {
            app: AppId(app.clone()),
            blocked: true,
        }),
        Change::Unblock { app } => Some(Request::SetBlocked {
            app: AppId(app.clone()),
            blocked: false,
        }),
        Change::Cap { app, up_bps } => Some(Request::SetCap {
            app: AppId(app.clone()),
            up_bps: Some(*up_bps),
        }),
        Change::Uncap { app } => Some(Request::SetCap {
            app: AppId(app.clone()),
            up_bps: None,
        }),
        Change::Schedule { app, schedule } => Some(Request::SetSchedule {
            app: AppId(app.clone()),
            schedule: *schedule,
        }),
        Change::Quota { app, quota } => Some(Request::SetQuota {
            app: AppId(app.clone()),
            quota: *quota,
        }),
        Change::Set { app, limit } => Some(Request::SetLimit {
            app: AppId(app.clone()),
            limit: *limit,
        }),
        Change::Lockdown { on } => Some(Request::SetLockdown { on: *on }),
        Change::BlockNew { on } => Some(Request::SetBlockNew { on: *on }),
        Change::ProfileSave { name } => Some(Request::SaveProfile { name: name.clone() }),
        Change::ProfileApply { name } => Some(Request::ApplyProfile { name: name.clone() }),
        Change::ProfileDelete { name } => Some(Request::DeleteProfile { name: name.clone() }),
        Change::ProfileHere { name } => Some(Request::BindProfile {
            name: name.clone(),
            here: true,
        }),
        Change::ProfileAway { name } => Some(Request::BindProfile {
            name: name.clone(),
            here: false,
        }),
        Change::Prompt { .. } => None,
    }
}

/// The `sluiced.exe` to run elevated: the installed service's, or else the one
/// beside the app, as Set up does. A dev build takes its own first, because the
/// installed copy may be older than the daemon it talks to.
fn elevation_exe(
    dev_build: bool,
    registered: Option<PathBuf>,
    beside: Option<PathBuf>,
) -> Option<PathBuf> {
    match beside {
        Some(own) if dev_build && own.is_file() => Some(own),
        beside => registered.or(beside),
    }
}

/// Every limit, for the switches and the settings.
#[tauri::command]
pub async fn limits_list() -> Result<LimitsReply, String> {
    client::query_limits().await.map_err(|e| e.to_string())
}

/// What a lockdown of the installed service cuts off now. Read from Windows,
/// so it is known with the service stopped or gone.
#[tauri::command]
pub async fn lockdown_state() -> Result<Lockdown, String> {
    #[cfg(windows)]
    let read = || sluice_limit_win::lockdown_state().map_err(|e| e.to_string());
    #[cfg(not(windows))]
    let read = || Ok(Lockdown::Off);
    tauri::async_runtime::spawn_blocking(read)
        .await
        .map_err(|e| e.to_string())?
}

/// Make one change, with one UAC prompt while the service asks for approval.
#[tauri::command]
pub async fn limits_change(app: tauri::AppHandle, change: Change) -> Elevated {
    let Some(args) = arguments(&change) else {
        return Elevated::Failed { code: 2 };
    };
    if let Some(request) = unelevated_request(&change) {
        match client::query_limits().await {
            // Restoring the network works without the service: the elevated
            // command removes the rules itself.
            Err(_) if matches!(change, Change::Lockdown { on: false }) => {}
            // No prompt for a change that could not work anyway.
            Err(_) => return Elevated::Failed { code: 1 },
            Ok(reply) if !reply.prompt => {
                return match client::change_limits(&request).await {
                    Ok(()) => Elevated::Done,
                    Err(_) => Elevated::Failed { code: 1 },
                };
            }
            Ok(_) => {}
        }
    }
    let result = tauri::async_runtime::spawn_blocking(move || {
        let exe = std::env::current_exe().ok();
        let beside = exe.map(|exe| elevate::daemon_next_to(&exe));
        let registered = crate::service::registered_exe();
        match elevation_exe(cfg!(debug_assertions), registered, beside) {
            Some(exe) => elevate::run(&exe, &args, elevate::launch_elevated),
            None => Elevated::NoDaemonExe,
        }
    })
    .await
    .unwrap_or(Elevated::Failed { code: 0 });
    crate::popup::take_focus(&app);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_name_stays_one_argument() {
        let save = |name: &str| {
            arguments(&Change::ProfileSave {
                name: name.to_owned(),
            })
        };
        assert_eq!(
            save("Phone hotspot").unwrap(),
            r#"limit profile save "Phone hotspot""#
        );
        for bad in ["a\" b", r"a\", ""] {
            assert_eq!(save(bad), None);
        }
    }

    #[test]
    fn the_elevated_command_line_is_built_only_from_checked_values() {
        let block = |app: &str| arguments(&Change::Block { app: app.into() });
        assert_eq!(
            block(r"c:\program files\a b.exe").unwrap(),
            r#"limit block "c:\program files\a b.exe""#
        );
        for bad in [
            "c:\\a.exe\" prompt off \"",
            r"c:\dir\",
            "system",
            "c:\\a\r\n.exe",
        ] {
            assert_eq!(block(bad), None, "{bad:?}");
            assert_eq!(arguments(&Change::Unblock { app: bad.into() }), None);
        }
        assert_eq!(
            arguments(&Change::Unblock {
                app: r"c:\a.exe".into()
            })
            .unwrap(),
            r#"limit unblock "c:\a.exe""#
        );
        assert_eq!(
            arguments(&Change::Prompt { on: false }).unwrap(),
            "limit prompt off"
        );
        assert_eq!(
            arguments(&Change::Lockdown { on: true }).unwrap(),
            "limit lockdown on"
        );
        assert_eq!(
            arguments(&Change::BlockNew { on: true }).unwrap(),
            "limit new block"
        );
        assert_eq!(
            arguments(&Change::Prompt { on: true }).unwrap(),
            "limit prompt on"
        );
    }

    #[test]
    fn a_cap_reaches_the_command_line_only_in_range() {
        let cap = |app: &str, up_bps| {
            arguments(&Change::Cap {
                app: app.into(),
                up_bps,
            })
        };
        assert_eq!(
            cap(r"c:\a b.exe", 125_000).unwrap(),
            r#"limit cap "c:\a b.exe" 125000"#
        );
        for bad in [
            "c:\\a.exe\" prompt off \"",
            r"c:\dir\",
            "system",
            "c:\\a\r\n.exe",
        ] {
            assert_eq!(cap(bad, 125_000), None, "{bad:?}");
            assert_eq!(arguments(&Change::Uncap { app: bad.into() }), None);
        }
        for rate in [0, 7_999, 1_250_000_001, u64::MAX] {
            assert_eq!(cap(r"c:\a.exe", rate), None, "{rate}");
        }
        assert_eq!(
            arguments(&Change::Uncap {
                app: r"c:\a.exe".into()
            })
            .unwrap(),
            r#"limit uncap "c:\a.exe""#
        );
    }

    #[test]
    fn a_schedule_reaches_the_command_line_only_when_valid() {
        let of = |app: &str, schedule| {
            arguments(&Change::Schedule {
                app: app.into(),
                schedule,
            })
        };
        let night = Schedule {
            from: 1320,
            to: 360,
            days: 127,
        };
        assert_eq!(
            of(r"c:\a b.exe", Some(night)).unwrap(),
            r#"limit schedule "c:\a b.exe" 1320 360 127"#
        );
        assert_eq!(
            of(r"c:\a.exe", None).unwrap(),
            r#"limit schedule "c:\a.exe" off"#
        );
        assert_eq!(of("c:\\a.exe\" prompt off \"", None), None);
        let never = Schedule { days: 0, ..night };
        assert_eq!(of(r"c:\a.exe", Some(never)), None);
    }

    #[test]
    fn a_quota_reaches_the_command_line_only_when_valid() {
        let of = |quota| {
            arguments(&Change::Quota {
                app: r"c:\a b.exe".into(),
                quota,
            })
        };
        let quota = Quota {
            bytes: 5_000_000,
            period: Period::Day,
        };
        assert_eq!(
            of(Some(quota)).unwrap(),
            r#"limit quota "c:\a b.exe" 5000000 day"#
        );
        assert_eq!(of(None).unwrap(), r#"limit quota "c:\a b.exe" off"#);
        assert_eq!(of(Some(Quota { bytes: 1, ..quota })), None);
    }

    #[test]
    fn a_whole_limit_reaches_the_command_line_only_when_valid() {
        let of = |app: &str, limit| {
            arguments(&Change::Set {
                app: app.into(),
                limit,
            })
        };
        let all = Limit {
            blocked: true,
            up_bps: Some(125_000),
            schedule: Some(Schedule {
                from: 1320,
                to: 360,
                days: 127,
            }),
            quota: Some(Quota {
                bytes: 5_000_000,
                period: Period::Month,
            }),
        };
        assert_eq!(
            of(r"c:\a b.exe", all).unwrap(),
            r#"limit set "c:\a b.exe" block cap 125000 between 1320 360 127 after 5000000 month"#
        );
        let cap = Limit {
            up_bps: Some(8_000),
            ..Limit::default()
        };
        assert_eq!(
            of(r"c:\a.exe", cap).unwrap(),
            r#"limit set "c:\a.exe" cap 8000"#
        );
        // Times alone limit nothing.
        for none in [
            Limit::default(),
            Limit {
                blocked: false,
                up_bps: None,
                ..all
            },
        ] {
            assert_eq!(
                of(r"c:\a.exe", none).unwrap(),
                r#"limit set "c:\a.exe" off"#
            );
        }
        assert_eq!(of("c:\\a.exe\" prompt off \"", all), None);
        assert_eq!(
            of(
                r"c:\a.exe",
                Limit {
                    up_bps: Some(1),
                    ..all
                }
            ),
            None
        );
    }

    #[test]
    fn each_app_change_is_one_kind_of_request() {
        let app = || r"c:\a.exe".to_owned();
        let id = || AppId(app());
        let block = |blocked| Request::SetBlocked { app: id(), blocked };
        let cap = |up_bps| Request::SetCap { app: id(), up_bps };
        for (change, request) in [
            (Change::Block { app: app() }, block(true)),
            (Change::Unblock { app: app() }, block(false)),
            (
                Change::Cap {
                    app: app(),
                    up_bps: 125_000,
                },
                cap(Some(125_000)),
            ),
            (Change::Uncap { app: app() }, cap(None)),
        ] {
            assert_eq!(unelevated_request(&change), Some(request), "{change:?}");
        }
    }

    #[test]
    fn without_an_installed_service_the_daemon_beside_the_app_asks() {
        let installed = Some(PathBuf::from(r"C:\Program Files\Sluice\sluiced.exe"));
        let beside = Some(PathBuf::from(r"C:\none\sluiced.exe"));
        for dev in [false, true] {
            // Nothing built beside the app: the installed one serves both builds.
            assert_eq!(
                elevation_exe(dev, installed.clone(), beside.clone()),
                installed
            );
            assert_eq!(elevation_exe(dev, None, beside.clone()), beside);
            assert_eq!(elevation_exe(dev, None, None), None);
        }
    }

    #[test]
    fn only_a_dev_build_prefers_its_own_daemon_to_the_installed_one() {
        let installed = Some(PathBuf::from(r"C:\Program Files\Sluice\sluiced.exe"));
        // Any file that exists stands for the sluiced.exe cargo built.
        let beside = std::env::current_exe().ok();
        assert_eq!(
            elevation_exe(true, installed.clone(), beside.clone()),
            beside
        );
        // Never run a file in a user-writable folder elevated over an installed one.
        assert_eq!(elevation_exe(false, installed.clone(), beside), installed);
    }

    #[test]
    fn the_prompt_setting_is_never_sent_without_elevation() {
        assert_eq!(unelevated_request(&Change::Prompt { on: false }), None);
    }

    #[test]
    fn changes_parse_as_the_page_sends_them() {
        let parse = |s: &str| serde_json::from_str::<Change>(s);
        assert_eq!(
            parse(r#"{"kind":"block","app":"x"}"#).unwrap(),
            Change::Block { app: "x".into() }
        );
        assert_eq!(
            parse(r#"{"kind":"prompt","on":false}"#).unwrap(),
            Change::Prompt { on: false }
        );
        assert_eq!(
            parse(r#"{"kind":"cap","app":"x","up_bps":125000}"#).unwrap(),
            Change::Cap {
                app: "x".into(),
                up_bps: 125_000
            }
        );
        assert_eq!(
            parse(r#"{"kind":"uncap","app":"x"}"#).unwrap(),
            Change::Uncap { app: "x".into() }
        );
        let set = r#"{"kind":"set","app":"x","limit":{"blocked":true,"up_bps":null,
            "schedule":{"from":1320,"to":360,"days":127},"quota":null}}"#;
        let limit = Limit {
            blocked: true,
            schedule: Some(Schedule {
                from: 1320,
                to: 360,
                days: 127,
            }),
            ..Limit::default()
        };
        assert_eq!(
            parse(set).unwrap(),
            Change::Set {
                app: "x".into(),
                limit
            }
        );
        assert_eq!(
            unelevated_request(&parse(set).unwrap()),
            Some(Request::SetLimit {
                app: AppId("x".into()),
                limit
            })
        );
        assert!(parse(r#"{"kind":"cap","app":"x"}"#).is_err());
        assert!(parse(r#"{"kind":"cap","app":"x","up_bps":-1}"#).is_err());
    }
}
