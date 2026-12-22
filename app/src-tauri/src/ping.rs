//! The ping and dropout log. Only while the user has it on: the router and one
//! address on the internet are pinged every few seconds, for as long as
//! Sluice runs.

use std::collections::VecDeque;
use std::net::Ipv4Addr;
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
/// This many pings lost in a row are a dropout.
const DROPOUT: u32 = 3;
/// A day of minutes.
const MINUTES: usize = 24 * 60;
const DROPOUTS: usize = 200;

/// One round of pings. `None` is no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Sample {
    pub at: i64,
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
    pub max_ms: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dropout {
    pub from: i64,
    pub to: i64,
    /// The router did not answer either.
    pub local: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Log {
    pub minutes: VecDeque<Minute>,
    pub dropouts: VecDeque<Dropout>,
    /// Since when pings are lost, how many, and whether the router was silent
    /// for every one of them.
    #[serde(skip)]
    failing: Option<(i64, u32, bool)>,
    #[serde(skip)]
    last: i64,
    /// Some routers never answer a ping, and their silence says nothing.
    #[serde(skip)]
    router_answers: bool,
}

impl Log {
    fn add(&mut self, sample: Sample) {
        if (sample.at - self.last).abs() > GAP_SECS {
            self.failing = None;
        }
        self.last = sample.at;
        self.router_answers |= sample.router_ms.is_some();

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

        match sample.internet_ms {
            Some(ms) => {
                minute.sum_ms = minute.sum_ms.saturating_add(ms);
                minute.max_ms = minute.max_ms.max(ms);
                self.failing = None;
            }
            None => {
                minute.lost += 1;
                let silent = self.router_answers && sample.router_ms.is_none();
                let (from, count, local) = self.failing.unwrap_or((sample.at, 0, true));
                let (count, local) = (count + 1, local && silent);
                self.failing = Some((from, count, local));
                let dropout = Dropout {
                    from,
                    to: sample.at,
                    local,
                };
                if count == DROPOUT {
                    self.dropouts.push_back(dropout);
                    if self.dropouts.len() > DROPOUTS {
                        self.dropouts.pop_front();
                    }
                } else if count > DROPOUT {
                    if let Some(last) = self.dropouts.back_mut() {
                        *last = dropout;
                    }
                }
            }
        }
    }
}

/// Managed state.
pub struct PingState {
    path: PathBuf,
    inner: Mutex<(Log, Option<Sample>)>,
}

impl PingState {
    pub fn new(path: PathBuf) -> Self {
        let inner = Mutex::new((load_json(&path), None));
        Self { path, inner }
    }

    fn lock(&self) -> MutexGuard<'_, (Log, Option<Sample>)> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Keep one round, and write the file once a minute.
    fn keep(&self, sample: Sample) {
        let mut inner = self.lock();
        let before = inner.0.minutes.back().map(|m| m.at);
        inner.0.add(sample);
        inner.1 = Some(sample);
        if before != inner.0.minutes.back().map(|m| m.at) {
            if let Err(e) = save_json(&self.path, &inner.0) {
                eprintln!("could not save the ping log: {e}");
            }
        }
    }
}

/// Ping every few seconds while the user has the watch on. Runs as long as
/// the app.
pub async fn run(app: AppHandle) {
    let mut every = tokio::time::interval(EVERY);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        every.tick().await;
        if !app.state::<PrefsState>().get().ping_watch {
            app.state::<PingState>().lock().1 = None;
            continue;
        }
        if let Ok(sample) = tauri::async_runtime::spawn_blocking(probe).await {
            app.state::<PingState>().keep(sample);
        }
    }
}

fn probe() -> Sample {
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    Sample {
        at,
        router_ms: router().and_then(ping),
        internet_ms: ping(INTERNET),
    }
}

