//! Limits for the webview: read them and change them. While changes need
//! admin approval, a change runs `sluiced limit ...` elevated, so the service
//! sees an administrator asking.

use std::path::PathBuf;

use serde::Deserialize;
use sluice_core::{limitable, AppId, LimitRule};
use sluice_ipc::{client, LimitsReply, Request};

use crate::elevate::{self, Elevated};

/// A change the webview asks for.
#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Change {
    Block { app: String },
    Unblock { app: String },
    Prompt { on: bool },
}

/// The elevated command line for a change. An app path from the page goes in
/// only if it is one Sluice would limit: such a path has no quote or control
/// character and does not end in a backslash, so in quotes it stays one
/// argument. `None` otherwise.
fn arguments(change: &Change) -> Option<String> {
    let path = |verb: &str, app: &str| {
        limitable(&AppId(app.to_owned())).then(|| format!("limit {verb} \"{app}\""))
    };
    match change {
        Change::Block { app } => path("block", app),
        Change::Unblock { app } => path("unblock", app),
        Change::Prompt { on } => Some(format!("limit prompt {}", if *on { "on" } else { "off" })),
    }
}

/// What to send over the pipe when the user switched the prompt off. `None`
/// for the setting itself, which always needs admin.
fn unelevated_request(change: &Change) -> Option<Request> {
    match change {
        Change::Block { app } => Some(Request::SetLimit {
            rule: LimitRule {
                app: AppId(app.clone()),
                up_bps: None,
                down_bps: None,
                blocked: true,
            },
        }),
        Change::Unblock { app } => Some(Request::RemoveLimit {
            app: AppId(app.clone()),
        }),
        Change::Prompt { .. } => None,
    }
}

/// The `sluiced.exe` to run elevated: the installed service's, or else the one
/// beside the app, as Set up does. The second case is a daemon run by hand
/// (`pnpm dev:live`), where no service is registered.
fn elevation_exe(registered: Option<PathBuf>, app_exe: Option<PathBuf>) -> Option<PathBuf> {
    registered.or_else(|| app_exe.map(|app| elevate::daemon_next_to(&app)))
}

/// Every limit, for the switches and the settings.
#[tauri::command]
pub async fn limits_list() -> Result<LimitsReply, String> {
    client::query_limits().await.map_err(|e| e.to_string())
}

/// Make one change, with one UAC prompt while the service asks for approval.
#[tauri::command]
pub async fn limits_change(change: Change) -> Elevated {
    let Some(args) = arguments(&change) else {
        return Elevated::Failed { code: 2 };
    };
    if let Some(request) = unelevated_request(&change) {
        match client::query_limits().await {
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
    tauri::async_runtime::spawn_blocking(move || {
        let app = std::env::current_exe().ok();
        match elevation_exe(crate::service::registered_exe(), app) {
            Some(exe) => elevate::run(&exe, &args, elevate::launch_elevated),
            None => Elevated::NoDaemonExe,
        }
    })
    .await
    .unwrap_or(Elevated::Failed { code: 0 })
}

#[cfg(test)]
mod tests {
    use super::*;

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
            arguments(&Change::Prompt { on: true }).unwrap(),
            "limit prompt on"
        );
    }

    #[test]
    fn without_an_installed_service_the_daemon_beside_the_app_asks() {
        let installed = Some(PathBuf::from(r"C:\Program Files\Sluice\sluiced.exe"));
        let app = Some(PathBuf::from(r"C:\dev\target\debug\sluice-app.exe"));
        assert_eq!(elevation_exe(installed.clone(), app.clone()), installed);
        assert_eq!(
            elevation_exe(None, app),
            Some(PathBuf::from(r"C:\dev\target\debug\sluiced.exe"))
        );
        assert_eq!(elevation_exe(None, None), None);
    }

    #[test]
    fn the_prompt_setting_is_never_sent_without_elevation() {
        assert_eq!(unelevated_request(&Change::Prompt { on: false }), None);
        assert_eq!(
            unelevated_request(&Change::Unblock {
                app: r"c:\a.exe".into()
            }),
            Some(Request::RemoveLimit {
                app: AppId(r"c:\a.exe".into())
            })
        );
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
        assert!(parse(r#"{"kind":"cap","app":"x"}"#).is_err());
    }
}
