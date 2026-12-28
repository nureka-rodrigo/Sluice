//! Pings. The ping and dropout log, only while the user has it on: the router
//! and one address on the internet are pinged every few seconds, for as long
//! as Sluice runs. And the pings of one address, when the user clicks for them.

use std::collections::VecDeque;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::prefs::{load_json, save_json, PrefsState};

/// The address on the internet that is pinged: Cloudflare's resolver.
const INTERNET: Ipv4Addr = Ipv4Addr::new(1, 1, 1, 1);
const EVERY: Duration = Duration::from_secs(5);
/// Longer than this between two pings, and nothing is known of the time
/// between: the PC slept, or the watch was off.
const GAP_SECS: i64 = 30;
/// After a start or a gap, losses do not count until a reply or this long has
/// passed: the network may still be coming up.
const SETTLE_SECS: i64 = 30;
/// This many pings lost in a row are a dropout.
const DROPOUT: u32 = 3;
/// Two hours of minutes. The card shows one.
const MINUTES: usize = 120;
const DROPOUTS: usize = 200;
/// The log is written this often, and whenever a dropout changes.
const SAVE_SECS: i64 = 300;

/// What is on the way to the internet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Router(Ipv4Addr),
    /// A way out with no router to ping, as on some VPNs.
    Direct,
    /// No way out at all.
    None,
}

/// One round of pings. `None` is no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Sample {
    pub at: i64,
    #[serde(skip)]
    pub route: Route,
    pub router_ms: Option<u32>,
    pub internet_ms: Option<u32>,
}

/// The rounds of one minute.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Minute {
    /// Unix seconds at its start.
    pub at: i64,
    pub sent: u32,
    /// How many the internet address did not answer.
    pub lost: u32,
    /// Of those it did.
    pub sum_ms: u32,
}

/// What the router did during a dropout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// It mostly answered, so the fault was beyond it.
    Beyond,
    /// It mostly did not, or there was no way to it.
    Local,
    /// It cannot be told: this router does not answer pings, or there is none.
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dropout {
    pub from: i64,
    pub to: i64,
    pub side: Side,
}

/// Pings lost in a row.
#[derive(Debug, Clone, Copy)]
struct Failing {
    from: i64,
    count: u32,
    /// Rounds the router answered, and rounds it could be judged by.
    answered: u32,
    judged: u32,
}

/// What has been learnt of the network of now.
#[derive(Debug, Clone, Default)]
struct Here {
    router: Option<Ipv4Addr>,
    /// Some routers never answer a ping, and their silence says nothing.
    router_answers: bool,
    /// Some networks let no ping through, and that is no dropout.
    internet_answers: bool,
    /// When the rounds started again, and whether anything has answered since.
    since: i64,
    replied: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Log {
    pub minutes: VecDeque<Minute>,
    pub dropouts: VecDeque<Dropout>,
    #[serde(skip)]
    failing: Option<Failing>,
    #[serde(skip)]
    here: Here,
    #[serde(skip)]
    last: i64,
}

impl Log {
    /// Take one round in. `true` when a dropout was noted or changed.
    fn add(&mut self, sample: Sample) -> bool {
        // The clock was set back: what is later than now did not happen then.
        if sample.at < self.last {
            self.minutes.retain(|m| m.at <= sample.at);
            self.dropouts.retain(|d| d.to <= sample.at);
        }
        if sample.at < self.last || sample.at - self.last > GAP_SECS {
            self.failing = None;
            self.here.since = sample.at;
            self.here.replied = false;
        }
        self.last = sample.at;
        // Losing the way out is not a new network, joining another is.
        if let Route::Router(router) = sample.route {
            if self.here.router != Some(router) {
                self.here = Here {
                    router: Some(router),
                    since: self.here.since,
                    replied: self.here.replied,
                    ..Here::default()
                };
            }
        }
        self.here.router_answers |= sample.router_ms.is_some();
        self.here.internet_answers |= sample.internet_ms.is_some();
        self.here.replied |= sample.router_ms.is_some() || sample.internet_ms.is_some();

        let at = sample.at - sample.at.rem_euclid(60);
        if self.minutes.back().is_none_or(|m| m.at != at) {
            self.minutes.push_back(Minute {
                at,
                ..Minute::default()
            });
            if self.minutes.len() > MINUTES {
                self.minutes.pop_front();
            }
        }
        let minute = self.minutes.back_mut().expect("pushed above");
        minute.sent += 1;

        let Some(ms) = sample.internet_ms else {
            minute.lost += 1;
            return self.lose(sample);
        };
        minute.sum_ms = minute.sum_ms.saturating_add(ms);
        // A dropout that was noted has ended, which is worth writing down.
        self.failing.take().is_some_and(|f| f.count >= DROPOUT)
    }

