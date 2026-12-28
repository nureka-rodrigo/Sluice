//! The client side of the daemon protocol, shared by the CLI and the GUI.
//!
//! Connect, say hello, subscribe, then read [`Snapshot`]s with
//! [`Subscription::next`], or [`ConnectionsFrame`]s with
//! [`ConnectionStream::next`]. A client never writes again after
//! `Subscribe` or `SubscribeConnections`: the daemon treats any further
//! bytes on that connection as a protocol violation and drops it.

use std::io;

use tokio::io::{AsyncRead, AsyncWrite};

use crate::transport::{self, ClientConnection};
use crate::{
    read_frame, write_frame, AlertsReply, ConnectionsFrame, HistoryQuery, HistoryReply,
    LimitsReply, RecentReply, Request, Response, Snapshot, TrafficQuery, TrafficReply,
    PROTOCOL_VERSION,
};

/// Why a client could not connect, subscribe or keep reading.
#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[cfg_attr(
        windows,
        error("Sluice service is not running (start sluiced as administrator)")
    )]
    #[cfg_attr(
        not(windows),
        error("Sluice service is not running (start it with: sudo sluiced start)")
    )]
    NotRunning,
    #[error(
        "Sluice service {daemon_version} (protocol {daemon_protocol}) does not match this client {} (protocol {}); run the same build of both",
        client_version(),
        PROTOCOL_VERSION
    )]
    VersionMismatch {
        daemon_version: String,
        daemon_protocol: u32,
    },
    /// The daemon refused or sent something unexpected.
    #[error("Sluice service rejected the request: {0}")]
    Rejected(String),
    #[error("lost the connection to the Sluice service")]
    Disconnected,
    /// The endpoint is not the daemon's: on Windows, a pipe not owned by
    /// Administrators or SYSTEM, made by another program while `sluiced`
    /// was down. Elsewhere, a socket of neither root nor this user.
    #[cfg_attr(
        windows,
        error("Another program is using Sluice's connection; restart sluiced as administrator")
    )]
    #[cfg_attr(
        not(windows),
        error("Another program is using Sluice's connection. Restart sluiced as root")
    )]
    Untrusted,
    #[error(transparent)]
    Frame(crate::Error),
}

/// The version of this client (the crate version).
pub fn client_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// A live stream of snapshots from the daemon.
pub struct Subscription<S> {
    stream: S,
}

/// A live stream of connection rows from the daemon.
pub struct ConnectionStream<S> {
    stream: S,
}

/// Connect to the daemon's default endpoint and subscribe.
pub async fn subscribe() -> Result<Subscription<ClientConnection>, ClientError> {
    let stream = transport::connect().await.map_err(connect_error)?;
    subscribe_over(verified(stream)?).await
}

/// Connect to the daemon at `endpoint` and subscribe.
pub async fn subscribe_at(endpoint: &str) -> Result<Subscription<ClientConnection>, ClientError> {
    let stream = transport::connect_at(endpoint)
        .await
        .map_err(connect_error)?;
    subscribe_over(verified(stream)?).await
}

/// Refuse an endpoint that is not the daemon's before saying anything to
/// it. A check that cannot be made counts as a failed one.
fn verified(stream: ClientConnection) -> Result<ClientConnection, ClientError> {
    trust_verdict(transport::server_is_trusted(&stream)).map(|()| stream)
}

/// The outcome of the owner check. A pipe that closes during the check is
/// a lost connection; anything else short of a clear yes is untrusted.
fn trust_verdict(check: io::Result<bool>) -> Result<(), ClientError> {
    match check {
        Ok(true) => Ok(()),
        Err(e) if is_disconnect(&e) => Err(ClientError::Disconnected),
        Ok(false) | Err(_) => Err(ClientError::Untrusted),
    }
}

/// Connect to the daemon's default endpoint and subscribe to connection
/// rows.
pub async fn subscribe_connections() -> Result<ConnectionStream<ClientConnection>, ClientError> {
    let stream = transport::connect().await.map_err(connect_error)?;
    subscribe_connections_over(verified(stream)?).await
}

