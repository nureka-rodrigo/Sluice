//! Messages between `sluiced` and its clients (GUI, CLI), and their framing.
//!
//! Frame = 4-byte little-endian body length + JSON body. JSON keeps the
//! protocol easy to debug; switch to MessagePack later if size matters.
//! The daemon validates every frame: a client is never trusted.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sluice_core::{AppId, Counter, LimitRule, Pid, Rate};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub mod client;
pub mod transport;

pub const PROTOCOL_VERSION: u32 = 2;

/// Largest frame body accepted, to stop a bad client from forcing a huge
/// allocation in the privileged daemon.
pub const MAX_FRAME: usize = 1 << 20;

/// Largest request frame the daemon accepts. Requests are small; this
/// keeps a slot from holding a `MAX_FRAME` buffer.
pub const MAX_REQUEST_FRAME: usize = 64 << 10;

/// Named pipe of the daemon on Windows.
#[cfg(windows)]
pub const PIPE_NAME: &str = r"\\.\pipe\sluice";

/// Unix socket of the daemon on Linux.
#[cfg(unix)]
pub const SOCKET_PATH: &str = "/run/sluice/sluiced.sock";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Request {
    Hello {
        protocol: u32,
    },
    /// One snapshot of current rates.
    Snapshot,
    /// Stream a snapshot every second until the connection closes.
    ///
    /// Subscribe-only: after this request the connection is one-way, daemon
    /// to client. The daemon treats any further bytes from the client as a
    /// protocol violation and drops the connection.
    Subscribe,
    SetLimit {
        rule: LimitRule,
    },
    RemoveLimit {
        app: AppId,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Response {
    Hello {
        protocol: u32,
        daemon_version: String,
    },
    /// The client's protocol differs from the daemon's. Carries the daemon's
    /// protocol and version so the client can tell the user what to update.
    VersionMismatch {
        protocol: u32,
        daemon_version: String,
    },
    Snapshot {
        snapshot: Snapshot,
    },
    Ok,
    Error {
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Snapshot {
    pub unix_ms: u64,
    pub apps: Vec<AppStat>,
    /// Highest rates since local midnight.
    pub peak_today: PeakToday,
    /// Bytes moved by every app since `sluiced` started, including apps
    /// that have left `apps`.
    pub session_total: Counter,
    /// The daemon's own footprint.
    pub daemon: DaemonStats,
}

/// A rate peak and when it happened.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Peak {
    pub bps: u64,
    /// Unix time of the peak in milliseconds; 0 means no peak yet.
    pub unix_ms: u64,
}

/// Download and upload peaks in bytes per second since local midnight;
/// `unix_ms` 0 means none yet.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct PeakToday {
    pub down: Peak,
    pub up: Peak,
}

/// Resource use of `sluiced` itself.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct DaemonStats {
    pub mem_bytes: u64,
    /// CPU use of the daemon process over the last tick, in percent of the
    /// whole machine (all logical CPUs), clamped to 0-100.
    pub cpu_pct: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppStat {
    pub app: AppId,
    pub name: String,
    pub pids: Vec<Pid>,
    pub rate: Rate,
    /// Bytes since `sluiced` started.
    pub total: Counter,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("frame of {0} bytes exceeds the size limit")]
    TooLarge(usize),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Serialise `msg` into one length-prefixed frame.
pub fn encode<T: Serialize>(msg: &T) -> Result<Vec<u8>> {
    let body = serde_json::to_vec(msg)?;
    if body.len() > MAX_FRAME {
        return Err(Error::TooLarge(body.len()));
    }
    let len = u32::try_from(body.len()).map_err(|_| Error::TooLarge(body.len()))?;
    let mut frame = Vec::with_capacity(4 + body.len());
    frame.extend_from_slice(&len.to_le_bytes());
    frame.extend_from_slice(&body);
    Ok(frame)
}

pub async fn write_frame<W, T>(w: &mut W, msg: &T) -> Result<()>
where
    W: AsyncWrite + Unpin,
    T: Serialize,
{
    w.write_all(&encode(msg)?).await?;
    w.flush().await?;
    Ok(())
}

/// Read one frame of at most [`MAX_FRAME`] bytes.
pub async fn read_frame<R, T>(r: &mut R) -> Result<T>
where
    R: AsyncRead + Unpin,
    T: DeserializeOwned,
{
    read_frame_limited(r, MAX_FRAME).await
}

/// Read one frame of at most `limit` bytes; a longer one fails with
/// [`Error::TooLarge`] before its body is read.
pub async fn read_frame_limited<R, T>(r: &mut R, limit: usize) -> Result<T>
where
    R: AsyncRead + Unpin,
    T: DeserializeOwned,
{
    let mut len = [0u8; 4];
    r.read_exact(&mut len).await?;
    let len = u32::from_le_bytes(len) as usize;
    if len > limit {
        return Err(Error::TooLarge(len));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body).await?;
    Ok(serde_json::from_slice(&body)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn request_round_trips_through_a_frame() {
        let (mut a, mut b) = tokio::io::duplex(1024);
        let sent = Request::SetLimit {
            rule: LimitRule {
                app: AppId(r"C:\Program Files\Steam\steam.exe".into()),
                up_bps: Some(125_000),
                down_bps: None,
                blocked: false,
            },
        };

        write_frame(&mut a, &sent).await.unwrap();
        let got: Request = read_frame(&mut b).await.unwrap();

        assert_eq!(got, sent);
    }

    #[tokio::test]
    async fn oversized_length_prefix_is_rejected() {
        let (mut a, mut b) = tokio::io::duplex(64);
        let len = u32::try_from(MAX_FRAME + 1).unwrap();
        a.write_all(&len.to_le_bytes()).await.unwrap();

        let err = read_frame::<_, Request>(&mut b).await.unwrap_err();

        assert!(matches!(err, Error::TooLarge(n) if n == MAX_FRAME + 1));
    }

    #[tokio::test]
    async fn version_mismatch_round_trips_through_a_frame() {
        let (mut a, mut b) = tokio::io::duplex(1024);
        let sent = Response::VersionMismatch {
            protocol: PROTOCOL_VERSION,
            daemon_version: "1.2.3".into(),
        };

        write_frame(&mut a, &sent).await.unwrap();
        let got: Response = read_frame(&mut b).await.unwrap();

        assert_eq!(got, sent);
        let json = serde_json::to_string(&sent).unwrap();
        assert_eq!(
            json,
            r#"{"type":"version_mismatch","protocol":2,"daemon_version":"1.2.3"}"#
        );
    }

    #[tokio::test]
    async fn snapshot_v2_round_trips() {
        let sent = Response::Snapshot {
            snapshot: Snapshot {
                unix_ms: 1_700_000_000_000,
                apps: Vec::new(),
                peak_today: PeakToday {
                    down: Peak {
                        bps: 5_000_000,
                        unix_ms: 1_699_999_999_000,
                    },
                    up: Peak {
                        bps: 250_000,
                        unix_ms: 1_699_999_998_000,
                    },
                },
                session_total: Counter { up: 111, down: 222 },
                daemon: DaemonStats {
                    mem_bytes: 24_000_000,
                    cpu_pct: 0.5,
                },
            },
        };
        let (mut a, mut b) = tokio::io::duplex(1024);

        write_frame(&mut a, &sent).await.unwrap();
        let got: Response = read_frame(&mut b).await.unwrap();

        assert_eq!(got, sent);
        let json = serde_json::to_value(&sent).unwrap();
        let snapshot = &json["snapshot"];
        assert!(snapshot.get("peak_today").is_some());
        assert!(snapshot.get("session_total").is_some());
        assert!(snapshot.get("daemon").is_some());
    }

    #[test]
    fn json_uses_snake_case_type_tags() {
        let json = serde_json::to_string(&Request::Snapshot).unwrap();
        assert_eq!(json, r#"{"type":"snapshot"}"#);
    }
}