    fn lose(&mut self, sample: Sample) -> bool {
        let settled = self.here.replied || sample.at - self.here.since >= SETTLE_SECS;
        if !settled || !self.here.internet_answers {
            return false;
        }
        let mut failing = self.failing.unwrap_or(Failing {
            from: sample.at,
            count: 0,
            answered: 0,
            judged: 0,
        });
        failing.count += 1;
        match sample.route {
            Route::Router(_) if self.here.router_answers => {
                failing.judged += 1;
                failing.answered += u32::from(sample.router_ms.is_some());
            }
            Route::None => failing.judged += 1,
            Route::Router(_) | Route::Direct => {}
        }
        self.failing = Some(failing);
        if failing.count < DROPOUT {
            return false;
        }
        let side = if failing.judged == 0 {
            Side::Unknown
        } else if failing.answered * 2 > failing.judged {
            Side::Beyond
        } else {
            Side::Local
        };
        let dropout = Dropout {
            from: failing.from,
            to: sample.at,
            side,
        };
        match self.dropouts.back_mut() {
            Some(last) if last.from == failing.from => *last = dropout,
            _ => {
                self.dropouts.push_back(dropout);
                if self.dropouts.len() > DROPOUTS {
                    self.dropouts.pop_front();
                }
            }
        }
        failing.count == DROPOUT
    }