/// Connect to the daemon's default endpoint and ask for usage history: one
/// request, one answer, then the connection closes.
pub async fn query_history(query: &HistoryQuery) -> Result<HistoryReply, ClientError> {
    let stream = transport::connect().await.map_err(connect_error)?;
    query_history_over(verified(stream)?, query).await
}

/// Say hello over `stream`, ask for history, read the answer. Skips the
/// owner check: tests and in-memory streams only.
pub async fn query_history_over<S>(
    stream: S,
    query: &HistoryQuery,
) -> Result<HistoryReply, ClientError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let request = Request::History {
        query: query.clone(),
    };
    let mut stream = greet_and_send(stream, &request).await?;
    match read_response(&mut stream).await? {
        Response::History { reply } => Ok(reply),
        other => Err(unexpected(other)),
    }
}

/// Connect to the daemon's default endpoint and ask for traffic analytics:
/// one request, one answer, then the connection closes.
pub async fn query_traffic(query: &TrafficQuery) -> Result<TrafficReply, ClientError> {
    let stream = transport::connect().await.map_err(connect_error)?;
    query_traffic_over(verified(stream)?, query).await
}

/// Connect to the daemon's default endpoint and ask for the alerts numbered
/// above `after`: one request, one answer, then the connection closes.
pub async fn query_alerts(after: i64) -> Result<AlertsReply, ClientError> {
    let stream = transport::connect().await.map_err(connect_error)?;
    query_alerts_over(verified(stream)?, after).await
}

/// [`query_alerts`] over `stream`, without the owner check: tests only.
pub async fn query_alerts_over<S>(stream: S, after: i64) -> Result<AlertsReply, ClientError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut stream = greet_and_send(stream, &Request::Alerts { after }).await?;
    match read_response(&mut stream).await? {
        Response::Alerts { reply } => Ok(reply),
        other => Err(unexpected(other)),
    }
}

/// Connect to the daemon's default endpoint and ask for the last few minutes
/// in five-second buckets, with each app's rates if `rates`: one request, one
/// answer, then the connection closes.
pub async fn query_recent(rates: bool) -> Result<RecentReply, ClientError> {
    let stream = transport::connect().await.map_err(connect_error)?;
    query_recent_over(verified(stream)?, rates).await
}

/// Say hello over `stream`, ask for the recent buckets, read the answer. Skips
/// the owner check: tests and in-memory streams only.
pub async fn query_recent_over<S>(stream: S, rates: bool) -> Result<RecentReply, ClientError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut stream = greet_and_send(stream, &Request::Recent { rates }).await?;
    match read_response(&mut stream).await? {
        Response::Recent { reply } => Ok(reply),
        other => Err(unexpected(other)),
    }
}

/// Say hello over `stream`, ask for traffic, read the answer. Skips the owner
/// check: tests and in-memory streams only.
pub async fn query_traffic_over<S>(
    stream: S,
    query: &TrafficQuery,
) -> Result<TrafficReply, ClientError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let request = Request::Traffic {
        query: query.clone(),
    };
    let mut stream = greet_and_send(stream, &request).await?;
    match read_response(&mut stream).await? {
        Response::Traffic { reply } => Ok(reply),
        other => Err(unexpected(other)),
    }
}

/// Ask the daemon for every limit: one request, one answer.
pub async fn query_limits() -> Result<LimitsReply, ClientError> {
    let stream = transport::connect().await.map_err(connect_error)?;
    query_limits_over(verified(stream)?).await
}

/// [`query_limits`] over `stream`, without the owner check: tests only.
pub async fn query_limits_over<S>(stream: S) -> Result<LimitsReply, ClientError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut stream = greet_and_send(stream, &Request::Limits).await?;
    match read_response(&mut stream).await? {
        Response::Limits { reply } => Ok(reply),
        other => Err(unexpected(other)),
    }
}

/// Send one limit change (`SetBlocked`, `SetCap`, `RemoveLimit`, `SetLimitPrompt`). A
/// refusal is [`ClientError::Rejected`] with the daemon's words.
pub async fn change_limits(request: &Request) -> Result<(), ClientError> {
    let stream = transport::connect().await.map_err(connect_error)?;
    change_limits_over(verified(stream)?, request).await
}

