//! The IPC server: the accept loop and per-client protocol handling.
//!
//! `serve_client` is transport-agnostic so tests can drive it over an
//! in-memory duplex stream; `run` feeds it connections from the real endpoint.

use std::io::ErrorKind;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Context};
use sluice_ipc::transport::{Caller, Listener};
use sluice_ipc::{
    encode, read_frame_limited, ConnectionsFrame, Error as IpcError, Request, Response, Snapshot,
    MAX_REQUEST_FRAME, PROTOCOL_VERSION,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{watch, Semaphore};
use tokio::time::timeout;

use crate::history::History;
use crate::limits::{may_change, Limits, NEEDS_ADMIN, UNAVAILABLE};

/// Most clients served at once; more are told so and disconnected.
pub const MAX_CLIENTS: usize = 16;

/// A client must send `Hello` within this long of connecting.
pub const HELLO_TIMEOUT: Duration = Duration::from_secs(10);

/// A greeted client in request mode that sends no complete request for this
/// long is dropped, so silent clients cannot hold the slots forever.
/// Subscribers are exempt: they have nothing to say.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(60);

/// How long a client being sent away (version mismatch, too many clients)
/// gets to read its last reply and hang up before it is disconnected.
const LINGER: Duration = Duration::from_secs(1);

/// Most clients being sent away at once. Past this, more are disconnected
/// without a reply, so a flood of connections cannot pile up tasks.
const MAX_REJECTING: usize = 4;

/// Most blocking threads. Nothing in the server blocks a thread on a
/// client (pipe writes are never flushed), so this is only a backstop.
const MAX_BLOCKING_THREADS: usize = MAX_CLIENTS + 4;

/// How long to back off after a failed accept, so a persistent failure does
/// not spin.
const ACCEPT_RETRY: Duration = Duration::from_millis(100);

/// A reply that cannot be written within this long means the client is not
/// reading; drop it instead of holding its connection slot forever.
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);

/// What a client hears when the daemon runs without a history database.
const HISTORY_UNAVAILABLE: &str = "history unavailable";

/// Run the protocol with one client until it disconnects or misbehaves.
///
/// Returns `Ok` when the client leaves cleanly (EOF, or a protocol mismatch
/// that was answered) and `Err` for a broken, oversize or silent client. Either
/// way the connection closes when this returns, because `stream` is dropped.
pub async fn serve_client<S: AsyncRead + AsyncWrite + Unpin + Caller>(
    mut stream: S,
    snapshots: watch::Receiver<Snapshot>,
    connections: watch::Receiver<ConnectionsFrame>,
    history: Option<History>,
    limits: Option<Limits>,
) -> anyhow::Result<()> {
    let first = match timeout(HELLO_TIMEOUT, read_request(&mut stream)).await {
        Err(_) => bail!("no Hello within {}s", HELLO_TIMEOUT.as_secs()),
        Ok(Ok(Some(request))) => request,
        Ok(Ok(None)) => return Ok(()),
        Ok(Err(e)) => return Err(e),
    };
    match first {
        Request::Hello { protocol } if protocol == PROTOCOL_VERSION => {
            send(
                &mut stream,
                &Response::Hello {
                    protocol: PROTOCOL_VERSION,
                    daemon_version: env!("CARGO_PKG_VERSION").into(),
                },
            )
            .await?;
        }
        Request::Hello { .. } => {
            let reply = Response::VersionMismatch {
                protocol: PROTOCOL_VERSION,
                daemon_version: env!("CARGO_PKG_VERSION").into(),
            };
            send_away(&mut stream, &reply).await;
            return Ok(());
        }
        // Only the variant name: the frame itself is client data.
        other => bail!("first frame was {}, not Hello", request_name(&other)),
    }

    loop {
        let request = match timeout(IDLE_TIMEOUT, read_request(&mut stream)).await {
            Err(_) => bail!("no request within {}s", IDLE_TIMEOUT.as_secs()),
            Ok(Ok(Some(request))) => request,
            Ok(Ok(None)) => return Ok(()),
            Ok(Err(e)) => return Err(e),
        };
        match request {
            Request::Snapshot => {
                let snapshot = snapshots.borrow().clone();
                send(&mut stream, &Response::Snapshot { snapshot }).await?;
            }
            Request::Subscribe => {
                return stream_updates(stream, snapshots, |snapshot| {
                    Ok(encode(&Response::Snapshot { snapshot })?)
                })
                .await;
            }
            Request::SubscribeConnections => {
                return stream_updates(stream, connections, fit_connections).await;
            }
            Request::History { query } => {
                let reply = match &history {
                    Some(history) => history
                        .query(query)
                        .await
                        .map(|reply| Response::History { reply }),
                    None => Err(HISTORY_UNAVAILABLE),
                };
                let response = reply.unwrap_or_else(|message| Response::Error {
                    message: message.into(),
                });
                send(&mut stream, &response).await?;
            }
            Request::Traffic { query } => {
                let reply = match &history {
                    Some(history) => history
                        .traffic_query(query)
                        .await
                        .map(|reply| Response::Traffic { reply }),
                    None => Err(HISTORY_UNAVAILABLE),
                };
                let response = reply.unwrap_or_else(|message| Response::Error {
                    message: message.into(),
                });
                send(&mut stream, &response).await?;
            }
            Request::Alerts { after } => {
                let reply = match &history {
                    Some(history) => history
                        .alerts(after)
                        .await
                        .map(|reply| Response::Alerts { reply }),
                    None => Err(HISTORY_UNAVAILABLE),
                };
                let response = reply.unwrap_or_else(|message| Response::Error {
                    message: message.into(),
                });
                send(&mut stream, &response).await?;
            }
            Request::Recent { rates } => {
                let response = match &history {
                    Some(history) => Response::Recent {
                        reply: history.recent_reply(rates),
                    },
                    None => Response::Error {
                        message: HISTORY_UNAVAILABLE.into(),
                    },
                };
                send(&mut stream, &response).await?;
            }
            Request::SetBlocked { .. }
            | Request::SetCap { .. }
            | Request::RemoveLimit { .. }
            | Request::SetSchedule { .. }
            | Request::SetQuota { .. }
            | Request::SetLimit { .. }
            | Request::SetLockdown { .. }
            | Request::SetBlockNew { .. }
            | Request::SaveProfile { .. }
            | Request::ApplyProfile { .. }
            | Request::DeleteProfile { .. }
            | Request::BindProfile { .. }
            | Request::SetOwnNetwork { .. }
            | Request::Limits
            | Request::SetLimitPrompt { .. } => {
                // Asked here, after reading from the client, as the check
                // needs, and only for a change.
                let admin = !matches!(request, Request::Limits) && stream.is_admin();
                let response = limit_response(limits.clone(), request, admin).await;
                send(&mut stream, &response).await?;
            }
            Request::Hello { .. } => {
                send(
                    &mut stream,
                    &Response::Error {
                        message: "already greeted".into(),
                    },
                )
                .await?;
            }
        }
    }
}