    /// Pings are sent and none has been answered on this network.
    fn unanswered(&self) -> bool {
        !self.here.internet_answers && self.minutes.back().is_some_and(|m| m.lost >= DROPOUT)
    }
}

#[derive(Default)]
struct Inner {
    log: Log,
    last: Option<Sample>,
    saved_at: i64,
}

/// Managed state.
pub struct PingState {
    path: PathBuf,
    inner: Mutex<Inner>,
}

impl PingState {
    pub fn new(path: PathBuf) -> Self {
        let inner = Mutex::new(Inner {
            log: load_json(&path),
            ..Inner::default()
        });
        Self { path, inner }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Keep one round. The log to write, when it is time to: the caller
    /// writes it, so that no lock is held meanwhile.
    fn keep(&self, sample: Sample) -> Option<Log> {
        let mut inner = self.lock();
        let dropped = inner.log.add(sample);
        inner.last = Some(sample);
        if !dropped && (sample.at - inner.saved_at).abs() < SAVE_SECS {
            return None;
        }
        inner.saved_at = sample.at;
        Some(inner.log.clone())
    }
}

/// Ping every few seconds while the user has the watch on. Runs as long as
/// the app.
pub async fn run(app: AppHandle) {
    let mut every = tokio::time::interval(EVERY);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        every.tick().await;
        let app = app.clone();
        let round = tauri::async_runtime::spawn_blocking(move || {
            // Asked before each ping, so that none goes out once it is off.
            let on = || app.state::<PrefsState>().get().ping_watch;
            let state = app.state::<PingState>();
            let Some(sample) = probe(&on) else {
                state.lock().last = None;
                return;
            };
            if let Some(log) = state.keep(sample) {
                if let Err(e) = save_json(&state.path, &log) {
                    eprintln!("could not save the ping log: {e}");
                }
            }
        });
        let _ = round.await;
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// One round, or `None` when the watch is off.
fn probe(on: &dyn Fn() -> bool) -> Option<Sample> {
    if !on() {
        return None;
    }
    let at = now();
    let route = route();
    let router_ms = match route {
        Route::Router(router) => ping(router),
        Route::Direct | Route::None => None,
    };
    if !on() {
        return None;
    }
    Some(Sample {
        at,
        route,
        router_ms,
        internet_ms: ping(INTERNET),
    })
}

/// The way to the internet.
#[cfg(windows)]
fn route() -> Route {
    use windows_sys::Win32::NetworkManagement::IpHelper::{GetBestRoute, MIB_IPFORWARDROW};

    let mut route = MIB_IPFORWARDROW::default();
    // SAFETY: `route` is a whole row for the call to fill.
    let code = unsafe { GetBestRoute(u32::from_ne_bytes(INTERNET.octets()), 0, &mut route) };
    let next = Ipv4Addr::from(route.dwForwardNextHop.to_ne_bytes());
    if code != 0 {
        Route::None
    } else if next.is_unspecified() || next == INTERNET {
        Route::Direct
    } else {
        Route::Router(next)
    }
}

/// Nothing could be sent, which says nothing about the far end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unsent;

/// The round trip to `to` in milliseconds, or `None` without an answer.
fn ping(to: Ipv4Addr) -> Option<u32> {
    try_ping(to).ok().flatten()
}

/// What a call that returned `count` replies means.
#[cfg(windows)]
fn outcome(count: u32, status: u32, ms: u32) -> Result<Option<u32>, Unsent> {
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::NetworkManagement::IpHelper::IP_REQ_TIMED_OUT;

    if count > 0 {
        Ok((status == 0).then_some(ms))
    // SAFETY: reads the calling thread's last error, set by the call just made.
    } else if unsafe { GetLastError() } == IP_REQ_TIMED_OUT {
        Ok(None)
    } else {
        Err(Unsent)
    }
}

/// The same, waiting a second, and telling a silent far end from a ping that
/// never left.
#[cfg(windows)]
fn try_ping(to: Ipv4Addr) -> Result<Option<u32>, Unsent> {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho, ICMP_ECHO_REPLY,
    };

    let data = [0u8; 32];
    // Aligned for a reply, with room for the data and an error message.
    let mut reply = [0u64; 32];
    // SAFETY: the handle is closed below, and both sizes are those of the
    // buffers passed.
    unsafe {
        let handle = IcmpCreateFile();
        if handle == INVALID_HANDLE_VALUE {
            return Err(Unsent);
        }
        let count = IcmpSendEcho(
            handle,
            u32::from_ne_bytes(to.octets()),
            data.as_ptr().cast(),
            data.len() as u16,
            std::ptr::null(),
            reply.as_mut_ptr().cast(),
            size_of_val(&reply) as u32,
            1_000,
        );
        let first = &*reply.as_ptr().cast::<ICMP_ECHO_REPLY>();
        let result = outcome(count, first.Status, first.RoundTripTime);
        IcmpCloseHandle(handle);
        result
    }
}

/// The same, over IPv6.
#[cfg(windows)]
fn try_ping6(to: Ipv6Addr) -> Result<Option<u32>, Unsent> {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        Icmp6CreateFile, Icmp6SendEcho2, IcmpCloseHandle, ICMPV6_ECHO_REPLY_LH,
    };
    use windows_sys::Win32::Networking::WinSock::{AF_INET6, SOCKADDR_IN6};

