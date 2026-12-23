//! Subscription to `sluiced`: forwards snapshots and the connection state
//! to the webview as events.

use std::future::Future;
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use sluice_ipc::client::{
    client_version, query_alerts, query_history, query_recent, query_traffic, subscribe,
    subscribe_connections, ClientError, ConnectionStream,
};
use sluice_ipc::{
    AlertsReply, ConnectionsFrame, HistoryQuery, HistoryReply, RecentReply, TrafficQuery,
    TrafficReply,
};
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::io::AsyncRead;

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
    crate::tray::on_status(app, &status);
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
                crate::tray::on_snapshot(app, &snapshot);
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

/// How long to wait before the connection stream reconnects. The snapshot
/// bridge's `RETRY_DELAY` is longer; here the screen is open and waiting.
const CONNECTIONS_RETRY_DELAY: Duration = Duration::from_secs(1);

/// The running connection-stream task, if any. Managed state: register
/// `ConnectionsTask::default()` with `Builder::manage`.
///
/// The stream runs only while the Connections screen is open, so each
/// subscriber holds one of the daemon's client slots only then. Aborting
/// the task drops the pipe, which frees the slot.
#[derive(Default)]
pub struct ConnectionsTask(Mutex<Option<JoinHandle<()>>>);

impl ConnectionsTask {
    /// Spawn `task` unless one is already running; then `task` is dropped
    /// unpolled.
    fn start(&self, task: impl Future<Output = ()> + Send + 'static) {
        let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if slot.as_ref().is_some_and(|h| !h.inner().is_finished()) {
            return;
        }
        *slot = Some(tauri::async_runtime::spawn(task));
    }

    /// Abort the task, if any. Safe to call when none is running.
    pub(crate) fn stop(&self) {
        if let Some(handle) = self.0.lock().unwrap_or_else(|e| e.into_inner()).take() {
            handle.abort();
        }
    }

    #[cfg(test)]
    fn is_running(&self) -> bool {
        let slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        slot.as_ref().is_some_and(|h| !h.inner().is_finished())
    }
}

/// Run `session` again, after `delay`, each time it returns, forever. The
/// caller stops it by aborting the task. A session that ends at once (the
/// service is not running) therefore retries once per `delay`, never in a
/// busy loop.
async fn reconnecting<F, Fut>(delay: Duration, mut session: F)
where
    F: FnMut() -> Fut,
    Fut: Future<Output = ClientError>,
{
    loop {
        let _ = session().await;
        tokio::time::sleep(delay).await;
    }
}

/// Hand each frame from `stream` to `emit` until the stream fails, and
/// return that error. Each `next` is bounded by `LIVENESS_TIMEOUT`; `next`
/// is not cancel-safe, so a timeout ends the stream for good.
async fn forward_frames<S>(
    mut stream: ConnectionStream<S>,
    emit: impl Fn(ConnectionsFrame),
) -> ClientError
where
    S: AsyncRead + Unpin,
{
    loop {
        match within(LIVENESS_TIMEOUT, stream.next()).await {
            Ok(frame) => emit(frame),
            Err(e) => return e,
        }
    }
}

/// One connection to the daemon's connection stream, emitting each frame
/// as the `"connections"` event. Returns the error that ended it.
async fn connections_session(app: &AppHandle) -> ClientError {
    match within(LIVENESS_TIMEOUT, subscribe_connections()).await {
        Ok(stream) => {
            forward_frames(stream, |frame| {
                let _ = app.emit("connections", frame);
            })
            .await
        }
        Err(e) => e,
    }
}

/// Start streaming connection rows to the webview as `"connections"`
/// events. Does nothing if already streaming.
#[tauri::command]
pub fn connections_start(app: AppHandle, task: State<'_, ConnectionsTask>) {
    task.start(async move {
        reconnecting(CONNECTIONS_RETRY_DELAY, || connections_session(&app)).await;
    });
}

/// Stop the connection stream and close its pipe.
#[tauri::command]
pub fn connections_stop(task: State<'_, ConnectionsTask>) {
    task.stop();
}

/// How long one history query may take. Reading a month from disk is fast;
/// this only catches a hung service.
const HISTORY_TIMEOUT: Duration = Duration::from_secs(10);

/// Ask the service for usage history. The error is text for the screen to
/// show; the screen decides how.
#[tauri::command]
pub async fn history_query(query: HistoryQuery) -> Result<HistoryReply, String> {
    within(HISTORY_TIMEOUT, query_history(&query))
        .await
        .map_err(|e| e.to_string())
}

