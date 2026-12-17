//! Subscription to `sluiced`: forwards snapshots and the connection state
//! to the webview as events.

use std::future::Future;
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use sluice_ipc::client::{client_version, subscribe, ClientError};
use tauri::{AppHandle, Emitter, Manager, State};

/// How long to wait before reconnecting after any error.
const RETRY_DELAY: Duration = Duration::from_secs(2);

/// How long `subscribe` or one `next` may take before the service counts
/// as gone. The daemon sends a snapshot every second, so silence this long
/// means it is hung or the pipe is stuck.
const LIVENESS_TIMEOUT: Duration = Duration::from_secs(5);

/// `fut`, or `Disconnected` if it takes longer than `limit`. The future is
/// dropped on timeout; callers must not reuse what it borrowed (`next` is
/// not cancel-safe).
async fn within<T>(
    limit: Duration,
    fut: impl Future<Output = Result<T, ClientError>>,
) -> Result<T, ClientError> {
    tokio::time::timeout(limit, fut)
        .await
        .unwrap_or(Err(ClientError::Disconnected))
}

/// What the webview shows about the service.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum DaemonStatus {
    Connected,
    NotRunning,
    VersionMismatch {
        daemon_version: String,
        daemon_protocol: u32,
        client_version: String,
        client_protocol: u32,
    },
}

/// The status a failed connection attempt or a lost stream maps to.
/// `Untrusted` is shown as "not running" for now (ruling R16).
pub fn status_for(err: &ClientError) -> DaemonStatus {
    match err {
        ClientError::VersionMismatch {
            daemon_version,
            daemon_protocol,
        } => DaemonStatus::VersionMismatch {
            daemon_version: daemon_version.clone(),
            daemon_protocol: *daemon_protocol,
            client_version: client_version().to_string(),
            client_protocol: sluice_ipc::PROTOCOL_VERSION,
        },
        _ => DaemonStatus::NotRunning,
    }
}

/// The initial managed state; register it with `Builder::manage` so it
/// exists before any command can run.
pub fn initial_status() -> Mutex<DaemonStatus> {
    Mutex::new(DaemonStatus::NotRunning)
}

/// Record `status` and emit `"daemon-status"` if it changed.
fn set_status(app: &AppHandle, status: DaemonStatus) {
    let state = app.state::<Mutex<DaemonStatus>>();
    {
        let mut current = state.lock().unwrap_or_else(|e| e.into_inner());
        if *current == status {
            return;
        }
        *current = status.clone();
    }
    let _ = app.emit("daemon-status", status);
}

/// Subscribe to the daemon and forward what it sends, forever. The status
/// state (initially `NotRunning`) must already be managed: see
/// `initial_status`.
pub fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            let err = run_once(&app).await;
            set_status(&app, status_for(&err));
            tokio::time::sleep(RETRY_DELAY).await;
        }
    });
}

/// One connection: returns the error that ended it. Each call is bounded by
/// `LIVENESS_TIMEOUT`, so a silent service reads as disconnected. `next` is
/// not cancel-safe, so on any error (a timeout included) the whole
/// subscription is dropped and never reused.
async fn run_once(app: &AppHandle) -> ClientError {
    let mut sub = match within(LIVENESS_TIMEOUT, subscribe()).await {
        Ok(sub) => sub,
        Err(e) => return e,
    };
    set_status(app, DaemonStatus::Connected);
    loop {
        match within(LIVENESS_TIMEOUT, sub.next()).await {
            Ok(snapshot) => {
                let _ = app.emit("snapshot", snapshot);
            }
            Err(e) => return e,
        }
    }
}

/// The current status, for a window that mounts after the last event.
#[tauri::command]
pub fn daemon_status(state: State<'_, Mutex<DaemonStatus>>) -> DaemonStatus {
    state.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sluice_ipc::client::ClientError;

    #[test]
    fn status_for_maps_each_error() {
        let mismatch = ClientError::VersionMismatch {
            daemon_version: "0.2.0".into(),
            daemon_protocol: 2,
        };
        assert_eq!(
            status_for(&mismatch),
            DaemonStatus::VersionMismatch {
                daemon_version: "0.2.0".into(),
                daemon_protocol: 2,
                client_version: sluice_ipc::client::client_version().into(),
                client_protocol: sluice_ipc::PROTOCOL_VERSION,
            }
        );
        let others = [
            ClientError::NotRunning,
            ClientError::Untrusted, // R16: shown as "not running" for now
            ClientError::Rejected("no".into()),
            ClientError::Disconnected,
            ClientError::Frame(sluice_ipc::Error::TooLarge(1)),
        ];
        for e in &others {
            assert_eq!(status_for(e), DaemonStatus::NotRunning, "{e:?}");
        }
    }

    #[tokio::test]
    async fn silent_call_times_out_as_disconnected() {
        let never = std::future::pending::<Result<(), ClientError>>();
        let err = within(Duration::from_millis(20), never).await.unwrap_err();
        assert!(matches!(err, ClientError::Disconnected), "{err:?}");
        assert_eq!(status_for(&err), DaemonStatus::NotRunning);
    }

    #[tokio::test]
    async fn prompt_call_passes_through() {
        let ok = within(Duration::from_secs(5), async { Ok::<_, ClientError>(7) }).await;
        assert_eq!(ok.unwrap(), 7);
        let err = within(Duration::from_secs(5), async {
            Err::<(), _>(ClientError::NotRunning)
        })
        .await
        .unwrap_err();
        assert!(matches!(err, ClientError::NotRunning), "{err:?}");
    }

    #[test]
    fn liveness_timeout_is_five_seconds() {
        assert_eq!(LIVENESS_TIMEOUT, Duration::from_secs(5));
    }

    #[test]
    fn status_serialises_with_state_tag() {
        let s = DaemonStatus::VersionMismatch {
            daemon_version: "0.1.0".into(),
            daemon_protocol: 1,
            client_version: "0.1.0".into(),
            client_protocol: 2,
        };
        assert_eq!(
            serde_json::to_string(&s).unwrap(),
            r#"{"state":"version_mismatch","daemon_version":"0.1.0","daemon_protocol":1,"client_version":"0.1.0","client_protocol":2}"#
        );
        assert_eq!(
            serde_json::to_string(&DaemonStatus::Connected).unwrap(),
            r#"{"state":"connected"}"#
        );
        assert_eq!(
            serde_json::to_string(&DaemonStatus::NotRunning).unwrap(),
            r#"{"state":"not_running"}"#
        );
    }
}
