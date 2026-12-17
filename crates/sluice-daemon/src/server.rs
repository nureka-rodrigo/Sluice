//! Per-client protocol handling for the IPC server.
//!
//! `serve_client` is transport-agnostic so tests can drive it over an
//! in-memory duplex stream; the accept loop and the named pipe live elsewhere.

use std::io::ErrorKind;
use std::time::Duration;

use anyhow::{bail, Context};
use sluice_ipc::{
    read_frame, write_frame, Error as IpcError, Request, Response, Snapshot, PROTOCOL_VERSION,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite};
use tokio::sync::watch;
use tokio::time::timeout;

/// A client must send `Hello` within this long of connecting.
pub const HELLO_TIMEOUT: Duration = Duration::from_secs(10);

/// A reply that cannot be written within this long means the client is not
/// reading; drop it instead of holding its connection slot forever.
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);

const NOT_SUPPORTED: &str = "not supported yet";

/// Run the protocol with one client until it disconnects or misbehaves.
///
/// Returns `Ok` when the client leaves cleanly (EOF, or a protocol mismatch
/// that was answered) and `Err` for a broken, oversize or silent client. Either
/// way the connection closes when this returns, because `stream` is dropped.
pub async fn serve_client<S: AsyncRead + AsyncWrite + Unpin>(
    mut stream: S,
    snapshots: watch::Receiver<Snapshot>,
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
            send(
                &mut stream,
                &Response::VersionMismatch {
                    protocol: PROTOCOL_VERSION,
                    daemon_version: env!("CARGO_PKG_VERSION").into(),
                },
            )
            .await?;
            return Ok(());
        }
        other => bail!("first frame was {other:?}, not Hello"),
    }

    while let Some(request) = read_request(&mut stream).await? {
        match request {
            Request::Snapshot => {
                let snapshot = snapshots.borrow().clone();
                send(&mut stream, &Response::Snapshot { snapshot }).await?;
            }
            Request::Subscribe => return stream_snapshots(stream, snapshots).await,
            Request::SetLimit { .. } | Request::RemoveLimit { .. } => {
                send(
                    &mut stream,
                    &Response::Error {
                        message: NOT_SUPPORTED.into(),
                    },
                )
                .await?;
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
    Ok(())
}

/// Push the current snapshot, then one per update, until the client leaves.
///
/// A subscriber has nothing more to say, so any byte it sends is a protocol
/// violation. Reading raw bytes (not whole frames) keeps the `select!` safe:
/// dropping a half-read frame would lose data, dropping a `read` loses none.
async fn stream_snapshots<S: AsyncRead + AsyncWrite + Unpin>(
    mut stream: S,
    mut snapshots: watch::Receiver<Snapshot>,
) -> anyhow::Result<()> {
    let mut scratch = [0u8; 64];
    loop {
        // `borrow_and_update` marks this value seen, so `changed()` below
        // fires only for newer ones. Clone so the lock is not held over await.
        let snapshot = snapshots.borrow_and_update().clone();
        send(&mut stream, &Response::Snapshot { snapshot }).await?;
        tokio::select! {
            changed = snapshots.changed() => {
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

/// Read one request. `None` means the client closed the connection cleanly.
async fn read_request<R: AsyncRead + Unpin>(reader: &mut R) -> anyhow::Result<Option<Request>> {
    match read_frame(reader).await {
        Ok(request) => Ok(Some(request)),
        Err(IpcError::Io(e)) if e.kind() == ErrorKind::UnexpectedEof => Ok(None),
        Err(e) => Err(e.into()),
    }
}

async fn send<W: AsyncWrite + Unpin>(writer: &mut W, response: &Response) -> anyhow::Result<()> {
    timeout(WRITE_TIMEOUT, write_frame(writer, response))
        .await
        .context("client is not reading")??;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sluice_core::{AppId, Counter, LimitRule, Rate};
    use sluice_ipc::{read_frame, write_frame, AppStat, Response, MAX_FRAME, PROTOCOL_VERSION};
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
        }
    }

    /// Start `serve_client` on one half of a duplex stream.
    fn connect(initial: Snapshot) -> (DuplexStream, watch::Sender<Snapshot>, Served) {
        let (client, server) = tokio::io::duplex(64 * 1024);
        let (tx, rx) = watch::channel(initial);
        let served = tokio::spawn(serve_client(server, rx));
        (client, tx, served)
    }

    async fn handshake(client: &mut DuplexStream) {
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
        let served = tokio::spawn(serve_client(server, rx));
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

    #[tokio::test]
    async fn set_limit_not_supported() {
        let (mut client, _tx, _served) = connect(snap(0));
        handshake(&mut client).await;
        let not_supported = Response::Error {
            message: "not supported yet".into(),
        };

        write_frame(
            &mut client,
            &Request::SetLimit {
                rule: LimitRule {
                    app: AppId("x.exe".into()),
                    up_bps: Some(1),
                    down_bps: None,
                    blocked: false,
                },
            },
        )
        .await
        .unwrap();
        assert_eq!(
            read_frame::<_, Response>(&mut client).await.unwrap(),
            not_supported
        );

        write_frame(
            &mut client,
            &Request::RemoveLimit {
                app: AppId("x.exe".into()),
            },
        )
        .await
        .unwrap();
        assert_eq!(
            read_frame::<_, Response>(&mut client).await.unwrap(),
            not_supported
        );
    }

    #[tokio::test]
    async fn first_frame_other_than_hello_closes() {
        let (mut client, _tx, served) = connect(snap(0));

        write_frame(&mut client, &Request::Snapshot).await.unwrap();

        let result = assert_closed(&mut client, served).await;
        assert!(result.is_err(), "{result:?}");
    }
}