/// Answer a limit request. The database and the firewall are slow, so it runs
/// on a blocking thread.
async fn limit_response(limits: Option<Limits>, request: Request, admin: bool) -> Response {
    let Some(limits) = limits else {
        return Response::Error {
            message: UNAVAILABLE.into(),
        };
    };
    let work = tokio::task::spawn_blocking(move || {
        let allowed = |ok: bool| ok.then_some(()).ok_or_else(|| NEEDS_ADMIN.to_owned());
        let done = match request {
            Request::Limits => {
                return limits.reply().map(|reply| Response::Limits { reply });
            }
            Request::SetBlocked { app, blocked } => allowed(may_change(limits.prompt(), admin))
                .and_then(|()| limits.set_blocked(&app, blocked)),
            Request::SetCap { app, up_bps } => allowed(may_change(limits.prompt(), admin))
                .and_then(|()| limits.set_cap(&app, up_bps)),
            Request::RemoveLimit { app } => {
                allowed(may_change(limits.prompt(), admin)).and_then(|()| limits.remove(&app))
            }
            Request::SetSchedule { app, schedule } => allowed(may_change(limits.prompt(), admin))
                .and_then(|()| limits.set_schedule(&app, schedule)),
            Request::SetQuota { app, quota } => allowed(may_change(limits.prompt(), admin))
                .and_then(|()| limits.set_quota(&app, quota)),
            Request::SetLimit { app, limit } => allowed(may_change(limits.prompt(), admin))
                .and_then(|()| limits.set_limit(&app, limit)),
            Request::SetLockdown { on } => {
                allowed(may_change(limits.prompt(), admin)).and_then(|()| limits.set_lockdown(on))
            }
            Request::SetBlockNew { on } => {
                allowed(may_change(limits.prompt(), admin)).and_then(|()| limits.set_block_new(on))
            }
            Request::SaveProfile { name } => allowed(may_change(limits.prompt(), admin))
                .and_then(|()| limits.save_profile(&name)),
            Request::ApplyProfile { name } => allowed(may_change(limits.prompt(), admin))
                .and_then(|()| limits.apply_profile(&name)),
            Request::DeleteProfile { name } => allowed(may_change(limits.prompt(), admin))
                .and_then(|()| limits.delete_profile(&name)),
            Request::BindProfile { name, here } => allowed(may_change(limits.prompt(), admin))
                .and_then(|()| {
                    // The network may have changed since the last read.
                    limits.note_networks(&crate::joined_networks());
                    limits.bind_profile(&name, here)
                }),
            // It only decides which alerts there are, so anyone may.
            Request::SetOwnNetwork { own } => {
                limits.note_networks(&crate::joined_networks());
                limits.set_own_network(own)
            }
            // The setting itself always needs an administrator.
            Request::SetLimitPrompt { on } => allowed(admin).and_then(|()| limits.set_prompt(on)),
            _ => Err(UNAVAILABLE.to_owned()),
        };
        done.map(|()| Response::Ok)
    });
    let result = work.await.unwrap_or_else(|e| {
        tracing::warn!(error = %e, "a limit request did not finish");
        Err(UNAVAILABLE.to_owned())
    });
    result.unwrap_or_else(|message| Response::Error { message })
}

/// The daemon's runtime. One thread keeps the footprint small; blocking
/// threads are capped as a backstop.
pub fn runtime() -> std::io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(MAX_BLOCKING_THREADS)
        .build()
}

/// Accept clients until the task is cancelled, serving each in its own task.
/// At most [`MAX_CLIENTS`] are served at once; one more is sent
/// `Error { "too many clients" }` and disconnected, in a task of its own so
/// the accept loop never waits on it.
pub async fn run(
    listener: Listener,
    snapshots: watch::Receiver<Snapshot>,
    connections: watch::Receiver<ConnectionsFrame>,
    history: Option<History>,
    limits: Option<Limits>,
) {
    let slots = Arc::new(Semaphore::new(MAX_CLIENTS));
    let rejecting = Arc::new(Semaphore::new(MAX_REJECTING));
    loop {
        let stream = match listener.accept().await {
            Ok(stream) => stream,
            Err(e) => {
                tracing::warn!(error = %e, "could not accept an IPC client");
                tokio::time::sleep(ACCEPT_RETRY).await;
                continue;
            }
        };
        let Ok(slot) = Arc::clone(&slots).try_acquire_owned() else {
            tracing::debug!("rejected an IPC client: too many clients");
            // Without a permit the client is dropped, unanswered, here.
            if let Ok(permit) = Arc::clone(&rejecting).try_acquire_owned() {
                tokio::spawn(async move {
                    reject(stream).await;
                    drop(permit);
                });
            }
            continue;
        };
        let snapshots = snapshots.clone();
        let connections = connections.clone();
        let history = history.clone();
        let limits = limits.clone();
        tokio::spawn(async move {
            if let Err(e) = serve_client(stream, snapshots, connections, history, limits).await {
                tracing::debug!(error = format!("{e:#}"), "IPC client dropped");
            }
            drop(slot);
        });
    }
}

/// Tell a client over the limit why it is being dropped, then drop it.
async fn reject<S: AsyncRead + AsyncWrite + Unpin>(mut stream: S) {
    let reply = Response::Error {
        message: "too many clients".into(),
    };
    send_away(&mut stream, &reply).await;
}

/// Send a last reply, then wait (at most [`LINGER`]) for the client to hang
/// up, discarding anything it sends, so dropping the connection does not
/// cut the reply off. Best effort: a client that does not take the reply
/// is dropped anyway. Never flushes: a pipe flush blocks a thread until the
/// client reads.
async fn send_away<S: AsyncRead + AsyncWrite + Unpin>(stream: &mut S, reply: &Response) {
    let _ = timeout(LINGER, async {
        let Ok(frame) = encode(reply) else { return };
        if stream.write_all(&frame).await.is_err() {
            return;
        }
        let mut scratch = [0u8; 256];
        while matches!(stream.read(&mut scratch).await, Ok(n) if n > 0) {}
    })
    .await;
}

