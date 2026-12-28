//! Messages between `sluiced` and its clients (GUI, CLI), and their framing.
//!
//! Frame = 4-byte little-endian body length + JSON body. JSON keeps the
//! protocol easy to debug; switch to MessagePack later if size matters.
//! The daemon validates every frame: a client is never trusted.

use std::net::IpAddr;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sluice_core::{AppId, Counter, Limit, Lockdown, Pid, Quota, Rate, Schedule};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub mod client;
pub mod transport;

pub const PROTOCOL_VERSION: u32 = 19;

/// Most connection rows one [`ConnectionsFrame`] carries; the rest are
/// counted in `omitted`.
pub const MAX_CONNECTION_ROWS: usize = 2_000;

/// Largest frame body accepted or sent. Sized so a full
/// [`MAX_CONNECTION_ROWS`] frame of worst-case rows (about 2.2 MB) fits;
/// requests are held to the much smaller [`MAX_REQUEST_FRAME`], so this does
/// not let a client force a big allocation in the privileged daemon.
pub const MAX_FRAME: usize = 4 << 20;

/// Largest request frame the daemon accepts. Requests are small; this
/// keeps a slot from holding a `MAX_FRAME` buffer.
pub const MAX_REQUEST_FRAME: usize = 64 << 10;

/// Named pipe of the daemon on Windows.
#[cfg(windows)]
pub const PIPE_NAME: &str = r"\\.\pipe\sluice";

/// Unix socket of the daemon on Linux.
#[cfg(unix)]
pub const SOCKET_PATH: &str = "/run/sluice/sluiced.sock";
/// There while everything is cut off, also with the daemon stopped. Gone after
/// a restart of the PC, like the rules themselves, which only root may read.
#[cfg(unix)]
pub const LOCKDOWN_MARK: &str = "/run/sluice/lockdown";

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
    /// Stream a [`ConnectionsFrame`] every second until the connection
    /// closes.
    ///
    /// One-way after the request, like [`Request::Subscribe`]: any further
    /// bytes from the client are a protocol violation.
    SubscribeConnections,
    /// Usage history, as buckets and per-app totals. One request, one
    /// [`Response::History`]; the connection stays usable afterwards.
    History {
        query: HistoryQuery,
    },
    /// Traffic analytics: buckets plus per-app, per-host and per-type usage
    /// for a window, optionally filtered. One request, one
    /// [`Response::Traffic`]; the connection stays usable afterwards.
    Traffic {
        query: TrafficQuery,
    },
    /// The alerts numbered above `after`. One request, one
    /// [`Response::Alerts`]; the connection stays usable afterwards.
    Alerts {
        after: i64,
    },
    /// Total traffic of the last few minutes in five-second buckets, from
    /// memory. One request, one [`Response::Recent`]; the connection stays
    /// usable afterwards.
    Recent {
        /// Also each app's rates. They are many numbers and a window needs
        /// them once, as every snapshot after that brings the next.
        rates: bool,
    },
    /// Block an app, or lift its block. Its cap is left as it is. Answered
    /// with [`Response::Ok`] or [`Response::Error`]. Needs an elevated caller
    /// while the prompt is on.
    SetBlocked {
        app: AppId,
        blocked: bool,
    },
    /// Cap an app's upload in bytes per second, or lift its cap. Its block is
    /// left as it is. Answered like [`Request::SetBlocked`].
    SetCap {
        app: AppId,
        up_bps: Option<u64>,
    },
    /// Set when an app's block and cap are in force, or `None` for always.
    /// The app must have one already. Answered like [`Request::SetBlocked`].
    SetSchedule {
        app: AppId,
        schedule: Option<Schedule>,
    },
    /// Set how much an app uses before its block and cap apply, or `None` for
    /// nothing. Answered like [`Request::SetSchedule`].
    SetQuota {
        app: AppId,
        quota: Option<Quota>,
    },
    /// Hold an app to exactly this: block, cap, times and amount in one
    /// change. One without a block or a cap removes the limit. Answered like
    /// [`Request::SetBlocked`].
    SetLimit {
        app: AppId,
        limit: Limit,
    },
    /// Cut every program off from the network, or restore it. Answered like
    /// [`Request::SetBlocked`].
    SetLockdown {
        on: bool,
    },
    /// Block programs when they first go online, or stop doing that. Answered
    /// like [`Request::SetBlocked`].
    SetBlockNew {
        on: bool,
    },
    /// Keep the limits of now as a profile. Answered like
    /// [`Request::SetBlocked`], as are the three below.
    SaveProfile {
        name: String,
    },
    /// Make the limits those of a profile.
    ApplyProfile {
        name: String,
    },
    DeleteProfile {
        name: String,
    },
    /// Switch to the profile when the network of now is joined, or stop.
    BindProfile {
        name: String,
        here: bool,
    },
    /// Mark the network of now as one of the user's own, where new devices
    /// raise an alert, or no longer. Answered with [`Response::Ok`] or
    /// [`Response::Error`]. Never needs an elevated caller.
    SetOwnNetwork {
        own: bool,
    },
    /// Lift an app's block and cap. Answered like [`Request::SetBlocked`].
    RemoveLimit {
        app: AppId,
    },
    /// Every limit and whether changes need admin approval. One request, one
    /// [`Response::Limits`].
    Limits,
    /// Switch admin approval for limit changes on or off. Always needs an
    /// elevated caller.
    SetLimitPrompt {
        on: bool,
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
    Connections {
        frame: ConnectionsFrame,
    },
    History {
        reply: HistoryReply,
    },
    Traffic {
        reply: TrafficReply,
    },
    Alerts {
        reply: AlertsReply,
    },
    Recent {
        reply: RecentReply,
    },
    Limits {
        reply: LimitsReply,
    },
    Ok,
    Error {
        message: String,
    },
}