/// The router on the way to the internet.
#[cfg(windows)]
fn router() -> Option<Ipv4Addr> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{GetBestRoute, MIB_IPFORWARDROW};

    let mut route = MIB_IPFORWARDROW::default();
    // SAFETY: `route` is a whole row for the call to fill.
    let code = unsafe { GetBestRoute(u32::from_ne_bytes(INTERNET.octets()), 0, &mut route) };
    let next = Ipv4Addr::from(route.dwForwardNextHop.to_ne_bytes());
    (code == 0 && !next.is_unspecified() && next != INTERNET).then_some(next)
}

/// The round trip to `to` in milliseconds, or `None` without an answer in a
/// second.
#[cfg(windows)]
fn ping(to: Ipv4Addr) -> Option<u32> {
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
            return None;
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
        IcmpCloseHandle(handle);
        let first = &*reply.as_ptr().cast::<ICMP_ECHO_REPLY>();
        (count > 0 && first.Status == 0).then_some(first.RoundTripTime)
    }
}

#[cfg(not(windows))]
fn router() -> Option<Ipv4Addr> {
    None
}

#[cfg(not(windows))]
fn ping(_to: Ipv4Addr) -> Option<u32> {
    None
}

/// What the card shows.
#[derive(Serialize)]
pub struct PingView {
    on: bool,
    last: Option<Sample>,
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
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let inner = state.lock();
    PingView {
        on: prefs.get().ping_watch,
        last: inner.1,
        minutes: inner
            .0
            .minutes
            .iter()
            .filter(|m| m.at > now - 3_600)
            .copied()
            .collect(),
        dropouts: inner
            .0
            .dropouts
            .iter()
            .rev()
            .filter(|d| d.to > now - 86_400)
            .copied()
            .collect(),
    }
}

#[tauri::command]
pub fn ping_set(prefs: tauri::State<'_, PrefsState>, on: bool) -> Result<(), String> {
    prefs.update(|p| p.ping_watch = on).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(at: i64, router_ms: Option<u32>, internet_ms: Option<u32>) -> Sample {
        Sample {
            at,
            router_ms,
            internet_ms,
        }
    }

    #[test]
    fn a_minute_adds_up_its_rounds() {
        let mut log = Log::default();
        log.add(round(600, Some(1), Some(10)));
        log.add(round(605, Some(1), Some(30)));
        log.add(round(610, Some(1), None));
        log.add(round(660, Some(1), Some(5)));
        assert_eq!(
            log.minutes[0],
            Minute {
                at: 600,
                sent: 3,
                lost: 1,
                sum_ms: 40,
                max_ms: 30
            }
        );
        assert_eq!(log.minutes.len(), 2);
        assert!(log.dropouts.is_empty(), "one lost ping is not a dropout");
    }

    #[test]
    fn a_dropout_says_where_the_fault_was() {
        let mut log = Log::default();
        log.add(round(0, Some(1), Some(10)));
        for at in [5, 10, 15, 20] {
            log.add(round(at, Some(1), None));
        }
        assert_eq!(
            log.dropouts,
            [Dropout {
                from: 5,
                to: 20,
                local: false
            }]
        );
        log.add(round(25, Some(1), Some(10)));
        for at in [30, 35, 40] {
            log.add(round(at, None, None));
        }
        assert_eq!(
            log.dropouts[1],
            Dropout {
                from: 30,
                to: 40,
                local: true
            }
        );
    }

    #[test]
    fn a_router_that_never_answers_is_not_blamed_and_sleep_ends_a_dropout() {
        let mut log = Log::default();
        for at in [0, 5, 10] {
            log.add(round(at, None, None));
        }
        assert!(!log.dropouts[0].local);
        // An hour asleep, then lost again: another one, not an hour long.
        for at in [3_600, 3_605, 3_610] {
            log.add(round(at, None, None));
        }
        assert_eq!(log.dropouts[1].from, 3_600);
    }

    #[cfg(windows)]
    #[test]
    fn this_pc_answers_its_own_ping() {
        assert!(ping(Ipv4Addr::LOCALHOST).is_some());
    }
}