/// The variant name of a request, for logs that must not echo client data.
fn request_name(request: &Request) -> &'static str {
    match request {
        Request::Hello { .. } => "Hello",
        Request::Snapshot => "Snapshot",
        Request::Subscribe => "Subscribe",
        Request::SubscribeConnections => "SubscribeConnections",
        Request::History { .. } => "History",
        Request::Traffic { .. } => "Traffic",
        Request::Recent { .. } => "Recent",
        Request::Alerts { .. } => "Alerts",
        Request::SetBlocked { .. } => "SetBlocked",
        Request::SetCap { .. } => "SetCap",
        Request::SetSchedule { .. } => "SetSchedule",
        Request::SetQuota { .. } => "SetQuota",
        Request::SetLimit { .. } => "SetLimit",
        Request::SetLockdown { .. } => "SetLockdown",
        Request::SaveProfile { .. } => "SaveProfile",
        Request::ApplyProfile { .. } => "ApplyProfile",
        Request::DeleteProfile { .. } => "DeleteProfile",
        Request::BindProfile { .. } => "BindProfile",
        Request::SetOwnNetwork { .. } => "SetOwnNetwork",
        Request::SetBlockNew { .. } => "SetBlockNew",
        Request::RemoveLimit { .. } => "RemoveLimit",
        Request::Limits => "Limits",
        Request::SetLimitPrompt { .. } => "SetLimitPrompt",
    }
}

/// Most halvings of an oversize connections frame before giving up. Each
/// halves the rows, so this cuts all of [`sluice_ipc::MAX_CONNECTION_ROWS`].
const MAX_FIT_ATTEMPTS: usize = 16;

/// Encode `frame` as a `Connections` reply that fits [`sluice_ipc::MAX_FRAME`].
///
/// The tracker only estimates the frame's size. If the encoding is too big,
/// rows are dropped from the end (the quietest, as rows are sorted busiest
/// first) and counted in `omitted`, halving until it fits, so a frame never
/// fails to send. `encode` is the judge of the size.
fn fit_connections(mut frame: ConnectionsFrame) -> anyhow::Result<Vec<u8>> {
    for _ in 0..MAX_FIT_ATTEMPTS {
        match encode(&Response::Connections {
            frame: frame.clone(),
        }) {
            Err(IpcError::TooLarge(_)) if !frame.rows.is_empty() => {
                let keep = frame.rows.len() / 2;
                let cut = u32::try_from(frame.rows.len() - keep).unwrap_or(u32::MAX);
                frame.rows.truncate(keep);
                frame.omitted = frame.omitted.saturating_add(cut);
            }
            other => return Ok(other?),
        }
    }
    bail!("connections frame does not fit even when halved {MAX_FIT_ATTEMPTS} times")
}

/// Push the current value, then one per update, until the client leaves.
/// `to_frame` turns a value into the bytes of its reply (one whole frame).
///
/// A subscriber has nothing more to say, so any byte it sends is a protocol
/// violation. Reading raw bytes (not whole frames) keeps the `select!` safe:
/// dropping a half-read frame would lose data, dropping a `read` loses none.
///
/// Each subscriber has its own receiver and writes in its own task, so a
/// slow one stalls nobody: its write times out and it is dropped. The value
/// is encoded here, per subscriber, so nothing is encoded while nobody is
/// subscribed.
async fn stream_updates<S, T>(
    mut stream: S,
    mut updates: watch::Receiver<T>,
    to_frame: impl Fn(T) -> anyhow::Result<Vec<u8>>,
) -> anyhow::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
    T: Clone,
{
    let mut scratch = [0u8; 64];
    loop {
        // `borrow_and_update` marks this value seen, so `changed()` below
        // fires only for newer ones. Clone so the lock is not held over await.
        let value = updates.borrow_and_update().clone();
        send_frame(&mut stream, &to_frame(value)?).await?;
        tokio::select! {
            changed = updates.changed() => {
                if changed.is_err() {
                    return Ok(()); // daemon is shutting down
                }
            }
            read = stream.read(&mut scratch) => {
                if read.context("reading from subscriber")? == 0 {
                    return Ok(());
                }
                bail!("subscriber sent data after Subscribe");
            }
        }
    }
}