/// One app's limit and whether it is working.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LimitStatus {
    /// The executable path.
    pub app: String,
    pub name: String,
    pub blocked: bool,
    /// Upload cap in bytes per second.
    pub up_bps: Option<u64>,
    /// The block is in effect now. A stored block can fail to be.
    pub active: bool,
    /// The cap is in effect now, at this rate.
    pub cap_active: bool,
    /// When the limit is in force. `None` is always.
    pub schedule: Option<Schedule>,
    /// Its schedule or its quota says it is not in force now.
    pub waiting: bool,
    /// How much the app uses before the limit applies.
    pub quota: Option<Quota>,
    /// What it has used of the quota's day or month, in bytes. 0 without one.
    pub used: u64,
    /// Sluice blocked it for being new, and the user has not chosen since.
    pub for_new: bool,
}

/// A saved set of limits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileInfo {
    pub name: String,
    /// How many programs it limits.
    pub apps: u32,
    /// The network it is switched to on, by name.
    pub network: Option<String>,
}

/// The answer to [`Request::Limits`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LimitsReply {
    pub rules: Vec<LimitStatus>,
    /// Saved sets of limits, by name.
    pub profiles: Vec<ProfileInfo>,
    /// The name of the network this PC is on.
    pub network: Option<String>,
    /// Whether the user marked it as their own. `None` without a network, and
    /// where the system marks them itself.
    pub own_network: Option<bool>,
    /// Programs are blocked when they first go online.
    pub block_new: bool,
    /// Unix seconds from which they are, while the quiet day after a fresh
    /// install lasts.
    pub block_new_from: Option<i64>,
    /// The user has cut everything off.
    pub lockdown: bool,
    /// What is cut off now. It can differ from `lockdown` when a change
    /// failed.
    pub lockdown_state: Lockdown,
    /// Changes need admin approval.
    pub prompt: bool,
    /// Why no block works on this PC now, as text for the user.
    pub problem: Option<String>,
    /// Why no upload cap works on this PC now.
    pub cap_problem: Option<String>,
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
    /// How many connections are open now; the rows are on the connection
    /// stream.
    pub connections: ConnectionCounts,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertKind {
    /// A program's first internet traffic.
    NewApp,
    /// Far more upload than the app usually does.
    UnusualUpload,
    /// A DNS server nobody had set here before.
    DnsChanged,
    /// A proxy a user had not had before.
    ProxyChanged,
    /// A new line in the hosts file.
    HostsChanged,
    /// A device not seen on a private network before.
    NewDevice,
}