    // Sent from whichever address Windows picks.
    let source = SOCKADDR_IN6 {
        sin6_family: AF_INET6,
        ..SOCKADDR_IN6::default()
    };
    let mut destination = source;
    destination.sin6_addr.u.Byte = to.octets();
    let data = [0u8; 32];
    let mut reply = [0u64; 32];
    // SAFETY: the handle is closed below, both addresses outlive the call, and
    // both sizes are those of the buffers passed. With no event and no routine
    // the call returns when it is done.
    unsafe {
        let handle = Icmp6CreateFile();
        if handle == INVALID_HANDLE_VALUE {
            return Err(Unsent);
        }
        let count = Icmp6SendEcho2(
            handle,
            std::ptr::null_mut(),
            None,
            std::ptr::null(),
            &source,
            &destination,
            data.as_ptr().cast(),
            data.len() as u16,
            std::ptr::null(),
            reply.as_mut_ptr().cast(),
            size_of_val(&reply) as u32,
            1_000,
        );
        let first = &*reply.as_ptr().cast::<ICMPV6_ECHO_REPLY_LH>();
        let result = outcome(count, first.Status, first.RoundTripTime);
        IcmpCloseHandle(handle);
        result
    }
}

#[cfg(target_os = "linux")]
fn try_ping6(to: Ipv6Addr) -> Result<Option<u32>, Unsent> {
    crate::ping_linux::try_ping(to.into())
}

/// The pings sent for one click.
const TRIES: u32 = 3;

/// The average round trip of those answered. `Err` when none could be sent.
fn average(one: impl Fn() -> Result<Option<u32>, Unsent>) -> Result<Option<u32>, Unsent> {
    let rounds: Vec<_> = (0..TRIES).map(|_| one()).collect();
    if rounds.iter().all(Result::is_err) {
        return Err(Unsent);
    }
    let answers: Vec<u32> = rounds
        .into_iter()
        .filter_map(|r| r.ok().flatten())
        .collect();
    let count = answers.len() as u32;
    Ok((count > 0).then(|| answers.iter().sum::<u32>() / count))
}

/// An address that stands for one machine.
fn pingable(text: &str) -> Option<IpAddr> {
    let ip: IpAddr = text.parse().ok()?;
    let ip = ip.to_canonical();
    let many = ip.is_multicast() || matches!(ip, IpAddr::V4(v4) if v4.is_broadcast());
    (!many && !ip.is_unspecified()).then_some(ip)
}

/// Ping one connection's address, when the user asks for it.
#[tauri::command]
pub async fn ping_host(ip: String) -> Result<Option<u32>, String> {
    let ip = pingable(&ip).ok_or("not an address that can be pinged")?;
    tauri::async_runtime::spawn_blocking(move || match ip {
        IpAddr::V4(to) => average(|| try_ping(to)),
        IpAddr::V6(to) => average(|| try_ping6(to)),
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|Unsent| "could not send the pings".to_owned())
}

#[cfg(target_os = "linux")]
fn route() -> Route {
    crate::ping_linux::route(INTERNET)
}

#[cfg(target_os = "linux")]
fn try_ping(to: Ipv4Addr) -> Result<Option<u32>, Unsent> {
    crate::ping_linux::try_ping(to.into())
}

/// What the card shows.
#[derive(Serialize)]
pub struct PingView {
    on: bool,
    last: Option<Sample>,
    /// Nothing on the internet has answered on this network.
    unanswered: bool,
    /// The last hour, oldest first.
    minutes: Vec<Minute>,
    /// Those of the last day, newest first.
    dropouts: Vec<Dropout>,
}

#[tauri::command]
pub fn ping_status(
    prefs: tauri::State<'_, PrefsState>,
    state: tauri::State<'_, PingState>,
) -> PingView {
    let now = now();
    let inner = state.lock();
    PingView {
        on: prefs.get().ping_watch,
        last: inner.last,
        unanswered: inner.log.unanswered(),
        minutes: inner
            .log
            .minutes
            .iter()
            .filter(|m| m.at > now - 3_600 && m.at <= now)
            .copied()
            .collect(),
        dropouts: inner
            .log
            .dropouts
            .iter()
            .rev()
            .filter(|d| d.to > now - 86_400 && d.to <= now)
            .copied()
            .collect(),
    }
}

#[tauri::command]
pub fn ping_set(
    prefs: tauri::State<'_, PrefsState>,
    state: tauri::State<'_, PingState>,
    on: bool,
) -> Result<(), String> {
    prefs.update(|p| p.ping_watch = on)?;
    if !on {
        // So that nothing old shows when it is turned on again.
        state.lock().last = None;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: Route = Route::Router(Ipv4Addr::new(192, 168, 1, 1));
    const HOTSPOT: Route = Route::Router(Ipv4Addr::new(172, 20, 10, 1));

    fn round(at: i64, route: Route, router: bool, internet: Option<u32>) -> Sample {
        Sample {
            at,
            route,
            router_ms: router.then_some(1),
            internet_ms: internet,
        }
    }

    /// Lose `count` rounds five seconds apart from `from`.
    fn lose(log: &mut Log, from: i64, count: i64, route: Route, router: bool) {
        for i in 0..count {
            log.add(round(from + i * 5, route, router, None));
        }
    }

    fn sides(log: &Log) -> Vec<Side> {
        log.dropouts.iter().map(|d| d.side).collect()
    }

    #[test]
    fn a_minute_adds_up_its_rounds() {
        let mut log = Log::default();
        log.add(round(600, HOME, true, Some(10)));
        log.add(round(605, HOME, true, Some(30)));
        log.add(round(610, HOME, true, None));
        log.add(round(660, HOME, true, Some(5)));
        assert_eq!(
            log.minutes[0],
            Minute {
                at: 600,
                sent: 3,
                lost: 1,
                sum_ms: 40
            }
        );
        assert_eq!(log.minutes.len(), 2);
        assert!(log.dropouts.is_empty(), "one lost ping is not a dropout");
    }

    #[test]
    fn a_dropout_says_where_the_fault_was() {
        let mut log = Log::default();
        log.add(round(0, HOME, true, Some(10)));
        lose(&mut log, 5, 4, HOME, true);
        assert_eq!(
            log.dropouts,
            [Dropout {
                from: 5,
                to: 20,
                side: Side::Beyond
            }]
        );
        assert!(log.add(round(25, HOME, true, Some(10))), "it ended");
        lose(&mut log, 30, 3, HOME, false);
        // One late reply from a router coming back does not move the blame.
        log.add(round(45, HOME, true, None));
        assert_eq!(sides(&log), [Side::Beyond, Side::Local]);
        log.add(round(50, HOME, true, Some(10)));
        // Wi-Fi off: no way out.
        lose(&mut log, 55, 3, Route::None, false);
        assert_eq!(sides(&log), [Side::Beyond, Side::Local, Side::Local]);
    }

    #[test]
    fn a_router_that_never_answers_is_not_blamed_nor_taken_for_another() {
        let mut log = Log::default();
        log.add(round(0, HOME, true, Some(10)));
        // On a hotspot whose router ignores pings.
        log.add(round(5, HOTSPOT, false, Some(10)));
        lose(&mut log, 10, 3, HOTSPOT, false);
        assert_eq!(sides(&log), [Side::Unknown]);
    }

    #[test]
    fn a_network_that_blocks_pings_is_no_dropout() {
        let mut log = Log::default();
        lose(&mut log, 0, 20, HOME, true);
        assert!(log.dropouts.is_empty());
        assert!(log.unanswered());
    }

    #[test]
    fn waking_is_not_a_dropout_and_neither_is_a_clock_set_back() {
        let mut log = Log::default();
        log.add(round(0, HOME, true, Some(10)));
        // An hour asleep, then Wi-Fi takes a moment.
        lose(&mut log, 3_600, 4, Route::None, false);
        assert!(log.dropouts.is_empty());
        // Still down half a minute on: that is one.
        lose(&mut log, 3_620, 5, Route::None, false);
        assert_eq!(log.dropouts[0].from, 3_630);
        log.add(round(100, HOME, true, Some(10)));
        assert!(log.dropouts.is_empty(), "it was in the future");
        assert!(log.minutes.iter().all(|m| m.at <= 100));
    }

    #[cfg(windows)]
    #[test]
    fn this_pc_answers_its_own_ping() {
        assert!(ping(Ipv4Addr::LOCALHOST).is_some());
        assert!(matches!(try_ping6(Ipv6Addr::LOCALHOST), Ok(Some(_))));
    }

    #[test]
    fn only_one_machine_can_be_pinged() {
        for bad in [
            "",
            "example.com",
            "0.0.0.0",
            "::",
            "255.255.255.255",
            "224.0.0.1",
            "ff02::1",
        ] {
            assert_eq!(pingable(bad), None, "{bad}");
        }
        assert_eq!(pingable("1.1.1.1"), Some(Ipv4Addr::new(1, 1, 1, 1).into()));
        assert_eq!(pingable("::ffff:1.1.1.1"), pingable("1.1.1.1"));
        assert!(pingable("2606:4700::1111").is_some());
    }

    #[test]
    fn a_click_averages_the_pings_answered() {
        let rounds = std::cell::Cell::new(0);
        let one = || {
            rounds.set(rounds.get() + 1);
            [Ok(None), Ok(Some(20)), Ok(Some(31))][rounds.get() as usize - 1]
        };
        assert_eq!(average(one), Ok(Some(25)));
        assert_eq!(average(|| Ok(None)), Ok(None));
        assert_eq!(average(|| Err(Unsent)), Err(Unsent));
    }
}