/// [`change_limits`] over `stream`, without the owner check: tests only.
pub async fn change_limits_over<S>(stream: S, request: &Request) -> Result<(), ClientError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut stream = greet_and_send(stream, request).await?;
    match read_response(&mut stream).await? {
        Response::Ok => Ok(()),
        other => Err(unexpected(other)),
    }
}

/// Say hello over `stream`, check the daemon's answer, then subscribe.
///
/// Skips the check of who owns the server, so it is for tests and
/// in-memory streams only. Real clients use [`subscribe`] or
/// [`subscribe_at`].
pub async fn subscribe_over<S>(stream: S) -> Result<Subscription<S>, ClientError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let stream = greet_and_send(stream, &Request::Subscribe).await?;
    Ok(Subscription { stream })
}

/// Like [`subscribe_over`], for the connection stream. Skips the owner
/// check: tests and in-memory streams only.
pub async fn subscribe_connections_over<S>(stream: S) -> Result<ConnectionStream<S>, ClientError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let stream = greet_and_send(stream, &Request::SubscribeConnections).await?;
    Ok(ConnectionStream { stream })
}

/// Say hello, check the daemon's answer, then send the subscribe `request`.
async fn greet_and_send<S>(mut stream: S, request: &Request) -> Result<S, ClientError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let hello = Request::Hello {
        protocol: PROTOCOL_VERSION,
    };
    write_frame(&mut stream, &hello)
        .await
        .map_err(frame_error)?;
    match read_response(&mut stream).await? {
        Response::Hello { .. } => {}
        other => return Err(unexpected(other)),
    }
    write_frame(&mut stream, request)
        .await
        .map_err(frame_error)?;
    Ok(stream)
}

impl<S> Subscription<S>
where
    S: AsyncRead + Unpin,
{
    /// Wait for the next snapshot. Fails with
    /// [`ClientError::Disconnected`] once the daemon goes away.
    pub async fn next(&mut self) -> Result<Snapshot, ClientError> {
        match read_response(&mut self.stream).await? {
            Response::Snapshot { snapshot } => Ok(snapshot),
            other => Err(unexpected(other)),
        }
    }
}

impl<S> ConnectionStream<S>
where
    S: AsyncRead + Unpin,
{
    /// Wait for the next frame of connection rows. Fails with
    /// [`ClientError::Disconnected`] once the daemon goes away.
    pub async fn next(&mut self) -> Result<ConnectionsFrame, ClientError> {
        match read_response(&mut self.stream).await? {
            Response::Connections { frame } => Ok(frame),
            other => Err(unexpected(other)),
        }
    }
}

/// Read one response, mapping the daemon's refusals to errors.
async fn read_response<R>(stream: &mut R) -> Result<Response, ClientError>
where
    R: AsyncRead + Unpin,
{
    match read_frame(stream).await.map_err(frame_error)? {
        Response::Error { message } => Err(ClientError::Rejected(message)),
        Response::VersionMismatch {
            protocol,
            daemon_version,
        } => Err(ClientError::VersionMismatch {
            daemon_version,
            daemon_protocol: protocol,
        }),
        other => Ok(other),
    }
}

fn unexpected(response: Response) -> ClientError {
    ClientError::Rejected(format!(
        "unexpected response from the service: {response:?}"
    ))
}

fn connect_error(e: io::Error) -> ClientError {
    if is_not_running(&e) {
        ClientError::NotRunning
    } else {
        ClientError::Frame(e.into())
    }
}

/// No daemon is listening: no endpoint, a refused connection, or (Windows)
/// every pipe instance still busy after the transport's bounded retries.
fn is_not_running(e: &io::Error) -> bool {
    #[cfg(windows)]
    if e.raw_os_error() == Some(windows_sys::Win32::Foundation::ERROR_PIPE_BUSY as i32) {
        return true;
    }
    matches!(
        e.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
    )
}

fn frame_error(e: crate::Error) -> ClientError {
    match e {
        crate::Error::Io(ref io) if is_disconnect(io) => ClientError::Disconnected,
        other => ClientError::Frame(other),
    }
}