/// Ask the service for traffic analytics (buckets, apps, hosts, traffic
/// types, WAN/LAN). Same timeout and error handling as [`history_query`].
#[tauri::command]
pub async fn traffic_query(query: TrafficQuery) -> Result<TrafficReply, String> {
    within(HISTORY_TIMEOUT, query_traffic(&query))
        .await
        .map_err(|e| e.to_string())
}

/// The alerts numbered above `after`.
pub async fn alerts_query(after: i64) -> Result<AlertsReply, String> {
    within(HISTORY_TIMEOUT, query_alerts(after))
        .await
        .map_err(|e| e.to_string())
}

/// Ask the service for the last few minutes of total traffic in five-second
/// buckets, with each app's rates if `rates`. Same timeout and error handling
/// as [`history_query`].
#[tauri::command]
pub async fn recent_query(rates: bool) -> Result<RecentReply, String> {
    within(HISTORY_TIMEOUT, query_recent(rates))
        .await
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sluice_ipc::client::{subscribe_connections_over, ClientError};
    use sluice_ipc::{read_frame, write_frame, Request, Response, PROTOCOL_VERSION};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use tokio::io::{duplex, AsyncReadExt, DuplexStream};
    use tokio::sync::{mpsc, oneshot};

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

    fn frame(unix_ms: u64) -> ConnectionsFrame {
        ConnectionsFrame {
            unix_ms,
            rows: Vec::new(),
            omitted: 0,
            untracked: 0,
        }
    }

    /// Play the daemon's side of a connection-stream subscription on
    /// `server`, then send `frames`. Returns `server` for the caller to hold
    /// or drop.
    async fn serve(mut server: DuplexStream, frames: &[ConnectionsFrame]) -> DuplexStream {
        let _: Request = read_frame(&mut server).await.unwrap();
        let hello = Response::Hello {
            protocol: PROTOCOL_VERSION,
            daemon_version: "9.9.9".into(),
        };
        write_frame(&mut server, &hello).await.unwrap();
        let sub: Request = read_frame(&mut server).await.unwrap();
        assert_eq!(sub, Request::SubscribeConnections);
        for f in frames {
            let msg = Response::Connections { frame: f.clone() };
            write_frame(&mut server, &msg).await.unwrap();
        }
        server
    }

    async fn eventually(what: &str, mut done: impl FnMut() -> bool) {
        for _ in 0..200 {
            if done() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("timed out waiting for {what}");
    }

    #[tokio::test]
    async fn connections_task_start_stop_idempotent() {
        let task = ConnectionsTask::default();
        let started = Arc::new(AtomicUsize::new(0));
        let (dropped_tx, dropped_rx) = oneshot::channel::<()>();
        let dropped_tx = Arc::new(Mutex::new(Some(dropped_tx)));

        struct OnDrop(Arc<Mutex<Option<oneshot::Sender<()>>>>);
        impl Drop for OnDrop {
            fn drop(&mut self) {
                if let Some(tx) = self.0.lock().unwrap().take() {
                    let _ = tx.send(());
                }
            }
        }

        assert!(!task.is_running());
        task.stop(); // stopping when idle is harmless
        for _ in 0..2 {
            let started = started.clone();
            let guard = OnDrop(dropped_tx.clone());
            task.start(async move {
                let _guard = guard;
                started.fetch_add(1, Ordering::SeqCst);
                std::future::pending::<()>().await;
            });
        }
        eventually("the task to start", || started.load(Ordering::SeqCst) > 0).await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(
            started.load(Ordering::SeqCst),
            1,
            "second start made a task"
        );
        assert!(task.is_running());

        task.stop();
        assert!(!task.is_running());
        tokio::time::timeout(Duration::from_secs(5), dropped_rx)
            .await
            .expect("stop did not end the task")
            .unwrap();

        // It can be started again after a stop.
        let again = Arc::new(AtomicUsize::new(0));
        let a = again.clone();
        task.start(async move {
            a.fetch_add(1, Ordering::SeqCst);
            std::future::pending::<()>().await;
        });
        eventually("the restarted task", || again.load(Ordering::SeqCst) == 1).await;
        task.stop();
    }

    #[tokio::test]
    async fn connections_stream_reconnects() {
        let attempts = Arc::new(AtomicUsize::new(0));
        let (tx, mut rx) = mpsc::unbounded_channel();
        let counter = attempts.clone();
        let run = tokio::spawn(reconnecting(Duration::from_millis(10), move || {
            let n = counter.fetch_add(1, Ordering::SeqCst);
            let tx = tx.clone();
            async move {
                if n == 0 {
                    // The service is not running on the first try.
                    return ClientError::NotRunning;
                }
                let (client, server) = duplex(4096);
                tokio::spawn(async move { drop(serve(server, &[frame(1), frame(2)]).await) });
                let stream = subscribe_connections_over(client).await.unwrap();
                forward_frames(stream, move |f| {
                    let _ = tx.send(f.unix_ms);
                })
                .await
            }
        }));

        let got = tokio::time::timeout(Duration::from_secs(5), async {
            (rx.recv().await.unwrap(), rx.recv().await.unwrap())
        })
        .await
        .expect("no frames after the retry");
        assert_eq!(got, (1, 2));
        // The daemon dropped the stream after two frames: it reconnects.
        let next = tokio::time::timeout(Duration::from_secs(5), rx.recv())
            .await
            .expect("no second reconnect")
            .unwrap();
        assert_eq!(next, 1);
        assert!(attempts.load(Ordering::SeqCst) >= 3);
        run.abort();
    }

    #[tokio::test]
    async fn failing_session_retries_after_the_delay_not_in_a_loop() {
        let attempts = Arc::new(AtomicUsize::new(0));
        let counter = attempts.clone();
        let run = tokio::spawn(reconnecting(Duration::from_millis(100), move || {
            counter.fetch_add(1, Ordering::SeqCst);
            async { ClientError::NotRunning }
        }));
        tokio::time::sleep(Duration::from_millis(350)).await;
        run.abort();
        let n = attempts.load(Ordering::SeqCst);
        assert!(
            (2..=5).contains(&n),
            "{n} attempts in 350 ms at a 100 ms delay"
        );
    }

    #[tokio::test]
    async fn stop_closes_the_pipe() {
        let task = ConnectionsTask::default();
        let (client, server) = duplex(4096);
        let (eof_tx, eof_rx) = oneshot::channel();
        tokio::spawn(async move {
            let mut server = serve(server, &[frame(1)]).await;
            // Reads end (0 bytes) once the client side is dropped.
            let mut buf = [0u8; 16];
            let n = server.read(&mut buf).await.unwrap();
            let _ = eof_tx.send(n);
        });
        let (seen_tx, mut seen_rx) = mpsc::unbounded_channel();
        task.start(async move {
            let stream = subscribe_connections_over(client).await.unwrap();
            let _ = forward_frames(stream, move |f| {
                let _ = seen_tx.send(f.unix_ms);
            })
            .await;
        });
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(5), seen_rx.recv())
                .await
                .unwrap(),
            Some(1)
        );
        task.stop();
        let n = tokio::time::timeout(Duration::from_secs(5), eof_rx)
            .await
            .expect("pipe stayed open after stop")
            .unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn connections_frame_serialises_with_snake_case_fields() {
        let row: sluice_ipc::Connection = serde_json::from_str(
            r#"{"app":"c:\\a.exe","name":"a","pid":4,"transport":"tcp","state":"established",
                "local_port":50000,"remote_ip":"1.2.3.4","remote_port":443,"host":"example.com",
                "scope":"internet","rate":{"up_bps":1,"down_bps":2},"first_seen_ms":5,
                "before_start":false}"#,
        )
        .unwrap();
        let f = ConnectionsFrame {
            unix_ms: 9,
            rows: vec![row],
            omitted: 1,
            untracked: 2,
        };
        let v = serde_json::to_value(&f).unwrap();
        let mut top: Vec<_> = v.as_object().unwrap().keys().cloned().collect();
        top.sort();
        assert_eq!(top, ["omitted", "rows", "unix_ms", "untracked"]);
        let mut row: Vec<_> = v["rows"][0].as_object().unwrap().keys().cloned().collect();
        row.sort();
        assert_eq!(
            row,
            [
                "app",
                "before_start",
                "first_seen_ms",
                "host",
                "local_port",
                "name",
                "pid",
                "rate",
                "remote_ip",
                "remote_port",
                "scope",
                "state",
                "transport"
            ]
        );
        assert_eq!(v["rows"][0]["rate"]["down_bps"], 2);
    }
}