/// Something worth telling the user about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alert {
    /// Rises with each alert and is never used again, until the history is
    /// deleted and the count starts over.
    pub id: i64,
    /// Unix seconds.
    pub at: i64,
    pub kind: AlertKind,
    /// The executable's path when the alert was raised.
    pub app: String,
    pub name: String,
    /// Bytes uploaded, for an unusual upload, else 0.
    pub bytes: u64,
}

/// The answer to [`Request::Alerts`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AlertsReply {
    /// The oldest of those asked for, at most 100, oldest first.
    pub alerts: Vec<Alert>,
    /// The number of the newest alert there is, or 0 with none. Ask again
    /// after the last one until its number is this. Below the number asked
    /// after means the count started over.
    pub latest: i64,
}

/// What usage history to read. The daemon validates it and answers with an
/// error, never a huge reply, for a query it will not run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryQuery {
    /// Unix seconds.
    pub start: i64,
    /// Unix seconds.
    pub end: i64,
    /// Bucket length in seconds: a multiple of 60, and from one day up a
    /// multiple of 86,400 (those buckets are local days).
    pub bucket_secs: i64,
    /// The client's local time minus UTC, in seconds. Day buckets follow it.
    pub utc_offset_secs: i64,
    /// Narrow the buckets (not the per-app list) to one app.
    #[serde(default)]
    pub app: Option<AppId>,
}

/// Bytes moved in one bucket, all apps (or the one asked for).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryBucket {
    /// Unix seconds; a day bucket starts at local midnight.
    pub start: i64,
    pub up: i64,
    pub down: i64,
}

/// Bytes one app moved over the whole range. An empty `app` is the "Other"
/// row that folds the apps past the cap.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryApp {
    pub app: String,
    pub name: String,
    pub up: i64,
    pub down: i64,
}

/// The answer to [`Request::History`]. Every bucket from `start` on is
/// present, empty ones as zeros. Without an app filter the per-app totals add
/// up to the buckets.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct HistoryReply {
    pub buckets: Vec<HistoryBucket>,
    /// Busiest first.
    pub apps: Vec<HistoryApp>,
}

/// Narrow a traffic query. Empty lists mean no filter; entries within a list
/// are alternatives and the lists combine with AND. Each usage list in the
/// reply leaves out its own dimension's filter, so more rows can be added.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TrafficFilter {
    /// App ids (executable paths).
    #[serde(default)]
    pub apps: Vec<String>,
    /// Host names as the reply lists them.
    #[serde(default)]
    pub hosts: Vec<String>,
    /// Traffic type labels as the reply lists them.
    #[serde(default)]
    pub kinds: Vec<String>,
    #[serde(default)]
    pub scope: Option<Scope>,
}

/// What traffic to read. The daemon validates it and answers with an error,
/// never a huge reply, for a query it will not run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrafficQuery {
    /// Unix seconds.
    pub start: i64,
    /// Unix seconds.
    pub end: i64,
    /// Wanted bucket length in seconds: a multiple of 60. The daemon raises
    /// it to the resolution of the data that holds the window (an hour, a
    /// day) and says so in [`TrafficReply::bucket_secs`].
    pub bucket_secs: i64,
    /// The client's local time minus UTC, in seconds. Day buckets follow it.
    pub utc_offset_secs: i64,
    #[serde(default)]
    pub filter: TrafficFilter,
}

/// Bytes in each direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ByteTotals {
    pub up: i64,
    pub down: i64,
}

/// WAN and LAN split of a window. `unclassified` is bytes no flow
/// accounted for, so no address to judge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ScopeTotals {
    pub internet: ByteTotals,
    pub local: ByteTotals,
    pub unclassified: ByteTotals,
}

/// Bytes moved to one remote host over the window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrafficHost {
    /// DNS name if one was seen, else the IP. "(not attributed)" and
    /// "Other hosts" are not real hosts.
    pub host: String,
    /// The last address seen behind the name, for a named host on the
    /// internet. History from before protocol 18 has none.
    pub ip: Option<IpAddr>,
    /// The internet as soon as any of its bytes went there. None where no
    /// flow accounted for them.
    pub scope: Option<Scope>,
    /// The app that moved the most bytes to it (empty when unknown).
    pub top_app: String,
    pub top_app_name: String,
    pub up: i64,
    pub down: i64,
}