/// The daemon closed the connection (EOF, or the OS reporting a dead peer).
fn is_disconnect(e: &io::Error) -> bool {
    // A pipe being closed (`ERROR_NO_DATA`) or already disconnected
    // (`ERROR_PIPE_NOT_CONNECTED`) by the daemon.
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{ERROR_NO_DATA, ERROR_PIPE_NOT_CONNECTED};
        if matches!(e.raw_os_error(), Some(c) if c == ERROR_NO_DATA as i32 || c == ERROR_PIPE_NOT_CONNECTED as i32)
        {
            return true;
        }
    }
    matches!(
        e.kind(),
        io::ErrorKind::UnexpectedEof
            | io::ErrorKind::BrokenPipe
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionAborted
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        read_frame, write_frame, AppStat, ConnectionsFrame, Request, Response, PROTOCOL_VERSION,
    };
    use sluice_core::{AppId, Counter, Rate};
    use tokio::io::{duplex, AsyncWriteExt};

    fn snapshot() -> Snapshot {
        Snapshot {
            unix_ms: 42,
            apps: vec![AppStat {
                app: AppId("a.exe".into()),
                name: "a".into(),
                pids: vec![],
                rate: Rate::default(),
                total: Counter::default(),
            }],
            ..Snapshot::default()
        }
    }

    #[tokio::test]
    async fn hello_and_subscribe_then_next() {
        let (client, mut server) = duplex(4096);
        let srv = tokio::spawn(async move {
            let hello: Request = read_frame(&mut server).await.unwrap();
            assert_eq!(
                hello,
                Request::Hello {
                    protocol: PROTOCOL_VERSION
                }
            );
            let reply = Response::Hello {
                protocol: PROTOCOL_VERSION,
                daemon_version: "9.9.9".into(),
            };
            write_frame(&mut server, &reply).await.unwrap();
            let sub: Request = read_frame(&mut server).await.unwrap();
            assert_eq!(sub, Request::Subscribe);
            let snap = Response::Snapshot {
                snapshot: snapshot(),
            };
            write_frame(&mut server, &snap).await.unwrap();
            server
        });

        let mut sub = subscribe_over(client).await.unwrap();
        assert_eq!(sub.next().await.unwrap(), snapshot());
        drop(srv.await.unwrap());
    }

    fn frame(unix_ms: u64) -> ConnectionsFrame {
        ConnectionsFrame {
            unix_ms,
            rows: Vec::new(),
            omitted: 3,
            untracked: 1,
        }
    }

    #[tokio::test]
    async fn connections_stream_reads_frames() {
        let (client, mut server) = duplex(4096);
        tokio::spawn(async move {
            let hello: Request = read_frame(&mut server).await.unwrap();
            assert_eq!(
                hello,
                Request::Hello {
                    protocol: PROTOCOL_VERSION
                }
            );
            let reply = Response::Hello {
                protocol: PROTOCOL_VERSION,
                daemon_version: "9.9.9".into(),
            };
            write_frame(&mut server, &reply).await.unwrap();
            let sub: Request = read_frame(&mut server).await.unwrap();
            assert_eq!(sub, Request::SubscribeConnections);
            for unix_ms in [1, 2] {
                let msg = Response::Connections {
                    frame: frame(unix_ms),
                };
                write_frame(&mut server, &msg).await.unwrap();
            }
            server.shutdown().await.unwrap();
        });

        let mut stream = subscribe_connections_over(client).await.unwrap();
        assert_eq!(stream.next().await.unwrap(), frame(1));
        assert_eq!(stream.next().await.unwrap(), frame(2));
        let err = stream.next().await.unwrap_err();
        assert!(matches!(err, ClientError::Disconnected), "{err:?}");
    }

    #[tokio::test]
    async fn snapshot_on_a_connection_stream_is_unexpected() {
        let (client, mut server) = duplex(4096);
        tokio::spawn(async move {
            let _: Request = read_frame(&mut server).await.unwrap();
            let reply = Response::Hello {
                protocol: PROTOCOL_VERSION,
                daemon_version: "1.0.0".into(),
            };
            write_frame(&mut server, &reply).await.unwrap();
            let _: Request = read_frame(&mut server).await.unwrap();
            let msg = Response::Snapshot {
                snapshot: snapshot(),
            };
            write_frame(&mut server, &msg).await.unwrap();
        });
        let mut stream = subscribe_connections_over(client).await.unwrap();
        let err = stream.next().await.unwrap_err();
        assert!(matches!(err, ClientError::Rejected(_)), "{err:?}");
    }

    #[tokio::test]
    async fn version_mismatch_maps() {
        let (client, mut server) = duplex(4096);
        tokio::spawn(async move {
            let _: Request = read_frame(&mut server).await.unwrap();
            let reply = Response::VersionMismatch {
                protocol: 7,
                daemon_version: "7.0.0".into(),
            };
            write_frame(&mut server, &reply).await.unwrap();
        });

        let err = subscribe_over(client).await.err().unwrap();
        match &err {
            ClientError::VersionMismatch {
                daemon_version,
                daemon_protocol,
            } => {
                assert_eq!(daemon_version, "7.0.0");
                assert_eq!(*daemon_protocol, 7);
            }
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(
            err.to_string(),
            format!(
                "Sluice service 7.0.0 (protocol 7) does not match this client {} (protocol {}); run the same build of both",
                client_version(),
                PROTOCOL_VERSION
            )
        );
    }

    #[tokio::test]
    async fn history_is_one_request_one_answer() {
        let query = HistoryQuery {
            start: 0,
            end: 120,
            bucket_secs: 60,
            utc_offset_secs: 0,
            app: None,
        };
        let (client, mut server) = duplex(4096);
        let expected = Request::History {
            query: query.clone(),
        };
        let daemon = tokio::spawn(async move {
            let _: Request = read_frame(&mut server).await.unwrap();
            let hello = Response::Hello {
                protocol: PROTOCOL_VERSION,
                daemon_version: "1.0.0".into(),
            };
            write_frame(&mut server, &hello).await.unwrap();
            let got: Request = read_frame(&mut server).await.unwrap();
            assert_eq!(got, expected);
            let reply = Response::History {
                reply: HistoryReply::default(),
            };
            write_frame(&mut server, &reply).await.unwrap();
        });

        let reply = query_history_over(client, &query).await.unwrap();

        assert_eq!(reply, HistoryReply::default());
        daemon.await.unwrap();
    }

    #[tokio::test]
    async fn traffic_is_one_request_one_answer() {
        let query = TrafficQuery {
            start: 0,
            end: 120,
            bucket_secs: 60,
            utc_offset_secs: 0,
            filter: Default::default(),
        };
        let (client, mut server) = duplex(4096);
        let expected = Request::Traffic {
            query: query.clone(),
        };
        let daemon = tokio::spawn(async move {
            let _: Request = read_frame(&mut server).await.unwrap();
            let hello = Response::Hello {
                protocol: PROTOCOL_VERSION,
                daemon_version: "1.0.0".into(),
            };
            write_frame(&mut server, &hello).await.unwrap();
            let got: Request = read_frame(&mut server).await.unwrap();
            assert_eq!(got, expected);
            let reply = Response::Traffic {
                reply: TrafficReply::default(),
            };
            write_frame(&mut server, &reply).await.unwrap();
        });

        let reply = query_traffic_over(client, &query).await.unwrap();

        assert_eq!(reply, TrafficReply::default());
        daemon.await.unwrap();
    }

    #[tokio::test]
    async fn recent_buckets_are_asked_for_and_returned() {
        let (client, mut server) = duplex(4096);
        let daemon = tokio::spawn(async move {
            let _: Request = read_frame(&mut server).await.unwrap();
            let hello = Response::Hello {
                protocol: PROTOCOL_VERSION,
                daemon_version: "1.0.0".into(),
            };
            write_frame(&mut server, &hello).await.unwrap();
            let got: Request = read_frame(&mut server).await.unwrap();
            assert_eq!(got, Request::Recent { rates: true });
            let reply = Response::Recent {
                reply: RecentReply {
                    bucket_secs: 5,
                    from: 100,
                    buckets: vec![],
                    rates: None,
                },
            };
            write_frame(&mut server, &reply).await.unwrap();
        });

        let reply = query_recent_over(client, true).await.unwrap();

        assert_eq!((reply.bucket_secs, reply.from), (5, 100));
        daemon.await.unwrap();
    }

    #[tokio::test]
    async fn history_error_is_rejected() {
        let query = HistoryQuery {
            start: 0,
            end: 0,
            bucket_secs: 60,
            utc_offset_secs: 0,
            app: None,
        };
        let (client, mut server) = duplex(4096);
        tokio::spawn(async move {
            let _: Request = read_frame(&mut server).await.unwrap();
            let hello = Response::Hello {
                protocol: PROTOCOL_VERSION,
                daemon_version: "1.0.0".into(),
            };
            write_frame(&mut server, &hello).await.unwrap();
            let _: Request = read_frame(&mut server).await.unwrap();
            let refusal = Response::Error {
                message: "bad history query".into(),
            };
            write_frame(&mut server, &refusal).await.unwrap();
        });

        let err = query_history_over(client, &query).await.unwrap_err();

        assert!(
            matches!(err, ClientError::Rejected(ref m) if m == "bad history query"),
            "{err:?}"
        );
    }

    /// Greet, expect `want`, answer `reply`.
    async fn answer_once(mut server: tokio::io::DuplexStream, want: Request, reply: Response) {
        let _: Request = read_frame(&mut server).await.unwrap();
        let hello = Response::Hello {
            protocol: PROTOCOL_VERSION,
            daemon_version: "1.0.0".into(),
        };
        write_frame(&mut server, &hello).await.unwrap();
        let got: Request = read_frame(&mut server).await.unwrap();
        assert_eq!(got, want);
        write_frame(&mut server, &reply).await.unwrap();
    }

    #[tokio::test]
    async fn a_change_is_ok_or_carries_the_refusal() {
        let request = Request::SetLimitPrompt { on: false };

        let (client, server) = duplex(4096);
        let daemon = tokio::spawn(answer_once(server, request.clone(), Response::Ok));
        change_limits_over(client, &request).await.unwrap();
        daemon.await.unwrap();

        let (client, server) = duplex(4096);
        let refusal = Response::Error {
            message: "no".into(),
        };
        let daemon = tokio::spawn(answer_once(server, request.clone(), refusal));
        let err = change_limits_over(client, &request).await.unwrap_err();
        assert!(
            matches!(err, ClientError::Rejected(ref m) if m == "no"),
            "{err:?}"
        );
        daemon.await.unwrap();
    }

    #[tokio::test]
    async fn the_limits_are_read() {
        let reply = LimitsReply {
            profiles: Vec::new(),
            network: None,
            own_network: None,
            rules: Vec::new(),
            block_new: false,
            block_new_from: None,
            lockdown: false,
            lockdown_state: sluice_core::Lockdown::Off,
            prompt: false,
            problem: None,
            cap_problem: None,
        };
        let (client, server) = duplex(4096);
        let daemon = tokio::spawn(answer_once(
            server,
            Request::Limits,
            Response::Limits {
                reply: reply.clone(),
            },
        ));
        assert_eq!(query_limits_over(client).await.unwrap(), reply);
        daemon.await.unwrap();
    }

    #[tokio::test]
    async fn server_eof_is_disconnected() {
        // Closed before replying to Hello.
        let (client, server) = duplex(4096);
        drop(server);
        let err = subscribe_over(client).await.err().unwrap();
        assert!(matches!(err, ClientError::Disconnected), "{err:?}");

        // Closed after subscribing.
        let (client, mut server) = duplex(4096);
        tokio::spawn(async move {
            let _: Request = read_frame(&mut server).await.unwrap();
            let reply = Response::Hello {
                protocol: PROTOCOL_VERSION,
                daemon_version: "1.0.0".into(),
            };
            write_frame(&mut server, &reply).await.unwrap();
            let _: Request = read_frame(&mut server).await.unwrap();
            server.shutdown().await.unwrap();
        });
        let mut sub = subscribe_over(client).await.unwrap();
        let err = sub.next().await.unwrap_err();
        assert!(matches!(err, ClientError::Disconnected), "{err:?}");
    }

    /// Writing to a pipe the daemon closed fails with these, not EOF.
    #[cfg(windows)]
    #[test]
    fn closed_pipe_errors_are_disconnected() {
        for code in [232, 233] {
            let err = frame_error(crate::Error::Io(io::Error::from_raw_os_error(code)));
            assert!(matches!(err, ClientError::Disconnected), "{code}: {err:?}");
        }
    }

    #[test]
    fn owner_check_verdicts() {
        assert!(trust_verdict(Ok(true)).is_ok());
        assert!(matches!(
            trust_verdict(Ok(false)),
            Err(ClientError::Untrusted)
        ));
        // Fail closed on errors that are not a closed pipe.
        let denied = io::Error::from(io::ErrorKind::PermissionDenied);
        assert!(matches!(
            trust_verdict(Err(denied)),
            Err(ClientError::Untrusted)
        ));
        let closed = [
            io::Error::from(io::ErrorKind::BrokenPipe),
            io::Error::from(io::ErrorKind::ConnectionReset),
        ];
        for err in closed {
            let verdict = trust_verdict(Err(err));
            assert!(
                matches!(verdict, Err(ClientError::Disconnected)),
                "{verdict:?}"
            );
        }
    }

    /// The pipe's own codes for a closed pipe count as a lost connection.
    #[cfg(windows)]
    #[test]
    fn owner_check_on_a_closed_pipe_is_disconnected() {
        for code in [109, 232, 233] {
            let verdict = trust_verdict(Err(io::Error::from_raw_os_error(code)));
            assert!(
                matches!(verdict, Err(ClientError::Disconnected)),
                "{code}: {verdict:?}"
            );
        }
    }

    #[tokio::test]
    async fn rejected_maps() {
        let (client, mut server) = duplex(4096);
        tokio::spawn(async move {
            let _: Request = read_frame(&mut server).await.unwrap();
            let reply = Response::Error {
                message: "too many clients".into(),
            };
            write_frame(&mut server, &reply).await.unwrap();
        });

        let err = subscribe_over(client).await.err().unwrap();
        assert!(
            matches!(&err, ClientError::Rejected(m) if m == "too many clients"),
            "{err:?}"
        );
    }

    #[tokio::test]
    async fn error_after_subscribe_is_rejected() {
        let (client, mut server) = duplex(4096);
        tokio::spawn(async move {
            let _: Request = read_frame(&mut server).await.unwrap();
            let reply = Response::Hello {
                protocol: PROTOCOL_VERSION,
                daemon_version: "1.0.0".into(),
            };
            write_frame(&mut server, &reply).await.unwrap();
            let _: Request = read_frame(&mut server).await.unwrap();
            let err = Response::Error {
                message: "bad".into(),
            };
            write_frame(&mut server, &err).await.unwrap();
        });
        let mut sub = subscribe_over(client).await.unwrap();
        let err = sub.next().await.unwrap_err();
        assert!(
            matches!(&err, ClientError::Rejected(m) if m == "bad"),
            "{err:?}"
        );
    }

    #[tokio::test]
    async fn connect_to_missing_endpoint_is_not_running() {
        let unique = format!(
            "sluice-test-missing-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        #[cfg(windows)]
        let endpoint = format!(r"\\.\pipe\{unique}");
        #[cfg(unix)]
        let endpoint = std::env::temp_dir()
            .join(unique)
            .to_string_lossy()
            .into_owned();

        let err = subscribe_at(&endpoint).await.err().unwrap();
        assert!(matches!(err, ClientError::NotRunning), "{err:?}");
    }

    /// A pipe that an ordinary user made (a squatter, while `sluiced` is
    /// down) is refused before anything is sent or read. An elevated run
    /// (CI) skips the assertion: there the test's own pipe belongs to
    /// Administrators and is trusted by design.
    #[cfg(windows)]
    #[tokio::test]
    async fn pipe_owned_by_a_user_is_untrusted() {
        use tokio::net::windows::named_pipe::ServerOptions;

        let endpoint = format!(
            r"\\.\pipe\sluice-test-squatter-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let _squatter = ServerOptions::new()
            .first_pipe_instance(true)
            .create(&endpoint)
            .unwrap();
        if crate::transport::is_elevated().unwrap() {
            eprintln!("skipped: an elevated test's pipe belongs to Administrators");
            return;
        }

        let err = tokio::time::timeout(std::time::Duration::from_secs(5), subscribe_at(&endpoint))
            .await
            .expect("the client waited on the squatter instead of refusing it")
            .err()
            .unwrap();
        assert!(matches!(err, ClientError::Untrusted), "{err:?}");
        assert_eq!(
            err.to_string(),
            "Another program is using Sluice's connection; restart sluiced as administrator"
        );
    }
}
