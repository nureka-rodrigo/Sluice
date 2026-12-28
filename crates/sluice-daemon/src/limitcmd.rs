//! `sluiced limit`: asks the running service to change a limit.

use anyhow::{Context, Result};
use sluice_core::AppId;
use sluice_ipc::{client, Request};

use crate::cli::LimitCommand;
use crate::datadir;
use crate::limits::firewall_group;

/// A path the way the capture names apps.
fn spelled(path: &str) -> String {
    #[cfg(windows)]
    return sluice_capture_win::process::normalise_path(path);
    #[cfg(target_os = "linux")]
    return sluice_capture_linux::programs::app_path(path);
}

/// The request for a `sluiced limit` command. The path is spelled the way
/// capture names apps, so the block meets the app the user sees.
fn limit_request(limit: LimitCommand) -> Request {
    match limit {
        LimitCommand::Block(path) => Request::SetBlocked {
            app: AppId(spelled(&path)),
            blocked: true,
        },
        LimitCommand::Unblock(path) => Request::SetBlocked {
            app: AppId(spelled(&path)),
            blocked: false,
        },
        LimitCommand::Cap(path, rate) => Request::SetCap {
            app: AppId(spelled(&path)),
            up_bps: Some(rate),
        },
        LimitCommand::Uncap(path) => Request::SetCap {
            app: AppId(spelled(&path)),
            up_bps: None,
        },
        LimitCommand::Schedule(path, schedule) => Request::SetSchedule {
            app: AppId(spelled(&path)),
            schedule,
        },
        LimitCommand::Quota(path, quota) => Request::SetQuota {
            app: AppId(spelled(&path)),
            quota,
        },
        LimitCommand::Set(path, limit) => Request::SetLimit {
            app: AppId(spelled(&path)),
            limit,
        },
        LimitCommand::Lockdown(on) => Request::SetLockdown { on },
        LimitCommand::SaveProfile(name) => Request::SaveProfile { name },
        LimitCommand::ApplyProfile(name) => Request::ApplyProfile { name },
        LimitCommand::DeleteProfile(name) => Request::DeleteProfile { name },
        LimitCommand::BindProfile(name, here) => Request::BindProfile { name, here },
        LimitCommand::BlockNew(on) => Request::SetBlockNew { on },
        LimitCommand::Prompt(on) => Request::SetLimitPrompt { on },
    }
}

/// Ask the running service to change a limit. It checks the caller itself.
pub fn run(limit: LimitCommand) -> Result<()> {
    let lifts = limit == LimitCommand::Lockdown(false);
    match ask_service(limit) {
        // Restoring the network must not depend on a service that is stopped
        // or cannot read its list.
        Err(e) if lifts => {
            eprintln!("sluiced: warning: {e:#}");
            lift_lockdown(firewall_group(datadir::is_default()))?;
            println!("The network is restored.");
            Ok(())
        }
        other => other,
    }
}

/// Lift a lockdown without the service. Removing the rules needs an
/// administrator, like any other limit.
pub fn lift_lockdown(group: &str) -> Result<()> {
    // The choice first, so a service that is starting does not cut again.
    let db = datadir::data_dir().join("history.db");
    if db.is_file() {
        if let Err(e) = sluice_store::Store::open(&db).and_then(|s| s.set_lockdown(false)) {
            eprintln!("sluiced: warning: could not clear the lockdown setting: {e}");
        }
    }
    #[cfg(windows)]
    return sluice_core::Limiter::set_lockdown(
        &mut sluice_limit_win::WindowsLimiter::with_group(group),
        false,
    )
    .context("could not remove the lockdown rules from Windows Firewall");
    #[cfg(target_os = "linux")]
    return sluice_limit_linux::lift_lockdown(group).context("could not lift the lockdown");
}

fn ask_service(limit: LimitCommand) -> Result<()> {
    let request = limit_request(limit);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("could not start the runtime")?;
    runtime
        .block_on(client::change_limits(&request))
        .map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn a_limit_command_names_the_app_as_the_service_knows_it() {
        let app = AppId(r"c:\program files\a\b.exe".into());
        let typed = r"C:/Program Files/A/B.exe".to_owned();
        assert_eq!(
            limit_request(LimitCommand::Block(typed.clone())),
            Request::SetBlocked {
                app: app.clone(),
                blocked: true,
            }
        );
        assert_eq!(
            limit_request(LimitCommand::Unblock(typed.clone())),
            Request::SetBlocked {
                app: app.clone(),
                blocked: false,
            }
        );
        assert_eq!(
            limit_request(LimitCommand::Cap(typed.clone(), 125_000)),
            Request::SetCap {
                app: app.clone(),
                up_bps: Some(125_000),
            }
        );
        assert_eq!(
            limit_request(LimitCommand::Uncap(typed)),
            Request::SetCap { app, up_bps: None }
        );
        assert_eq!(
            limit_request(LimitCommand::Prompt(false)),
            Request::SetLimitPrompt { on: false }
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_path_is_sent_as_typed_apart_from_the_revision_of_a_snap() {
        for (typed, app) in [
            ("/opt/Discord/Discord", "/opt/Discord/Discord"),
            ("/snap/x/12/bin/x", "/snap/x/current/bin/x"),
        ] {
            assert_eq!(
                limit_request(LimitCommand::Uncap(typed.into())),
                Request::SetCap {
                    app: AppId(app.into()),
                    up_bps: None,
                }
            );
        }
    }
}