/// Bytes moved over one kind of traffic ("HTTPS", "DNS", "Other", ...).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrafficKind {
    pub kind: String,
    pub up: i64,
    pub down: i64,
}

/// The answer to [`Request::Traffic`]. Every bucket from `start` on is
/// present, empty ones as zeros. Without filters the buckets, each list and
/// the scope totals add up to the same number.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TrafficReply {
    /// The bucket length used, at least what was asked.
    pub bucket_secs: i64,
    pub buckets: Vec<HistoryBucket>,
    /// Busiest first.
    pub apps: Vec<HistoryApp>,
    pub hosts: Vec<TrafficHost>,
    pub kinds: Vec<TrafficKind>,
    pub scopes: ScopeTotals,
    /// The same traffic app by app over time. With every filter the streams
    /// add up to `buckets`.
    pub streams: Vec<TrafficStream>,
}

/// One app's bytes in every bucket of a [`TrafficReply`]. The busiest apps
/// have one each, and the last, with an empty path, is all the others.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TrafficStream {
    pub app: String,
    pub name: String,
    pub up: Vec<i64>,
    pub down: Vec<i64>,
}

/// One app's rates at each time in [`RecentRates::at`], in bytes per second.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppRates {
    pub app: AppId,
    pub name: String,
    pub up: Vec<u64>,
    pub down: Vec<u64>,
}

/// Each app's rates over the last minutes, one value a second.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RecentRates {
    /// Unix milliseconds, oldest first.
    pub at: Vec<u64>,
    /// Busiest first. If there were too many, the last has an empty path and
    /// is the rest of them together.
    pub apps: Vec<AppRates>,
}

/// The answer to [`Request::Recent`]: total traffic in fine buckets, up to
/// and including the one still filling. Quiet buckets are present as zeros.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RecentReply {
    /// Length of every bucket, in seconds.
    pub bucket_secs: i64,
    /// When the service began to count, in unix seconds. No bucket ends
    /// before it: earlier time was not watched, which is not the same as quiet.
    pub from: i64,
    pub buckets: Vec<HistoryBucket>,
    /// Only when asked for.
    pub rates: Option<RecentRates>,
}

/// Open connections now. Listeners are listed on the connection stream but
/// not counted here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ConnectionCounts {
    pub total: u32,
    /// Distinct apps that own at least one counted connection.
    pub apps: u32,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    Tcp,
    Udp,
}

/// Where the remote end is: the internet, or the local network (private,
/// link-local, unique-local, CGNAT `100.64.0.0/10`, multicast, broadcast).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Internet,
    Local,
}

/// TCP states as the OS reports them, plus two for rows that have none.
/// `TIME_WAIT` is never listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnState {
    Established,
    SynSent,
    SynReceived,
    FinWait1,
    FinWait2,
    CloseWait,
    Closing,
    LastAck,
    /// A bound port waiting for peers (TCP listener or UDP socket).
    Listening,
    /// A UDP flow that has carried traffic.
    Open,
    /// Gone from the OS table; kept briefly so it fades out.
    Closed,
}

/// One row of the Connections screen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Connection {
    pub app: AppId,
    pub name: String,
    pub pid: Pid,
    pub transport: Transport,
    pub state: ConnState,
    pub local_port: u16,
    /// `None` for listeners.
    pub remote_ip: Option<IpAddr>,
    /// `None` for listeners.
    pub remote_port: Option<u16>,
    /// Name from Windows DNS events, when one is known. `None` for
    /// listeners.
    pub host: Option<String>,
    /// `None` for listeners.
    pub scope: Option<Scope>,
    /// Bytes per second over the last tick.
    pub rate: Rate,
    pub first_seen_ms: u64,
    /// The connection was already open when `sluiced` started.
    pub before_start: bool,
}