/// Read one request of at most [`MAX_REQUEST_FRAME`] bytes. `None` means
/// the client closed the connection cleanly.
async fn read_request<R: AsyncRead + Unpin>(reader: &mut R) -> anyhow::Result<Option<Request>> {
    match read_frame_limited(reader, MAX_REQUEST_FRAME).await {
        Ok(request) => Ok(Some(request)),
        Err(IpcError::Io(e)) if e.kind() == ErrorKind::UnexpectedEof => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Write one response. Never flushes: on a pipe a flush blocks a thread
/// until the client reads, so clients that never read could pin them all.
async fn send<W: AsyncWrite + Unpin>(writer: &mut W, response: &Response) -> anyhow::Result<()> {
    send_frame(writer, &encode(response)?).await
}

/// Write one already encoded frame, with the same rules as [`send`].
async fn send_frame<W: AsyncWrite + Unpin>(writer: &mut W, frame: &[u8]) -> anyhow::Result<()> {
    timeout(WRITE_TIMEOUT, writer.write_all(frame))
        .await
        .context("client is not reading")??;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::Fake;
    use sluice_core::{AppId, Counter, Rate};
    use sluice_ipc::transport::{connect_at, Listener};
    use sluice_ipc::{
        read_frame, write_frame, AppStat, ConnState, Connection, Response, Scope, Transport,
        MAX_FRAME, PROTOCOL_VERSION,
    };
    use std::pin::Pin;
    use std::task::{Context, Poll};
    use tokio::io::ReadBuf;
    use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
    use tokio::task::JoinHandle;

    type Served = JoinHandle<anyhow::Result<()>>;

    fn snap(unix_ms: u64) -> Snapshot {
        Snapshot {
            unix_ms,
            apps: vec![AppStat {
                app: AppId(r"C:\Games\Diskord.exe".into()),
                name: "Diskord".into(),
                pids: vec![4242],
                rate: Rate {
                    up_bps: 10,
                    down_bps: 20,
                },
                total: Counter { up: 1, down: 2 },
            }],
            ..Snapshot::default()
        }
    }

    fn conn_row(remote_port: u16) -> Connection {
        Connection {
            app: AppId(r"C:\Games\Diskord.exe".into()),
            name: "Diskord".into(),
            pid: 4242,
            transport: Transport::Tcp,
            state: ConnState::Established,
            local_port: 50_000,
            remote_ip: Some("203.0.113.9".parse().unwrap()),
            remote_port: Some(remote_port),
            host: Some("example.test".into()),
            scope: Some(Scope::Internet),
            rate: Rate {
                up_bps: 1,
                down_bps: 2,
            },
            first_seen_ms: 5,
            before_start: false,
        }
    }

    fn conns(unix_ms: u64) -> ConnectionsFrame {
        ConnectionsFrame {
            unix_ms,
            rows: vec![conn_row(443)],
            omitted: 0,
            untracked: 0,
        }
    }

    /// Start `serve_client` on one half of a duplex stream.
    fn connect(initial: Snapshot) -> (DuplexStream, watch::Sender<Snapshot>, Served) {
        let (client, snapshots, _connections, served) = connect_both(initial, conns(0));
        (client, snapshots, served)
    }

    /// Like [`connect`], with the connection frames under the test's control.
    fn connect_both(
        initial: Snapshot,
        frame: ConnectionsFrame,
    ) -> (
        DuplexStream,
        watch::Sender<Snapshot>,
        watch::Sender<ConnectionsFrame>,
        Served,
    ) {
        let (client, server) = tokio::io::duplex(64 * 1024);
        let (tx, rx) = watch::channel(initial);
        let (frames, frames_rx) = watch::channel(frame);
        let served = tokio::spawn(serve_client(server, rx, frames_rx, None, None));
        (client, tx, frames, served)
    }

    async fn handshake<S: AsyncRead + AsyncWrite + Unpin>(client: &mut S) {
        write_frame(
            client,
            &Request::Hello {
                protocol: PROTOCOL_VERSION,
            },
        )
        .await
        .unwrap();
        let reply: Response = read_frame(client).await.unwrap();
        assert!(matches!(reply, Response::Hello { .. }), "got {reply:?}");
    }

    /// The server must have returned, and the client must now see EOF.
    async fn assert_closed(client: &mut DuplexStream, served: Served) -> anyhow::Result<()> {
        let result = tokio::time::timeout(Duration::from_secs(5), served)
            .await
            .expect("serve_client hung instead of returning")
            .expect("serve_client panicked");
        let mut rest = Vec::new();
        client.read_to_end(&mut rest).await.unwrap();
        assert!(rest.is_empty(), "unexpected bytes before EOF: {rest:?}");
        result
    }

    #[tokio::test]
    async fn hello_then_snapshot() {
        let (mut client, _tx, served) = connect(snap(7));

        write_frame(
            &mut client,
            &Request::Hello {
                protocol: PROTOCOL_VERSION,
            },
        )
        .await
        .unwrap();
        let hello: Response = read_frame(&mut client).await.unwrap();
        assert_eq!(
            hello,
            Response::Hello {
                protocol: PROTOCOL_VERSION,
                daemon_version: env!("CARGO_PKG_VERSION").into(),
            }
        );

        write_frame(&mut client, &Request::Snapshot).await.unwrap();
        let reply: Response = read_frame(&mut client).await.unwrap();
        assert_eq!(reply, Response::Snapshot { snapshot: snap(7) });

        // EOF from the client ends the session cleanly.
        drop(client);
        let result = tokio::time::timeout(Duration::from_secs(5), served)
            .await
            .unwrap()
            .unwrap();
        assert!(result.is_ok(), "{result:?}");
    }

    #[tokio::test]
    async fn protocol_mismatch_gets_version_mismatch_and_close() {
        let (mut client, _tx, served) = connect(snap(0));

        write_frame(&mut client, &Request::Hello { protocol: 99 })
            .await
            .unwrap();
        let reply: Response = read_frame(&mut client).await.unwrap();
        assert_eq!(
            reply,
            Response::VersionMismatch {
                protocol: PROTOCOL_VERSION,
                daemon_version: env!("CARGO_PKG_VERSION").into(),
            }
        );

        let result = assert_closed(&mut client, served).await;
        assert!(result.is_ok(), "{result:?}");
    }

    #[tokio::test]
    async fn subscribe_streams_each_change() {
        let (mut client, tx, served) = connect(snap(1));
        handshake(&mut client).await;

        write_frame(&mut client, &Request::Subscribe).await.unwrap();
        let first: Response = read_frame(&mut client).await.unwrap();
        assert_eq!(first, Response::Snapshot { snapshot: snap(1) });

        tx.send(snap(2)).unwrap();
        let second: Response = read_frame(&mut client).await.unwrap();
        assert_eq!(second, Response::Snapshot { snapshot: snap(2) });

        tx.send(snap(3)).unwrap();
        let third: Response = read_frame(&mut client).await.unwrap();
        assert_eq!(third, Response::Snapshot { snapshot: snap(3) });

        // A subscriber that disconnects ends the stream without a new update.
        drop(client);
        let result = tokio::time::timeout(Duration::from_secs(5), served)
            .await
            .expect("subscribe did not end on client EOF")
            .unwrap();
        assert!(result.is_ok(), "{result:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn subscriber_that_never_reads_is_dropped() {
        // A tiny pipe that nobody drains: the write stalls, and the server
        // must give up on this client rather than wait forever.
        let (mut client, server) = tokio::io::duplex(64);
        let (tx, rx) = watch::channel(snap(1));
        let (_frames, frames_rx) = watch::channel(conns(0));
        let served = tokio::spawn(serve_client(server, rx, frames_rx, None, None));
        write_frame(
            &mut client,
            &Request::Hello {
                protocol: PROTOCOL_VERSION,
            },
        )
        .await
        .unwrap();
        // Read the Hello reply (small) so only the snapshot stalls.
        let _hello: Response = read_frame(&mut client).await.unwrap();
        write_frame(&mut client, &Request::Subscribe).await.unwrap();
        tx.send(snap(2)).unwrap();

        let result = tokio::time::timeout(Duration::from_secs(60), served)
            .await
            .expect("stalled writer was never dropped")
            .unwrap();
        assert!(result.is_err(), "expected a write timeout, got {result:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn silent_client_dropped_after_hello_timeout() {
        let (mut client, _tx, served) = connect(snap(0));
        // Let the server task start waiting for Hello before time moves.
        tokio::task::yield_now().await;

        tokio::time::advance(Duration::from_secs(11)).await;

        let result = assert_closed(&mut client, served).await;
        assert!(result.is_err(), "{result:?}");
    }

    #[tokio::test]
    async fn oversize_frame_closes() {
        let (mut client, _tx, served) = connect(snap(0));
        handshake(&mut client).await;

        let len = u32::try_from(MAX_FRAME + 1).unwrap();
        client.write_all(&len.to_le_bytes()).await.unwrap();

        let result = assert_closed(&mut client, served).await;
        assert!(result.is_err(), "{result:?}");
    }

    /// Requests are small, so a request frame over 64 KiB closes the
    /// connection at once instead of making the daemon buffer up to
    /// `MAX_FRAME` per client.
    #[tokio::test]
    async fn oversize_request_closes() {
        let (mut client, _tx, served) = connect(snap(0));
        handshake(&mut client).await;

        let len = u32::try_from(sluice_ipc::MAX_REQUEST_FRAME + 1).unwrap();
        client.write_all(&len.to_le_bytes()).await.unwrap();

        let result = assert_closed(&mut client, served).await;
        assert!(result.is_err(), "{result:?}");
    }

    #[tokio::test]
    async fn garbage_json_closes() {
        let (mut client, _tx, served) = connect(snap(0));
        handshake(&mut client).await;

        let body = b"this is not json";
        client
            .write_all(&u32::try_from(body.len()).unwrap().to_le_bytes())
            .await
            .unwrap();
        client.write_all(body).await.unwrap();

        let result = assert_closed(&mut client, served).await;
        assert!(result.is_err(), "{result:?}");
    }

    fn history_query(end: i64) -> Request {
        Request::History {
            query: sluice_ipc::HistoryQuery {
                start: 0,
                end,
                bucket_secs: 60,
                utc_offset_secs: 0,
                app: None,
            },
        }
    }

    /// A duplex stream whose client is an elevated administrator.
    struct Admin(DuplexStream);

    impl Caller for Admin {
        fn is_admin(&self) -> bool {
            true
        }
    }

    impl AsyncRead for Admin {
        fn poll_read(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            buf: &mut ReadBuf<'_>,
        ) -> Poll<std::io::Result<()>> {
            Pin::new(&mut self.0).poll_read(cx, buf)
        }
    }

    impl AsyncWrite for Admin {
        fn poll_write(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            buf: &[u8],
        ) -> Poll<std::io::Result<usize>> {
            Pin::new(&mut self.0).poll_write(cx, buf)
        }

        fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
            Pin::new(&mut self.0).poll_flush(cx)
        }

        fn poll_shutdown(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
        ) -> Poll<std::io::Result<()>> {
            Pin::new(&mut self.0).poll_shutdown(cx)
        }
    }

    /// A greeted client of a server with `limits`, elevated or not.
    async fn limit_client(admin: bool, limits: Option<Limits>) -> DuplexStream {
        let (mut client, server) = tokio::io::duplex(64 * 1024);
        let (_tx, rx) = watch::channel(snap(0));
        let (_frames, frames_rx) = watch::channel(conns(0));
        if admin {
            tokio::spawn(serve_client(Admin(server), rx, frames_rx, None, limits));
        } else {
            tokio::spawn(serve_client(server, rx, frames_rx, None, limits));
        }
        handshake(&mut client).await;
        client
    }

    async fn ask(client: &mut DuplexStream, request: &Request) -> Response {
        write_frame(client, request).await.unwrap();
        read_frame(client).await.unwrap()
    }

    fn set_block(path: &str) -> Request {
        Request::SetBlocked {
            app: AppId(path.into()),
            blocked: true,
        }
    }

    fn refused(message: &str) -> Response {
        Response::Error {
            message: message.into(),
        }
    }

    #[tokio::test]
    async fn limit_changes_need_an_admin_while_the_prompt_is_on() {
        const NEEDS: &str = "Changing limits needs administrator approval.";
        let fake = Fake::default();
        let limits = Limits::new(History::in_memory(), Box::new(fake.clone()), true);
        let mut plain = limit_client(false, Some(limits.clone())).await;
        let mut admin = limit_client(true, Some(limits)).await;

        let block = set_block(r"c:\a.exe");
        assert_eq!(ask(&mut plain, &block).await, refused(NEEDS));
        assert!(fake.applied_paths().is_empty());
        assert_eq!(ask(&mut admin, &block).await, Response::Ok);
        assert_eq!(fake.applied_paths(), [r"c:\a.exe"]);
        let lift = Request::RemoveLimit {
            app: AppId(r"c:\a.exe".into()),
        };
        assert_eq!(ask(&mut plain, &lift).await, refused(NEEDS));
        let cap = Request::SetCap {
            app: AppId(r"c:\a.exe".into()),
            up_bps: Some(125_000),
        };
        assert_eq!(ask(&mut plain, &cap).await, refused(NEEDS));

        let off = Request::SetLimitPrompt { on: false };
        assert_eq!(ask(&mut plain, &off).await, refused(NEEDS));
        assert_eq!(ask(&mut admin, &off).await, Response::Ok);
        assert_eq!(ask(&mut plain, &cap).await, Response::Ok);
        assert_eq!(fake.applied_paths(), [r"c:\a.exe"]);
        assert_eq!(ask(&mut plain, &lift).await, Response::Ok);
        assert!(fake.applied_paths().is_empty());
        let on = Request::SetLimitPrompt { on: true };
        assert_eq!(ask(&mut plain, &on).await, refused(NEEDS));

        let Response::Limits { reply } = ask(&mut plain, &Request::Limits).await else {
            panic!("expected the limits");
        };
        assert!(!reply.prompt && reply.rules.is_empty());
    }

    #[tokio::test]
    async fn without_a_database_limits_are_unavailable() {
        let mut admin = limit_client(true, None).await;
        for request in [Request::Limits, set_block(r"c:\a.exe")] {
            assert_eq!(
                ask(&mut admin, &request).await,
                refused("limits unavailable")
            );
        }
    }

    #[tokio::test]
    async fn history_without_a_database_says_so() {
        let (mut client, _tx, _served) = connect(snap(0));
        handshake(&mut client).await;

        write_frame(&mut client, &history_query(120)).await.unwrap();

        assert_eq!(
            read_frame::<_, Response>(&mut client).await.unwrap(),
            Response::Error {
                message: "history unavailable".into()
            }
        );
    }

    #[tokio::test]
    async fn history_is_answered_and_the_connection_stays_usable() {
        let history = History::in_memory();
        let (client, server) = tokio::io::duplex(64 * 1024);
        let (_tx, rx) = watch::channel(snap(0));
        let (_frames, frames_rx) = watch::channel(conns(0));
        let _served = tokio::spawn(serve_client(server, rx, frames_rx, Some(history), None));
        let mut client = client;
        handshake(&mut client).await;

        write_frame(&mut client, &history_query(120)).await.unwrap();
        let Response::History { reply } = read_frame::<_, Response>(&mut client).await.unwrap()
        else {
            panic!("expected a history reply");
        };
        assert_eq!(reply.buckets.len(), 2);

        // A bad query is an error reply, and the connection lives on.
        write_frame(&mut client, &history_query(0)).await.unwrap();
        assert_eq!(
            read_frame::<_, Response>(&mut client).await.unwrap(),
            Response::Error {
                message: "bad history query".into()
            }
        );
        write_frame(&mut client, &Request::Snapshot).await.unwrap();
        assert_eq!(
            read_frame::<_, Response>(&mut client).await.unwrap(),
            Response::Snapshot { snapshot: snap(0) }
        );
    }

    fn traffic_query(start: i64, end: i64) -> Request {
        Request::Traffic {
            query: sluice_ipc::TrafficQuery {
                start,
                end,
                bucket_secs: 60,
                utc_offset_secs: 0,
                filter: Default::default(),
            },
        }
    }

    #[tokio::test]
    async fn a_minute_with_a_new_program_is_told_as_an_alert() {
        let history = History::in_memory();
        // Past the quiet day of a database made just now.
        history.with_store(|s| s.end_quiet().unwrap());
        history
            .write_traffic(crate::traffic::ClosedTraffic {
                minute: crate::history::unix_secs() / 60,
                rows: vec![crate::traffic::TrafficEntry {
                    app: sluice_core::AppId("a.exe".into()),
                    name: "A".into(),
                    host: "example.com".into(),
                    ip: None,
                    kind: "HTTPS",
                    scope: sluice_store::Scope::Internet,
                    up: 1,
                    down: 2,
                }],
            })
            .await;
        let (client, server) = tokio::io::duplex(64 * 1024);
        let (_tx, rx) = watch::channel(snap(0));
        let (_frames, frames_rx) = watch::channel(conns(0));
        let _served = tokio::spawn(serve_client(server, rx, frames_rx, Some(history), None));
        let mut client = client;
        handshake(&mut client).await;

        write_frame(&mut client, &Request::Alerts { after: 0 })
            .await
            .unwrap();

        let Response::Alerts { reply } = read_frame::<_, Response>(&mut client).await.unwrap()
        else {
            panic!("not an alerts reply");
        };
        assert_eq!(reply.latest, 1);
        assert_eq!(reply.alerts.len(), 1);
        assert_eq!(reply.alerts[0].kind, sluice_ipc::AlertKind::NewApp);
        assert_eq!(reply.alerts[0].app, "a.exe");
    }

    #[tokio::test]
    async fn recent_without_a_database_says_so() {
        let (mut client, _tx, _served) = connect(snap(0));
        handshake(&mut client).await;

        write_frame(&mut client, &Request::Recent { rates: false })
            .await
            .unwrap();

        assert_eq!(
            read_frame::<_, Response>(&mut client).await.unwrap(),
            Response::Error {
                message: "history unavailable".into()
            }
        );
    }

    #[tokio::test]
    async fn recent_is_answered_from_memory_and_the_connection_stays_usable() {
        let history = History::in_memory();
        {
            let mut rec = history.recorder();
            let now = crate::history::unix_secs() as u64 * 1000;
            rec.recent.advance(now);
            rec.recent.record(now, sluice_core::Direction::Down, 123);
            rec.rates.push(now, &snap(7).apps);
        }
        let (client, server) = tokio::io::duplex(64 * 1024);
        let (_tx, rx) = watch::channel(snap(0));
        let (_frames, frames_rx) = watch::channel(conns(0));
        let _served = tokio::spawn(serve_client(server, rx, frames_rx, Some(history), None));
        let mut client = client;
        handshake(&mut client).await;

        write_frame(&mut client, &Request::Recent { rates: false })
            .await
            .unwrap();

        let Response::Recent { reply } = read_frame::<_, Response>(&mut client).await.unwrap()
        else {
            panic!("not a recent reply");
        };
        assert_eq!(reply.bucket_secs, 5);
        assert_eq!(reply.buckets.iter().map(|b| b.down).sum::<i64>(), 123);
        assert_eq!(reply.rates, None);

        let ask = Request::Recent { rates: true };
        write_frame(&mut client, &ask).await.unwrap();
        let Response::Recent { reply } = read_frame::<_, Response>(&mut client).await.unwrap()
        else {
            panic!("not a recent reply");
        };
        assert_eq!(reply.rates.expect("the rates").at.len(), 1);

        write_frame(&mut client, &Request::Snapshot).await.unwrap();
        assert_eq!(
            read_frame::<_, Response>(&mut client).await.unwrap(),
            Response::Snapshot { snapshot: snap(0) }
        );
    }

    #[tokio::test]
    async fn traffic_without_a_database_says_so() {
        let (mut client, _tx, _served) = connect(snap(0));
        handshake(&mut client).await;

        write_frame(&mut client, &traffic_query(0, 120))
            .await
            .unwrap();

        assert_eq!(
            read_frame::<_, Response>(&mut client).await.unwrap(),
            Response::Error {
                message: "history unavailable".into()
            }
        );
    }

    #[tokio::test]
    async fn traffic_is_answered_and_the_connection_stays_usable() {
        let history = History::in_memory();
        let (client, server) = tokio::io::duplex(64 * 1024);
        let (_tx, rx) = watch::channel(snap(0));
        let (_frames, frames_rx) = watch::channel(conns(0));
        let _served = tokio::spawn(serve_client(server, rx, frames_rx, Some(history), None));
        let mut client = client;
        handshake(&mut client).await;
        let now = crate::history::unix_secs();

        write_frame(&mut client, &traffic_query(now - 300, now))
            .await
            .unwrap();
        let Response::Traffic { reply } = read_frame::<_, Response>(&mut client).await.unwrap()
        else {
            panic!("expected a traffic reply");
        };
        assert_eq!(reply.bucket_secs, 60);
        assert!(reply.buckets.len() >= 5);

        // A bad query is an error reply, and the connection lives on.
        write_frame(&mut client, &traffic_query(10, 5))
            .await
            .unwrap();
        assert_eq!(
            read_frame::<_, Response>(&mut client).await.unwrap(),
            Response::Error {
                message: "bad traffic query".into()
            }
        );
        write_frame(&mut client, &Request::Snapshot).await.unwrap();
        assert_eq!(
            read_frame::<_, Response>(&mut client).await.unwrap(),
            Response::Snapshot { snapshot: snap(0) }
        );
    }

    #[tokio::test]
    async fn subscribe_connections_streams_each_change() {
        let (mut client, _snapshots, frames, served) = connect_both(snap(1), conns(1));
        handshake(&mut client).await;

        write_frame(&mut client, &Request::SubscribeConnections)
            .await
            .unwrap();
        // The current frame at once, then every change; nothing else.
        for unix_ms in 1..=3 {
            if unix_ms > 1 {
                frames.send(conns(unix_ms)).unwrap();
            }
            let reply: Response = read_frame(&mut client).await.unwrap();
            assert_eq!(
                reply,
                Response::Connections {
                    frame: conns(unix_ms)
                }
            );
        }

        drop(client);
        let result = tokio::time::timeout(Duration::from_secs(5), served)
            .await
            .expect("subscribe did not end on client EOF")
            .unwrap();
        assert!(result.is_ok(), "{result:?}");
    }

    #[tokio::test]
    async fn connections_subscriber_that_sends_data_is_dropped() {
        let (mut client, _snapshots, _frames, served) = connect_both(snap(1), conns(1));
        handshake(&mut client).await;
        write_frame(&mut client, &Request::SubscribeConnections)
            .await
            .unwrap();
        let _first: Response = read_frame(&mut client).await.unwrap();

        client.write_all(b"x").await.unwrap();

        let result = tokio::time::timeout(Duration::from_secs(5), served)
            .await
            .expect("subscriber that talked was not dropped")
            .unwrap();
        assert!(result.is_err(), "{result:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn connections_subscriber_that_never_reads_is_dropped() {
        let (mut client, server) = tokio::io::duplex(64);
        let (_snapshots, rx) = watch::channel(snap(1));
        let (frames, frames_rx) = watch::channel(conns(1));
        let served = tokio::spawn(serve_client(server, rx, frames_rx, None, None));
        write_frame(
            &mut client,
            &Request::Hello {
                protocol: PROTOCOL_VERSION,
            },
        )
        .await
        .unwrap();
        let _hello: Response = read_frame(&mut client).await.unwrap();
        write_frame(&mut client, &Request::SubscribeConnections)
            .await
            .unwrap();
        frames.send(conns(2)).unwrap();

        let result = tokio::time::timeout(Duration::from_secs(60), served)
            .await
            .expect("stalled writer was never dropped")
            .unwrap();
        assert!(result.is_err(), "expected a write timeout, got {result:?}");
    }

    #[tokio::test]
    async fn snapshot_and_connections_subscribers_coexist() {
        let (snapshots, snapshots_rx) = watch::channel(snap(1));
        let (frames, frames_rx) = watch::channel(conns(1));
        let mut watchers = Vec::new();
        for request in [Request::Subscribe, Request::SubscribeConnections] {
            let (mut client, server) = tokio::io::duplex(64 * 1024);
            let served = tokio::spawn(serve_client(
                server,
                snapshots_rx.clone(),
                frames_rx.clone(),
                None,
                None,
            ));
            handshake(&mut client).await;
            write_frame(&mut client, &request).await.unwrap();
            watchers.push((client, served));
        }
        let snapshot_reply = |n| Response::Snapshot { snapshot: snap(n) };
        let frame_reply = |n| Response::Connections { frame: conns(n) };

        for n in 1..=3 {
            if n > 1 {
                snapshots.send(snap(n)).unwrap();
                frames.send(conns(n)).unwrap();
            }
            // Each subscriber gets its own kind of message and no other.
            let got: Response = read_frame(&mut watchers[0].0).await.unwrap();
            assert_eq!(got, snapshot_reply(n));
            let got: Response = read_frame(&mut watchers[1].0).await.unwrap();
            assert_eq!(got, frame_reply(n));
        }

        // A frame that changes alone reaches only the connections client:
        // the snapshot client's next message is the next snapshot.
        frames.send(conns(4)).unwrap();
        let got: Response = read_frame(&mut watchers[1].0).await.unwrap();
        assert_eq!(got, frame_reply(4));
        snapshots.send(snap(4)).unwrap();
        let got: Response = read_frame(&mut watchers[0].0).await.unwrap();
        assert_eq!(got, snapshot_reply(4));
    }

    /// The tracker's size estimate can be wrong. Rows whose text escapes to
    /// six bytes a character make a frame over `MAX_FRAME`; the stream must
    /// still deliver a valid frame, dropping rows from the end.
    #[tokio::test]
    async fn oversize_connections_frame_is_cut_from_the_end() {
        const ROWS: u16 = 1_000;
        let mut frame = conns(1);
        // Control characters JSON-escape to `\u0001`: six bytes each.
        let nasty = "\u{1}".repeat(1_000);
        frame.rows = (0..ROWS)
            .map(|i| Connection {
                name: nasty.clone(),
                host: Some(nasty.clone()),
                ..conn_row(i)
            })
            .collect();
        frame.omitted = 7;
        assert!(
            matches!(
                encode(&Response::Connections {
                    frame: frame.clone()
                }),
                Err(IpcError::TooLarge(_))
            ),
            "the fixture must be oversize"
        );

        let (mut client, _snapshots, _frames, _served) = connect_both(snap(1), frame.clone());
        handshake(&mut client).await;
        write_frame(&mut client, &Request::SubscribeConnections)
            .await
            .unwrap();
        let reply: Response = read_frame(&mut client).await.unwrap();

        let Response::Connections { frame: got } = reply else {
            panic!("expected a connections frame, got {reply:?}");
        };
        assert!(got.rows.len() < frame.rows.len());
        assert!(!got.rows.is_empty());
        assert_eq!(
            got.rows,
            frame.rows[..got.rows.len()],
            "rows are cut from the end"
        );
        assert_eq!(
            got.omitted,
            7 + u32::try_from(frame.rows.len() - got.rows.len()).unwrap()
        );
        assert_eq!(got.unix_ms, frame.unix_ms);
        assert_eq!(got.untracked, frame.untracked);
    }

    #[tokio::test]
    async fn first_frame_other_than_hello_closes() {
        let (mut client, _tx, served) = connect(snap(0));

        write_frame(&mut client, &Request::Snapshot).await.unwrap();

        let result = assert_closed(&mut client, served).await;
        assert!(result.is_err(), "{result:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn idle_greeted_client_dropped() {
        let (mut client, _tx, served) = connect(snap(0));
        handshake(&mut client).await;

        // Requests keep the session alive...
        tokio::time::advance(Duration::from_secs(50)).await;
        write_frame(&mut client, &Request::Snapshot).await.unwrap();
        let reply: Response = read_frame(&mut client).await.unwrap();
        assert_eq!(reply, Response::Snapshot { snapshot: snap(0) });

        // ...but a minute of silence ends it.
        tokio::time::advance(Duration::from_secs(61)).await;
        let result = assert_closed(&mut client, served).await;
        assert!(result.is_err(), "{result:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn quiet_subscriber_is_not_idle() {
        let (mut client, tx, served) = connect(snap(1));
        handshake(&mut client).await;
        write_frame(&mut client, &Request::Subscribe).await.unwrap();
        let _first: Response = read_frame(&mut client).await.unwrap();

        tokio::time::advance(Duration::from_secs(120)).await;
        tx.send(snap(2)).unwrap();
        let next: Response = read_frame(&mut client).await.unwrap();
        assert_eq!(next, Response::Snapshot { snapshot: snap(2) });
        assert!(!served.is_finished());
    }

    #[tokio::test]
    async fn rejected_client_gets_the_reason_and_is_released_on_hang_up() {
        let (mut client, server) = tokio::io::duplex(1024);
        let rejected = tokio::spawn(reject(server));

        let reply: Response = read_frame(&mut client).await.unwrap();
        assert_eq!(
            reply,
            Response::Error {
                message: "too many clients".into()
            }
        );
        drop(client);
        timeout(Duration::from_millis(500), rejected)
            .await
            .expect("reject outlived the client")
            .unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn rejected_client_that_never_reads_is_dropped_after_linger() {
        // Too small for the reply, and nobody drains it.
        let (_client, server) = tokio::io::duplex(8);
        let rejected = tokio::spawn(reject(server));

        timeout(LINGER + Duration::from_millis(10), rejected)
            .await
            .expect("reject waited past its linger")
            .unwrap();
    }

    #[test]
    fn rejected_first_frame_names_only_the_variant() {
        let huge = Request::RemoveLimit {
            app: AppId("x".repeat(100_000)),
        };
        assert_eq!(request_name(&huge), "RemoveLimit");
    }

    /// An endpoint no other test or process uses.
    fn unique_endpoint() -> String {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        if cfg!(windows) {
            format!(r"\\.\pipe\sluice-test-daemon-{pid}-{n}")
        } else {
            std::env::temp_dir()
                .join(format!("sluice-test-daemon-{pid}-{n}"))
                .join("sluiced.sock")
                .to_string_lossy()
                .into_owned()
        }
    }

    /// Whether this process may serve clients on the endpoint. On Windows
    /// the pipe's DACL lets only SYSTEM and Administrators create the
    /// instances that `accept` needs, so an unelevated run (a developer's
    /// shell) skips the tests that serve clients. An elevated run (CI) never
    /// skips: any failure there fails the test.
    fn can_serve() -> bool {
        #[cfg(windows)]
        if !sluice_ipc::transport::is_elevated().unwrap() {
            eprintln!("skipped: serving the pipe needs an elevated process");
            return false;
        }
        true
    }

    /// A snapshot of about 220 KB: more than the pipe buffers hold, so a
    /// write to a client that never reads stalls.
    fn big_snap(unix_ms: u64) -> Snapshot {
        let mut snapshot = snap(unix_ms);
        let row = snapshot.apps[0].clone();
        snapshot.apps = (0..100)
            .map(|i| AppStat {
                name: format!("{i}{}", "x".repeat(2_000)),
                ..row.clone()
            })
            .collect();
        snapshot
    }

    /// Clients that subscribe and never read must not lock others out:
    /// their stalled writes time out and free their slots, and no thread
    /// stays blocked on them (a pipe flush would block one per client
    /// until the capped pool ran dry). Runs on the daemon's own runtime.
    #[test]
    fn clients_that_never_read_do_not_lock_out_others() {
        const HOGS: usize = 30;
        const LIMIT: Duration = Duration::from_secs(10);
        if !can_serve() {
            return;
        }
        runtime().unwrap().block_on(async {
            let endpoint = unique_endpoint();
            let listener = Listener::bind_at(&endpoint).unwrap();
            let (tx, rx) = watch::channel(big_snap(0));
            let (_frames, frames_rx) = watch::channel(conns(0));
            let server = tokio::spawn(run(listener, rx, frames_rx, None, None));
            let ticker = tokio::spawn(async move {
                let mut n = 0;
                loop {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    n += 1;
                    tx.send_replace(big_snap(n));
                }
            });

            // Slot holders and rejected clients alike: they say hello,
            // subscribe, then never read and never hang up.
            let mut hogs = Vec::new();
            for _ in 0..HOGS {
                let mut hog = timeout(LIMIT, connect_at(&endpoint))
                    .await
                    .unwrap()
                    .unwrap();
                let hello = Request::Hello {
                    protocol: PROTOCOL_VERSION,
                };
                let _ = write_frame(&mut hog, &hello).await;
                let _ = write_frame(&mut hog, &Request::Subscribe).await;
                hogs.push(hog);
            }

            // Once the hogs' writes time out, a normal client gets in and
            // keeps receiving snapshots.
            let served = timeout(WRITE_TIMEOUT + Duration::from_secs(15), async {
                loop {
                    match sluice_ipc::client::subscribe_at(&endpoint).await {
                        Ok(mut sub) => {
                            for _ in 0..3 {
                                timeout(Duration::from_secs(5), sub.next())
                                    .await
                                    .expect("no snapshot within 5 s")
                                    .unwrap();
                            }
                            return;
                        }
                        Err(sluice_ipc::client::ClientError::Untrusted) => {
                            panic!("the daemon's pipe was not trusted")
                        }
                        Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
                    }
                }
            })
            .await;
            assert!(served.is_ok(), "never-reading clients locked others out");

            drop(hogs);
            ticker.abort();
            server.abort();
        });
    }

    #[tokio::test]
    async fn seventeenth_client_rejected() {
        const LIMIT: Duration = Duration::from_secs(10);
        if !can_serve() {
            return;
        }
        let endpoint = unique_endpoint();
        let listener = Listener::bind_at(&endpoint).unwrap();
        let (_tx, rx) = watch::channel(snap(5));
        let (_frames, frames_rx) = watch::channel(conns(0));
        let server = tokio::spawn(run(listener, rx, frames_rx, None, None));

        // A completed handshake proves the server holds a slot for the client.
        let mut held = Vec::new();
        for _ in 0..MAX_CLIENTS {
            let mut client = timeout(LIMIT, connect_at(&endpoint))
                .await
                .unwrap()
                .unwrap();
            timeout(LIMIT, handshake(&mut client)).await.unwrap();
            held.push(client);
        }

        let mut extra = timeout(LIMIT, connect_at(&endpoint))
            .await
            .unwrap()
            .unwrap();
        let reply: Response = timeout(LIMIT, read_frame(&mut extra))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            reply,
            Response::Error {
                message: "too many clients".into()
            }
        );

        // The clients already in are unaffected.
        write_frame(&mut held[0], &Request::Snapshot).await.unwrap();
        let reply: Response = timeout(LIMIT, read_frame(&mut held[0]))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(reply, Response::Snapshot { snapshot: snap(5) });

        // A client that leaves frees its slot.
        drop(held.pop());
        let freed = timeout(LIMIT, async {
            loop {
                // A rejected attempt may see its write or read fail as the
                // server hangs up; only a Hello reply counts.
                let mut client = connect_at(&endpoint).await.unwrap();
                let hello = Request::Hello {
                    protocol: PROTOCOL_VERSION,
                };
                let _ = write_frame(&mut client, &hello).await;
                if let Ok(Response::Hello { .. }) = read_frame(&mut client).await {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await;
        assert!(freed.is_ok(), "slot was never freed");

        server.abort();
    }
}