/// All connection rows at one instant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConnectionsFrame {
    pub unix_ms: u64,
    /// At most [`MAX_CONNECTION_ROWS`] rows.
    pub rows: Vec<Connection>,
    /// Rows left out of this frame: those cut by the [`MAX_CONNECTION_ROWS`]
    /// cap, and those the daemon drops to keep the frame within `MAX_FRAME`.
    pub omitted: u32,
    /// Packets of flows the full flow table could not hold this tick, plus
    /// rows the tracker had no room for: a full-table signal, not a count of
    /// flows.
    pub untracked: u32,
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
        let sent = Request::SetCap {
            app: AppId(r"C:\Program Files\Steam\steam.exe".into()),
            up_bps: Some(125_000),
        };

        write_frame(&mut a, &sent).await.unwrap();
        let got: Request = read_frame(&mut b).await.unwrap();

        assert_eq!(got, sent);
    }

    #[tokio::test]
    async fn limit_messages_round_trip() {
        let (mut a, mut b) = tokio::io::duplex(4096);
        for sent in [
            Request::Limits,
            Request::SetLimitPrompt { on: false },
            Request::SetBlocked {
                app: AppId(r"c:\a.exe".into()),
                blocked: true,
            },
            Request::SetCap {
                app: AppId(r"c:\a.exe".into()),
                up_bps: None,
            },
            Request::RemoveLimit {
                app: AppId(r"c:\a.exe".into()),
            },
        ] {
            write_frame(&mut a, &sent).await.unwrap();
            let got: Request = read_frame(&mut b).await.unwrap();
            assert_eq!(got, sent);
        }
        let sent = Response::Limits {
            reply: LimitsReply {
                profiles: Vec::new(),
                network: None,
                own_network: None,
                rules: vec![LimitStatus {
                    app: r"c:\a.exe".into(),
                    name: "a".into(),
                    blocked: true,
                    up_bps: Some(125_000),
                    active: false,
                    cap_active: true,
                    schedule: Some(Schedule {
                        from: 1320,
                        to: 360,
                        days: 0x7f,
                    }),
                    waiting: false,
                    quota: Some(Quota {
                        bytes: 5_000_000_000,
                        period: sluice_core::Period::Month,
                    }),
                    used: 7,
                    for_new: false,
                }],
                block_new: true,
                block_new_from: None,
                lockdown: true,
                lockdown_state: Lockdown::Partial,
                prompt: true,
                problem: Some("off".into()),
                cap_problem: Some("no scheduler".into()),
            },
        };
        write_frame(&mut a, &sent).await.unwrap();
        let got: Response = read_frame(&mut b).await.unwrap();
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

    #[test]
    fn alerts_json() {
        assert_eq!(
            serde_json::to_string(&Request::Alerts { after: 3 }).unwrap(),
            r#"{"type":"alerts","after":3}"#
        );
        let reply = Response::Alerts {
            reply: AlertsReply {
                alerts: vec![Alert {
                    id: 4,
                    at: 5,
                    kind: AlertKind::UnusualUpload,
                    app: "a.exe".into(),
                    name: "A".into(),
                    bytes: 6,
                }],
                latest: 4,
            },
        };
        let json = r#"{"type":"alerts","reply":{"alerts":[{"id":4,"at":5,"kind":"unusual_upload","app":"a.exe","name":"A","bytes":6}],"latest":4}}"#;
        assert_eq!(serde_json::to_string(&reply).unwrap(), json);
        assert_eq!(serde_json::from_str::<Response>(json).unwrap(), reply);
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
            r#"{"type":"version_mismatch","protocol":19,"daemon_version":"1.2.3"}"#
        );
    }

    #[tokio::test]
    async fn snapshot_v3_round_trips() {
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
                connections: ConnectionCounts { total: 42, apps: 7 },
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
        assert_eq!(snapshot["connections"]["total"], 42);
        assert_eq!(snapshot["connections"]["apps"], 7);
    }

    #[test]
    fn json_uses_snake_case_type_tags() {
        let json = serde_json::to_string(&Request::Snapshot).unwrap();
        assert_eq!(json, r#"{"type":"snapshot"}"#);
    }

    #[test]
    fn history_json() {
        let request = Request::History {
            query: HistoryQuery {
                start: 100,
                end: 200,
                bucket_secs: 60,
                utc_offset_secs: 19_800,
                app: None,
            },
        };
        assert_eq!(
            serde_json::to_string(&request).unwrap(),
            r#"{"type":"history","query":{"start":100,"end":200,"bucket_secs":60,"utc_offset_secs":19800,"app":null}}"#
        );
        // `app` may be left out.
        let parsed: Request = serde_json::from_str(
            r#"{"type":"history","query":{"start":100,"end":200,"bucket_secs":60,"utc_offset_secs":19800}}"#,
        )
        .unwrap();
        assert_eq!(parsed, request);
    }

    #[tokio::test]
    async fn history_reply_round_trips_through_a_frame() {
        let sent = Response::History {
            reply: HistoryReply {
                buckets: vec![HistoryBucket {
                    start: 100,
                    up: 1,
                    down: 2,
                }],
                apps: vec![HistoryApp {
                    app: r"C:.exe".into(),
                    name: "A".into(),
                    up: 1,
                    down: 2,
                }],
            },
        };
        let (mut a, mut b) = tokio::io::duplex(1024);

        write_frame(&mut a, &sent).await.unwrap();
        let got: Response = read_frame(&mut b).await.unwrap();

        assert_eq!(got, sent);
    }

    #[test]
    fn traffic_json() {
        let request = Request::Traffic {
            query: TrafficQuery {
                start: 100,
                end: 200,
                bucket_secs: 60,
                utc_offset_secs: 0,
                filter: TrafficFilter {
                    hosts: vec!["cdn.example.com".into()],
                    scope: Some(Scope::Local),
                    ..TrafficFilter::default()
                },
            },
        };
        assert_eq!(
            serde_json::to_string(&request).unwrap(),
            r#"{"type":"traffic","query":{"start":100,"end":200,"bucket_secs":60,"utc_offset_secs":0,"filter":{"apps":[],"hosts":["cdn.example.com"],"kinds":[],"scope":"local"}}}"#
        );
        // The filter may be left out entirely.
        let parsed: Request = serde_json::from_str(
            r#"{"type":"traffic","query":{"start":1,"end":2,"bucket_secs":60,"utc_offset_secs":0}}"#,
        )
        .unwrap();
        let Request::Traffic { query } = parsed else {
            panic!("expected a traffic request");
        };
        assert_eq!(query.filter, TrafficFilter::default());
    }

    #[tokio::test]
    async fn traffic_reply_round_trips_through_a_frame() {
        let sent = Response::Traffic {
            reply: TrafficReply {
                bucket_secs: 3_600,
                buckets: vec![HistoryBucket {
                    start: 100,
                    up: 1,
                    down: 2,
                }],
                apps: vec![HistoryApp {
                    app: "a.exe".into(),
                    name: "A".into(),
                    up: 1,
                    down: 2,
                }],
                hosts: vec![TrafficHost {
                    host: "cdn.example.com".into(),
                    ip: Some("203.0.113.9".parse().unwrap()),
                    scope: Some(Scope::Internet),
                    top_app: "a.exe".into(),
                    top_app_name: "A".into(),
                    up: 1,
                    down: 2,
                }],
                kinds: vec![TrafficKind {
                    kind: "HTTPS".into(),
                    up: 1,
                    down: 2,
                }],
                scopes: ScopeTotals {
                    internet: ByteTotals { up: 1, down: 2 },
                    ..ScopeTotals::default()
                },
                streams: vec![TrafficStream {
                    app: "a.exe".into(),
                    name: "A".into(),
                    up: vec![1],
                    down: vec![2],
                }],
            },
        };
        let (mut a, mut b) = tokio::io::duplex(2048);

        write_frame(&mut a, &sent).await.unwrap();
        let got: Response = read_frame(&mut b).await.unwrap();

        assert_eq!(got, sent);
    }

    #[test]
    fn a_worst_case_traffic_reply_fits_a_frame() {
        // 2,000 buckets, 501 apps and 501 hosts with long names, and the
        // kinds: far below MAX_FRAME.
        let long = "x".repeat(1_024);
        let reply = TrafficReply {
            bucket_secs: 60,
            buckets: vec![
                HistoryBucket {
                    start: i64::MAX,
                    up: i64::MAX,
                    down: i64::MAX
                };
                2_000
            ],
            apps: (0..501)
                .map(|_| HistoryApp {
                    app: long.clone(),
                    name: long.clone(),
                    up: i64::MAX,
                    down: i64::MAX,
                })
                .collect(),
            hosts: (0..501)
                .map(|_| TrafficHost {
                    host: long.clone(),
                    ip: Some("ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff".parse().unwrap()),
                    scope: Some(Scope::Internet),
                    top_app: long.clone(),
                    top_app_name: long.clone(),
                    up: i64::MAX,
                    down: i64::MAX,
                })
                .collect(),
            kinds: (0..64)
                .map(|_| TrafficKind {
                    kind: long.clone(),
                    up: i64::MAX,
                    down: i64::MAX,
                })
                .collect(),
            scopes: ScopeTotals::default(),
            streams: (0..9)
                .map(|_| TrafficStream {
                    app: long.clone(),
                    name: long.clone(),
                    up: vec![i64::MAX; 2_000],
                    down: vec![i64::MAX; 2_000],
                })
                .collect(),
        };
        let encoded = serde_json::to_vec(&Response::Traffic { reply }).unwrap();
        assert!(encoded.len() <= MAX_FRAME, "{} bytes", encoded.len());
    }

    #[test]
    fn subscribe_connections_json() {
        let json = serde_json::to_string(&Request::SubscribeConnections).unwrap();
        assert_eq!(json, r#"{"type":"subscribe_connections"}"#);
    }

    fn listener_row() -> Connection {
        Connection {
            app: AppId(r"C:\Windows\System32\svchost.exe".into()),
            name: "svchost".into(),
            pid: 1234,
            transport: Transport::Tcp,
            state: ConnState::Listening,
            local_port: 135,
            remote_ip: None,
            remote_port: None,
            host: None,
            scope: None,
            rate: Rate::default(),
            first_seen_ms: 1_700_000_000_000,
            before_start: true,
        }
    }

    fn ipv6_row() -> Connection {
        Connection {
            app: AppId(r"C:\Program Files\Steam\steam.exe".into()),
            name: "steam".into(),
            pid: 4321,
            transport: Transport::Tcp,
            state: ConnState::Established,
            local_port: 51_234,
            remote_ip: Some("2606:4700:4700::1111".parse().unwrap()),
            remote_port: Some(443),
            host: Some("one.one.one.one".into()),
            scope: Some(Scope::Internet),
            rate: Rate {
                down_bps: 2_500_000,
                up_bps: 40_000,
            },
            first_seen_ms: 1_700_000_005_000,
            before_start: false,
        }
    }

    #[test]
    fn connection_round_trips() {
        for row in [listener_row(), ipv6_row()] {
            let json = serde_json::to_string(&row).unwrap();
            let back: Connection = serde_json::from_str(&json).unwrap();
            assert_eq!(back, row);
        }
        let json = serde_json::to_value(listener_row()).unwrap();
        assert_eq!(json["state"], "listening");
        assert_eq!(json["transport"], "tcp");
        assert!(json["remote_ip"].is_null());
        let json = serde_json::to_value(ipv6_row()).unwrap();
        assert_eq!(json["remote_ip"], "2606:4700:4700::1111");
        assert_eq!(json["scope"], "internet");
    }

    #[test]
    fn max_connection_frame_fits() {
        let row = Connection {
            app: AppId("C".repeat(260)),
            name: "n".repeat(260),
            pid: u32::MAX,
            transport: Transport::Udp,
            state: ConnState::SynReceived,
            local_port: u16::MAX,
            remote_ip: Some("ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff".parse().unwrap()),
            remote_port: Some(u16::MAX),
            host: Some("h".repeat(253)),
            scope: Some(Scope::Local),
            rate: Rate {
                down_bps: u64::MAX,
                up_bps: u64::MAX,
            },
            first_seen_ms: u64::MAX,
            before_start: true,
        };
        let frame = ConnectionsFrame {
            unix_ms: u64::MAX,
            rows: vec![row; MAX_CONNECTION_ROWS],
            omitted: u32::MAX,
            untracked: u32::MAX,
        };

        let encoded = encode(&Response::Connections { frame }).unwrap();

        assert!(encoded.len() - 4 <= MAX_FRAME, "{} bytes", encoded.len());
    }

    #[test]
    fn snapshot_has_connection_counts() {
        assert_eq!(
            Snapshot::default().connections,
            ConnectionCounts { total: 0, apps: 0 }
        );
    }
}
