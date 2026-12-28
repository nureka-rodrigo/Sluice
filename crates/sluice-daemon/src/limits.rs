//! Per-app limits: the list the user chose, kept in the history database and
//! mirrored into the OS by a [`Limiter`]. The service is the only writer.
//!
//! Every method but [`Limits::claim_follow`] reads the database and the OS,
//! so call them from a blocking thread.

// Only Windows has a limiter so far.
#![cfg_attr(not(windows), allow(dead_code))]

mod profiles;

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use sluice_core::{
    limitable, lower_path, version_key, AppId, Applied, Limit, Limiter, Lockdown, Period, Problems,
    Quota, Schedule, MAX_CAP_BPS, MIN_CAP_BPS,
};
use sluice_ipc::{LimitStatus, LimitsReply};
use sluice_store::StoredLimit;

use crate::history::{local_offset_secs, unix_secs, History};

/// Most apps with a limit.
const MAX_RULES: usize = 200;

/// How long what the OS holds is trusted before it is read again. A change
/// made here reads it again at once.
const REREAD_AFTER: Duration = Duration::from_secs(10);

const REFUSED: &str = "This app cannot be limited.";
const OUT_OF_RANGE: &str = "That cap is out of range.";
const CAP: &str = "Could not change the upload cap.";
pub const NEEDS_ADMIN: &str = "Changing limits needs administrator approval.";
const FIREWALL: &str = if cfg!(windows) {
    "Could not change the firewall."
} else {
    "Could not change the limits in the kernel."
};
const UNSAVED: &str = "Could not save the limit.";
const LIFT_UNSAVED: &str = "The network is back, but this could not be saved.";
/// Rows kept free of automatic blocks, so the user can still add limits.
const KEPT_FOR_USER: usize = 50;
/// More programs than this new at once means something else is wrong, such as
/// a lost history or a clock that jumped, and none of them is blocked.
const NEW_BURST: usize = 10;
/// How soon a block of a new program that failed is tried again.
const NEW_RETRY: Duration = Duration::from_secs(60);
const TOO_MANY: &str = "Too many apps are limited.";
const NO_LIMIT: &str = "Block or cap the app first.";
const BAD_SCHEDULE: &str = "That schedule is not valid.";
const BAD_QUOTA: &str = "That quota is out of range.";

/// How long the figures of what apps have used are trusted. History is written
/// by the minute, and adding up a month of it takes work.
const USAGE_FOR: Duration = Duration::from_secs(60);
/// How soon figures that could not be read are tried again.
const USAGE_RETRY: Duration = Duration::from_secs(10);
pub const UNAVAILABLE: &str = "limits unavailable";

/// The group of rules of a service. One with its own data folder (a
/// developer's or a test's) has its own, so it never touches the real rules.
pub fn firewall_group(default_data: bool) -> &'static str {
    if default_data {
        "Sluice"
    } else {
        "Sluice (dev)"
    }
}

/// The group whose rules `uninstall` removes. A second service name on the
/// real data folder shares the real rules, so it removes none.
pub fn group_to_clear(real_name: bool, default_data: bool) -> Option<&'static str> {
    (real_name || !default_data).then(|| firewall_group(default_data))
}

/// Whether a caller may change limits.
pub fn may_change(prompt: bool, is_admin: bool) -> bool {
    is_admin || !prompt
}

/// What the OS holds, as last read.
struct Seen {
    at: Instant,
    applied: Vec<Applied>,
    problems: Problems,
    lockdown: Lockdown,
}

struct Inner {
    limiter: Box<dyn Limiter>,
    seen: Option<Seen>,
    /// Changes that failed and could not be undone at once, to undo later.
    repair: Vec<(Change, String)>,
    /// The network was restored and that could not be saved: the stored
    /// choice is overruled until it can be.
    lift_unsaved: bool,
    /// What was last read, for when the rules cannot be.
    last_lockdown: Lockdown,
}

/// What the tick asks about every running app, apart from [`Inner`] so it
/// never waits for the OS.
#[derive(Default)]
struct Follow {
    /// Version keys of the limited apps.
    keys: HashSet<String>,
    /// Paths that have a rule or are getting one.
    known: HashSet<AppId>,
}

#[derive(Clone)]
pub struct Limits {
    history: History,
    inner: Arc<Mutex<Inner>>,
    follow: Arc<Mutex<Follow>>,
    /// Folders whose programs are never blocked for being new.
    spare: Arc<Spare>,
    /// Held while new programs are blocked and while the user chooses for one,
    /// so the choice wins. When a failed block is to be tried again.
    holding: Arc<Mutex<Option<Instant>>>,
    /// Whether rules the list does not know are ours to remove. False for a
    /// service with its own data folder, which shares the OS with the real one.
    owns_rules: bool,
    clock: Clock,
    /// What programs have used, while any limit has a quota.
    usage: Arc<Mutex<Option<Usage>>>,
    schedules: Arc<Mutex<Schedules>>,
    /// The networks this PC is on, as last noted.
    network: Arc<Mutex<profiles::Watch>>,
}

/// Where the schedules stand, so the OS is only touched when one changes.
#[derive(Default)]
struct Schedules {
    /// Which scheduled rules were in force at the last attempt to match.
    tried: Vec<(String, bool)>,
    /// The OS may not match the list: that attempt failed, or a change did.
    behind: bool,
    failures: u32,
    retry_at: Option<Instant>,
}

/// How long to wait after the first, second and later failed attempts. A rule
/// that cannot be applied must not cost a full reconcile every few seconds.
const RETRY_AFTER: [Duration; 3] = [
    Duration::from_secs(10),
    Duration::from_secs(60),
    Duration::from_secs(300),
];

/// What every program has used today and this month, by version key, as last
/// read.
struct Usage {
    at: Instant,
    today: i64,
    month_from: i64,
    day: HashMap<String, u64>,
    month: HashMap<String, u64>,
}

pub type Clock = Arc<dyn Fn() -> Now + Send + Sync>;

/// The moment, as the PC's own clock and calendar have it.
#[derive(Clone, Copy, Debug)]
pub struct Now {
    /// 0 is Monday.
    pub weekday: u8,
    /// Minutes since local midnight.
    pub minute: u16,
    /// Day of the month, from 1.
    pub day: u8,
    /// The number of the local date, as history keys its days.
    pub today: i64,
}

fn local_date_number() -> i64 {
    (unix_secs() + local_offset_secs()).div_euclid(86_400)
}

#[cfg(windows)]
fn local_time() -> Now {
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    // SAFETY: the structure is plain numbers, and the call fills all of it.
    let now = unsafe {
        let mut now = std::mem::zeroed();
        GetLocalTime(&mut now);
        now
    };
    Now {
        // Windows counts days from Sunday.
        weekday: ((now.wDayOfWeek + 6) % 7) as u8,
        minute: now.wHour * 60 + now.wMinute,
        day: now.wDay as u8,
        today: local_date_number(),
    }
}

#[cfg(unix)]
fn local_time() -> Now {
    let now = crate::localtime::now();
    Now {
        // Days are counted from Sunday here too.
        weekday: ((now.tm_wday + 6) % 7) as u8,
        minute: (now.tm_hour * 60 + now.tm_min) as u16,
        day: now.tm_mday as u8,
        today: local_date_number(),
    }
}

/// The stored list, or why there is none. An unreadable list is not an empty
/// one: nothing may be changed on the strength of it.
fn stored(history: &History) -> Result<Vec<StoredLimit>, String> {
    history.with_store(|s| s.limits()).map_err(|e| {
        tracing::warn!(error = %e, "could not read the limits");
        UNAVAILABLE.to_owned()
    })
}

/// Where programs are never blocked for being new: what comes with the system,
/// in and out of its folder. A block nobody chose must not stop updates or
/// the virus scanner. Lower case on Windows, and ending in a separator unless a
/// name goes on.
struct Spare {
    folders: Vec<String>,
    /// Folders inside those that any user can write to.
    open: Vec<String>,
}

impl Spare {
    fn here() -> Self {
        if cfg!(windows) {
            Self::windows(|name| std::env::var(name).ok())
        } else {
            Self::linux()
        }
    }

    /// What people install is in the same folders as the system, so its own
    /// programs are listed: those that run in the background, that update it,
    /// and Python and Perl, which some of both are written in.
    fn linux() -> Self {
        let folders = [
            "/usr/sbin/",
            "/usr/libexec/",
            "/usr/lib/systemd/",
            "/usr/lib/apt/",
            "/usr/lib/dpkg/",
            "/usr/lib/packagekit",
            "/usr/lib/snapd/",
            "/usr/lib/fwupd/",
            "/usr/lib/NetworkManager/",
            "/usr/lib/gnome-",
            "/usr/lib/evolution",
            "/usr/lib/ubuntu-",
            "/usr/lib/update-",
            "/usr/lib/cups/",
            "/usr/bin/apt",
            "/usr/bin/dpkg",
            "/usr/bin/dnf",
            "/usr/bin/rpm",
            "/usr/bin/snap",
            "/usr/bin/flatpak",
            "/usr/bin/fwupd",
            "/usr/bin/gnome-",
            "/usr/bin/update-",
            "/usr/bin/python3",
            "/usr/bin/perl",
            "/usr/bin/freshclam",
            "/snap/snapd/",
            "/snap/snap-store/",
            "/snap/firmware-updater/",
        ];
        Self {
            folders: folders.map(str::to_owned).to_vec(),
            open: Vec::new(),
        }
    }

    fn windows(var: impl Fn(&str) -> Option<String>) -> Self {
        let dir = |name: &str, or: &str| {
            let value = var(name).unwrap_or_else(|| or.to_owned());
            lower_path(value.trim_end_matches('\\'))
        };
        let windows = dir("SystemRoot", r"C:\Windows");
        let data = dir("ProgramData", r"C:\ProgramData");
        let files = dir("ProgramFiles", r"C:\Program Files");
        let files32 = dir("ProgramFiles(x86)", r"C:\Program Files (x86)");
        let drive = dir("SystemDrive", "C:");
        let folders = vec![
            format!(r"{windows}\"),
            format!(r"{data}\microsoft\windows defender\"),
            format!(r"{files}\windows defender"),
            format!(r"{files}\windowsapps\microsoft."),
            format!(r"{files}\common files\microsoft shared\clicktorun\"),
            // Edge, its updater and the shared web view.
            format!(r"{files32}\microsoft\edge"),
            format!(r"{files}\microsoft\edge"),
            // A feature update in progress.
            format!(r"{drive}\$windows.~bt\"),
            format!(r"{drive}\$windows.~ws\"),
        ];
        let open = [
            "temp",
            "systemtemp",
            "tasks",
            "tracing",
            r"system32\tasks",
            r"syswow64\tasks",
            r"system32\spool\drivers\color",
        ]
        .iter()
        .map(|sub| format!(r"{windows}\{sub}\"))
        .collect();
        Self { folders, open }
    }

    fn covers(&self, path: &str) -> bool {
        let path = lower_path(path);
        let within = |all: &[String]| all.iter().any(|f| path.starts_with(f.as_str()));
        within(&self.folders) && !within(&self.open)
    }
}

fn key_of(path: &str) -> String {
    version_key(&AppId(path.to_owned()))
}

/// The listed paths that are versions of `app`, with `app` itself last.
fn versions(rules: &[StoredLimit], app: &AppId) -> Vec<String> {
    let key = version_key(app);
    let mut all: Vec<String> = rules
        .iter()
        .map(|r| r.app.clone())
        .filter(|path| key_of(path) == key && *path != app.0)
        .collect();
    all.push(app.0.clone());
    all
}

/// A name for an app history has not seen: the file name without extension.
fn stem(path: &str) -> String {
    if let Some((_, file)) = path.rsplit_once('/').filter(|_| path.starts_with('/')) {
        // A dot is part of the name there, as in `python3.12`.
        return file.strip_suffix(".AppImage").unwrap_or(file).to_owned();
    }
    let file = path.rsplit('\\').next().unwrap_or(path);
    file.rsplit_once('.')
        .map_or(file, |(name, _)| name)
        .to_owned()
}

/// The row of an app that is held to nothing.
fn unlimited(path: &str, name: String) -> StoredLimit {
    StoredLimit {
        app: path.to_owned(),
        name,
        blocked: false,
        up_bps: None,
        schedule: None,
        quota: None,
    }
}

/// A change to one kind of limit.
#[derive(Clone, Copy)]
enum Change {
    Block(bool),
    Cap(Option<u64>),
}

impl Change {
    /// Whether it lifts a limit rather than adds one.
    fn lifts(self) -> bool {
        matches!(self, Change::Block(false) | Change::Cap(None))
    }

    fn write(self, row: &mut StoredLimit) {
        match self {
            Change::Block(blocked) => row.blocked = blocked,
            Change::Cap(up_bps) => row.up_bps = up_bps,
        }
    }

    /// Make the OS match `row` in the kind this changes, and only that one.
    fn apply(self, limiter: &mut dyn Limiter, row: &StoredLimit) -> sluice_core::Result<()> {
        let app = AppId(row.app.clone());
        match self {
            Change::Block(_) => limiter.set_block(&app, row.blocked),
            Change::Cap(_) => limiter.set_cap(&app, row.up_bps),
        }
    }

    fn failure(self) -> &'static str {
        match self {
            Change::Block(_) => FIREWALL,
            Change::Cap(_) => CAP,
        }
    }
}

/// Give a path that had no rule the kind `change` did not set. Best effort: a
/// kind that fails shows as not in effect and is put back at the next start.
fn inherit(limiter: &mut dyn Limiter, row: &StoredLimit, change: Change) {
    let app = AppId(row.app.clone());
    let other = match change {
        Change::Block(_) => row.up_bps.map(|rate| limiter.set_cap(&app, Some(rate))),
        Change::Cap(_) => row.blocked.then(|| limiter.set_block(&app, true)),
    };
    if let Some(Err(e)) = other {
        tracing::warn!(error = %e, "could not limit a new version");
    }
}

/// Make the OS match the list again where a change could not be undone. What
/// still fails waits for the next read.
fn repair(inner: &mut Inner, rules: &[StoredLimit]) {
    let Inner {
        limiter, repair, ..
    } = inner;
    repair.retain(|(change, path)| {
        let listed = rules.iter().find(|r| r.app == *path);
        let row = listed
            .cloned()
            .unwrap_or_else(|| unlimited(path, String::new()));
        change.apply(limiter.as_mut(), &row).is_err()
    });
}

/// Lift what `row` has. A kind it does not have is left alone, so a broken
/// one cannot keep the other in place.
fn lift(limiter: &mut dyn Limiter, row: &StoredLimit) -> sluice_core::Result<()> {
    let app = AppId(row.app.clone());
    if row.blocked {
        limiter.set_block(&app, false)?;
    }
    if row.up_bps.is_some() {
        limiter.set_cap(&app, None)?;
    }
    Ok(())
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl Limits {
    pub fn new(history: History, limiter: Box<dyn Limiter>, owns_rules: bool) -> Self {
        let limits = Self {
            history,
            inner: Arc::new(Mutex::new(Inner {
                limiter,
                seen: None,
                repair: Vec::new(),
                lift_unsaved: false,
                last_lockdown: Lockdown::Off,
            })),
            follow: Arc::default(),
            spare: Arc::new(Spare::here()),
            holding: Arc::default(),
            owns_rules,
            clock: Arc::new(local_time),
            schedules: Arc::default(),
            network: Arc::default(),
            usage: Arc::default(),
        };
        limits.refresh_follow();
        limits
    }

    #[cfg(test)]
    pub fn with_clock(mut self, clock: Clock) -> Self {
        self.clock = clock;
        self
    }

    /// Read the figures again if they are old or of another day. A failed
    /// read keeps those of the same day, so a limit that is on stays on, and
    /// otherwise counts nothing, so none goes on by mistake.
    fn read_usage(&self, held: &mut Option<Usage>, now: Now, max_age: Duration) {
        let month_from = now.today - i64::from(now.day.saturating_sub(1));
        let same = |u: &Usage| u.today == now.today && u.month_from == month_from;
        if held
            .as_ref()
            .is_some_and(|u| same(u) && u.at.elapsed() < max_age)
        {
            return;
        }
        let by_program = |rows: Vec<(String, u64)>| {
            let mut all: HashMap<String, u64> = HashMap::new();
            for (path, used) in rows {
                let sum = all.entry(key_of(&path)).or_default();
                *sum = sum.saturating_add(used);
            }
            all
        };
        let read = self.history.with_store(|s| {
            Ok::<_, sluice_store::Error>((
                s.used_on(now.today, now.today)?,
                s.used_on(month_from, now.today)?,
            ))
        });
        match read {
            Ok((day, month)) => {
                *held = Some(Usage {
                    at: Instant::now(),
                    today: now.today,
                    month_from,
                    day: by_program(day),
                    month: by_program(month),
                });
            }
            Err(e) => {
                tracing::warn!(error = %e, "could not add up what apps have used");
                let at = Instant::now()
                    .checked_sub(USAGE_FOR - USAGE_RETRY)
                    .unwrap_or_else(Instant::now);
                match held {
                    Some(u) if same(u) => u.at = at,
                    _ => {
                        *held = Some(Usage {
                            at,
                            today: now.today,
                            month_from,
                            day: HashMap::new(),
                            month: HashMap::new(),
                        });
                    }
                }
            }
        }
    }

    /// What the app of `rule` has used of its quota's day or month.
    fn used(&self, rule: &StoredLimit, now: Now) -> u64 {
        let Some(quota) = rule.quota else {
            return 0;
        };
        let mut held = lock(&self.usage);
        // However old: only the tick pays for a fresh read, so that what is
        // applied and what is told come from the same figures.
        self.read_usage(&mut held, now, Duration::MAX);
        let figures = held.as_ref().map(|u| match quota.period {
            Period::Day => &u.day,
            Period::Month => &u.month,
        });
        figures
            .and_then(|f| f.get(&key_of(&rule.app)).copied())
            .unwrap_or(0)
    }

    /// Whether the schedule and the quota of `rule` have it in force, and what
    /// has been used of the quota.
    fn standing(&self, rule: &StoredLimit) -> (bool, u64) {
        let now = (self.clock)();
        let used = self.used(rule, now);
        let due = rule
            .schedule
            .is_none_or(|s| s.covers(now.weekday, now.minute))
            && rule.quota.is_none_or(|q| used >= q.bytes);
        (due, used)
    }

    /// `rule` as the OS should hold it now: while it waits, nothing.
    fn effective(&self, rule: &StoredLimit) -> StoredLimit {
        let mut rule = rule.clone();
        if !self.standing(&rule).0 {
            rule.blocked = false;
            rule.up_bps = None;
        }
        rule
    }

    /// Make the OS match the list if a schedule has started or ended, or an
    /// earlier attempt is still to be made good.
    pub fn tick(&self) {
        self.save_lift();
        self.block_pending();
        self.repair_left();
        let Ok(rules) = stored(&self.history) else {
            return;
        };
        if rules.iter().any(|r| r.quota.is_some()) {
            self.read_usage(&mut lock(&self.usage), (self.clock)(), USAGE_FOR);
        }
        let state: Vec<(String, bool)> = rules
            .iter()
            .filter(|r| r.schedule.is_some() || r.quota.is_some())
            .map(|r| (r.app.clone(), self.standing(r).0))
            .collect();
        // Held across the attempt, so two callers do not both make it.
        let mut schedules = lock(&self.schedules);
        let changed = schedules.tried != state;
        let waited = schedules.retry_at.is_none_or(|at| Instant::now() >= at);
        if !changed && !(schedules.behind && waited) {
            return;
        }
        if changed {
            schedules.failures = 0;
        }
        schedules.tried = state;
        schedules.behind = !self.reconcile();
        if schedules.behind {
            let step = (schedules.failures as usize).min(RETRY_AFTER.len() - 1);
            schedules.retry_at = Some(Instant::now() + RETRY_AFTER[step]);
            schedules.failures = schedules.failures.saturating_add(1);
        } else {
            schedules.failures = 0;
            schedules.retry_at = None;
        }
    }

    /// Undo again what could not be undone, without waiting for someone to
    /// ask for the list.
    fn repair_left(&self) {
        let mut inner = lock(&self.inner);
        if inner.repair.is_empty() {
            return;
        }
        let Ok(rules) = stored(&self.history) else {
            return;
        };
        let due: Vec<StoredLimit> = rules.iter().map(|r| self.effective(r)).collect();
        repair(&mut inner, &due);
        inner.seen = None;
    }

    /// Make the OS match the list: add missing rules, and remove leftovers of
    /// ours. Does nothing when either side cannot be read. `false` when some
    /// of it failed.
    pub fn reconcile(&self) -> bool {
        let mut inner = lock(&self.inner);
        let Ok(rules) = stored(&self.history) else {
            return false;
        };
        let mut all = true;
        // Unreadable, it is left as it is. Lifting also clears half a one.
        if let Ok(stored) = self.history.with_store(|s| s.lockdown()) {
            let want = stored && !inner.lift_unsaved;
            if let Err(e) = inner.limiter.set_lockdown(want) {
                tracing::warn!(error = %e, "could not restore the lockdown");
                all = false;
            }
        }
        // Whole blocks, and everything of ours, half blocks included.
        let read = inner
            .limiter
            .applied(true)
            .and_then(|applied| Ok((applied, inner.limiter.owned()?)));
        let (applied, owned) = match read {
            Ok(read) => read,
            Err(e) => {
                tracing::warn!(error = %e, "could not read the firewall rules");
                return false;
            }
        };
        for stored_rule in &rules {
            let rule = self.effective(stored_rule);
            let app = AppId(rule.app.clone());
            let have = applied.iter().find(|a| a.app == app);
            // A cap that waits is lifted whatever was read: a read that fails
            // finds none, and it would stay all day.
            let waits = stored_rule.up_bps.is_some() && rule.up_bps.is_none();
            // A rule that is not a block may still have half of one.
            if !(rule.blocked && have.is_some_and(|a| a.blocked)) {
                if let Err(e) = inner.limiter.set_block(&app, rule.blocked) {
                    tracing::warn!(error = %e, "could not restore a block");
                    all = false;
                }
            }
            if waits || rule.up_bps != have.and_then(|a| a.up_bps) {
                if let Err(e) = inner.limiter.set_cap(&app, rule.up_bps) {
                    tracing::warn!(error = %e, "could not restore an upload cap");
                    all = false;
                }
            }
        }
        if self.owns_rules {
            for app in owned {
                if !rules.iter().any(|r| r.app == app.0) {
                    if let Err(e) = inner.limiter.remove(&app) {
                        tracing::warn!(error = %e, "could not remove a leftover rule");
                        all = false;
                    }
                }
            }
        }
        inner.seen = None;
        all
    }

    /// Set when the limit on `app` and its other versions is in force.
    pub fn set_schedule(&self, app: &AppId, schedule: Option<Schedule>) -> Result<(), String> {
        self.chosen(app);
        if schedule.is_some_and(|s| !s.valid()) {
            return Err(BAD_SCHEDULE.to_owned());
        }
        self.set_condition(app, |row| row.schedule = schedule)
    }

    /// Set how much `app` uses before its limit applies.
    pub fn set_quota(&self, app: &AppId, quota: Option<Quota>) -> Result<(), String> {
        self.chosen(app);
        if quota.is_some_and(|q| !q.valid()) {
            return Err(BAD_QUOTA.to_owned());
        }
        self.set_condition(app, |row| row.quota = quota)
    }

    /// Change what a limit waits for, on every version of `app`. If any of it
    /// fails the list keeps what it had, and the next tick puts the OS back.
    fn set_condition(&self, app: &AppId, set: impl Fn(&mut StoredLimit)) -> Result<(), String> {
        let mut inner = lock(&self.inner);
        let rules = stored(&self.history)?;
        let key = version_key(app);
        let same: Vec<&StoredLimit> = rules.iter().filter(|r| key_of(&r.app) == key).collect();
        if same.is_empty() {
            return Err(NO_LIMIT.to_owned());
        }
        inner.seen = None;
        let mut failed = None;
        'rules: for before in &same {
            let mut row = (*before).clone();
            set(&mut row);
            if let Err(e) = self.history.with_store(|s| s.put_limit(&row)) {
                tracing::warn!(error = %e, "could not save what a limit waits for");
                failed = Some(UNSAVED);
                break;
            }
            // Only the kinds the row has: a broken one it lacks is left alone.
            let kinds = [
                row.blocked.then_some(Change::Block(true)),
                row.up_bps.map(|rate| Change::Cap(Some(rate))),
            ];
            let on = self.effective(&row);
            for change in kinds.into_iter().flatten() {
                if let Err(e) = change.apply(inner.limiter.as_mut(), &on) {
                    tracing::warn!(error = %e, "could not apply it");
                    failed = Some(change.failure());
                    break 'rules;
                }
            }
        }
        let Some(failed) = failed else {
            return Ok(());
        };
        for before in same {
            if let Err(e) = self.history.with_store(|s| s.put_limit(before)) {
                tracing::warn!(error = %e, "could not put it back");
            }
        }
        // Not under `inner`: the tick takes the two the other way round.
        drop(inner);
        let mut schedules = lock(&self.schedules);
        schedules.behind = true;
        schedules.retry_at = None;
        Err(failed.to_owned())
    }

    /// Hold `app` and every other version of it to exactly `limit`. If any of
    /// it fails, the OS and the list are put back as they were.
    pub fn set_limit(&self, app: &AppId, limit: Limit) -> Result<(), String> {
        if limit.is_none() {
            return self.remove(app);
        }
        if !limitable(app) {
            return Err(REFUSED.to_owned());
        }
        if limit
            .up_bps
            .is_some_and(|rate| !(MIN_CAP_BPS..=MAX_CAP_BPS).contains(&rate))
        {
            return Err(OUT_OF_RANGE.to_owned());
        }
        if limit.schedule.is_some_and(|s| !s.valid()) {
            return Err(BAD_SCHEDULE.to_owned());
        }
        if limit.quota.is_some_and(|q| !q.valid()) {
            return Err(BAD_QUOTA.to_owned());
        }
        self.chosen(app);
        let mut inner = lock(&self.inner);
        let rules = stored(&self.history)?;
        if rules.len() >= MAX_RULES && !rules.iter().any(|r| r.app == app.0) {
            return Err(TOO_MANY.to_owned());
        }
        inner.seen = None;
        let mut tried = Vec::new();
        let mut failed = None;
        for path in versions(&rules, app) {
            let old = rules.iter().find(|r| r.app == path);
            let before = old
                .cloned()
                .unwrap_or_else(|| unlimited(&path, self.name_of(&path)));
            let row = StoredLimit {
                blocked: limit.blocked,
                up_bps: limit.up_bps,
                schedule: limit.schedule,
                quota: limit.quota,
                ..before.clone()
            };
            let on = self.effective(&row);
            // Only the kinds it had or gets: a broken one it lacks is left
            // alone.
            let kinds = [
                (before.blocked || row.blocked).then_some(Change::Block(row.blocked)),
                (before.up_bps.is_some() || row.up_bps.is_some())
                    .then_some(Change::Cap(row.up_bps)),
            ];
            let kinds: Vec<Change> = kinds.into_iter().flatten().collect();
            for change in &kinds {
                if let Err(e) = change.apply(inner.limiter.as_mut(), &on) {
                    tracing::warn!(error = %e, "could not change a limit");
                    failed = Some(change.failure());
                    break;
                }
            }
            if failed.is_none() {
                if let Err(e) = self.history.with_store(|s| s.put_limit(&row)) {
                    tracing::warn!(error = %e, "could not save a limit");
                    failed = Some(UNSAVED);
                }
            }
            tried.push((before, old.is_some(), kinds));
            if failed.is_some() {
                break;
            }
        }
        let Some(failed) = failed else {
            drop(inner);
            self.refresh_follow();
            return Ok(());
        };
        for (before, listed, kinds) in tried {
            let restored = self.history.with_store(|s| {
                if listed {
                    s.put_limit(&before)
                } else {
                    s.delete_limit(&before.app)
                }
            });
            if let Err(e) = restored {
                tracing::warn!(error = %e, "could not put it back");
            }
            let off = self.effective(&before);
            for change in kinds {
                if let Err(e) = change.apply(inner.limiter.as_mut(), &off) {
                    tracing::warn!(error = %e, "could not undo it yet");
                    inner.repair.push((change, before.app.clone()));
                }
            }
        }
        Err(failed.to_owned())
    }

    /// Cut every program off from the network, or restore it. Lifting works
    /// even when the choice cannot be saved.
    pub fn set_lockdown(&self, on: bool) -> Result<(), String> {
        let mut inner = lock(&self.inner);
        inner.seen = None;
        if let Err(e) = inner.limiter.set_lockdown(on) {
            tracing::warn!(error = %e, "could not change the lockdown");
            return Err(FIREWALL.to_owned());
        }
        if let Err(e) = self.history.with_store(|s| s.set_lockdown(on)) {
            tracing::warn!(error = %e, "could not save the lockdown");
            if on {
                let _ = inner.limiter.set_lockdown(false);
                return Err(UNSAVED.to_owned());
            }
            inner.lift_unsaved = true;
            return Err(LIFT_UNSAVED.to_owned());
        }
        inner.lift_unsaved = false;
        Ok(())
    }

    /// Save a restore that could not be.
    fn save_lift(&self) {
        let mut inner = lock(&self.inner);
        if inner.lift_unsaved && self.history.with_store(|s| s.set_lockdown(false)).is_ok() {
            inner.lift_unsaved = false;
        }
    }

    /// Match the OS to the list as the service starts, and have the tick try
    /// again if some of it failed.
    pub fn start(&self) {
        if !self.reconcile() {
            let mut schedules = lock(&self.schedules);
            schedules.behind = true;
            schedules.retry_at = Some(Instant::now() + RETRY_AFTER[0]);
        }
    }

    /// Switch blocking of new programs on or off.
    pub fn set_block_new(&self, on: bool) -> Result<(), String> {
        let _held = lock(&self.holding);
        self.history
            .with_store(|s| s.set_block_new(on))
            .map_err(|e| {
                tracing::warn!(error = %e, "could not save the setting");
                UNSAVED.to_owned()
            })
    }

    /// Block the programs marked as new, if the user asked for that. A block
    /// that fails keeps its mark and is tried again.
    pub fn block_pending(&self) {
        let mut retry_at = lock(&self.holding);
        if retry_at.is_some_and(|at| Instant::now() < at) {
            return;
        }
        let read = self
            .history
            .with_store(|s| Ok::<_, sluice_store::Error>((s.block_new()?, s.blocks_pending()?)));
        let Ok((true, pending)) = read else {
            return;
        };
        *retry_at = None;
        if pending.len() > NEW_BURST {
            tracing::warn!("too many programs are new at once, so none is blocked");
            if let Err(e) = self.history.with_store(|s| s.forget_pending()) {
                tracing::warn!(error = %e, "could not forget them");
            }
            return;
        }
        for path in pending {
            if !self.block_one_new(&path) {
                *retry_at = Some(Instant::now() + NEW_RETRY);
            }
        }
    }

    /// Block one new program, or drop its mark. `false` to try it again.
    fn block_one_new(&self, path: &str) -> bool {
        let app = AppId(path.to_owned());
        let Ok(mut rules) = stored(&self.history) else {
            return false;
        };
        let key = version_key(&app);
        // One that already has a limit keeps the user's choice.
        let leave = self.spare.covers(path)
            || !limitable(&app)
            || rules.iter().any(|r| key_of(&r.app) == key);
        if !leave && rules.len() >= MAX_RULES - KEPT_FOR_USER {
            self.drop_gone();
            let Ok(left) = stored(&self.history) else {
                return false;
            };
            rules = left;
        }
        if leave || rules.len() >= MAX_RULES - KEPT_FOR_USER {
            if !leave {
                tracing::warn!("too many apps are limited to block another new one");
            }
            if let Err(e) = self.history.with_store(|s| s.forget_new(path)) {
                tracing::warn!(error = %e, "could not forget a new program");
            }
            return true;
        }
        if let Err(e) = self.change(&app, Change::Block(true)) {
            tracing::warn!(error = %e, "could not block a new program");
            return false;
        }
        if let Err(e) = self.history.with_store(|s| s.mark_blocked_new(path)) {
            tracing::warn!(error = %e, "could not note a blocked program");
        }
        true
    }

    /// Lift the blocks made for new programs whose file is gone, as installers
    /// leave behind.
    fn drop_gone(&self) {
        let Ok(made) = self.history.with_store(|s| s.blocked_new()) else {
            return;
        };
        for path in made {
            if Path::new(&path).exists() {
                continue;
            }
            if self.lift_all(&AppId(path.clone())).is_ok() {
                let _ = self.history.with_store(|s| s.forget_new(&path));
            }
        }
    }

    /// The user is choosing for this program: it is not blocked for being
    /// new, and a block made for that is theirs from now.
    fn chosen(&self, app: &AppId) {
        if app.0.is_empty() {
            return;
        }
        let _held = lock(&self.holding);
        let noted = self.history.with_store(|s| {
            s.mark_known(&app.0, unix_secs())?;
            s.forget_new(&app.0)
        });
        if let Err(e) = noted {
            tracing::warn!(error = %e, "could not note the choice");
        }
    }

    /// Block `app`, or lift its block.
    pub fn set_blocked(&self, app: &AppId, blocked: bool) -> Result<(), String> {
        self.chosen(app);
        self.change(app, Change::Block(blocked))
    }

    /// Cap `app`'s upload in bytes per second, or lift its cap.
    pub fn set_cap(&self, app: &AppId, up_bps: Option<u64>) -> Result<(), String> {
        if up_bps.is_some_and(|rate| !(MIN_CAP_BPS..=MAX_CAP_BPS).contains(&rate)) {
            return Err(OUT_OF_RANGE.to_owned());
        }
        self.chosen(app);
        self.change(app, Change::Cap(up_bps))
    }

    /// Change one kind of limit on `app` and on every other version of it:
    /// the OS first, then the list.
    fn change(&self, app: &AppId, change: Change) -> Result<(), String> {
        if app.0.is_empty() || (!change.lifts() && !limitable(app)) {
            return Err(REFUSED.to_owned());
        }
        let mut inner = lock(&self.inner);
        let rules = stored(&self.history)?;
        let existing = rules.iter().any(|r| r.app == app.0);
        if !change.lifts() && !existing && rules.len() >= MAX_RULES {
            return Err(TOO_MANY.to_owned());
        }
        inner.seen = None;
        let key = version_key(app);
        let sibling = rules.iter().find(|r| key_of(&r.app) == key);
        for path in versions(&rules, app) {
            let old = rules.iter().find(|r| r.app == path);
            let before = old
                .cloned()
                .unwrap_or_else(|| unlimited(&path, self.name_of(&path)));
            let mut row = before.clone();
            change.write(&mut row);
            // A version not listed yet has what the others have.
            if let (None, Some(sibling)) = (old, sibling) {
                let mut same = sibling.clone();
                same.app = row.app.clone();
                same.name = row.name.clone();
                change.write(&mut same);
                // Not past the bounds a new limit is held to.
                let limited = same.blocked || same.up_bps.is_some();
                if !limited || (rules.len() < MAX_RULES && limitable(&AppId(path.clone()))) {
                    row = same;
                }
            }
            let on = self.effective(&row);
            let off = self.effective(&before);
            if let Err(e) = change.apply(inner.limiter.as_mut(), &on) {
                tracing::warn!(error = %e, "could not change a limit");
                // A change that failed half way may have taken the old limit
                // with it.
                if let Err(e) = change.apply(inner.limiter.as_mut(), &off) {
                    tracing::warn!(error = %e, "could not undo it yet");
                    inner.repair.push((change, path));
                }
                return Err(change.failure().to_owned());
            }
            let saved = self.history.with_store(|s| {
                if row.blocked || row.up_bps.is_some() {
                    s.put_limit(&row)
                } else {
                    s.delete_limit(&row.app)
                }
            });
            if let Err(e) = saved {
                tracing::warn!(error = %e, "could not save a limit");
                // Put the OS back as the list has it.
                let _ = change.apply(inner.limiter.as_mut(), &off);
                return Err(UNSAVED.to_owned());
            }
            // Only once saved, so a failed save leaves nothing to undo.
            if old.is_none() {
                inherit(inner.limiter.as_mut(), &on, change);
            }
        }
        drop(inner);
        self.refresh_follow();
        Ok(())
    }

    fn name_of(&self, path: &str) -> String {
        self.history
            .with_store(|s| s.app_name(path))
            .ok()
            .flatten()
            .unwrap_or_else(|| stem(path))
    }

    /// Lift the limit on `app` and on every other version of it.
    pub fn remove(&self, app: &AppId) -> Result<(), String> {
        if app.0.is_empty() {
            return Err(REFUSED.to_owned());
        }
        self.chosen(app);
        self.lift_all(app)
    }

    fn lift_all(&self, app: &AppId) -> Result<(), String> {
        let mut inner = lock(&self.inner);
        let rules = stored(&self.history)?;
        inner.seen = None;
        for path in versions(&rules, app) {
            let row = rules.iter().find(|r| r.app == path);
            let lifted = match row {
                Some(row) => lift(inner.limiter.as_mut(), row),
                None => inner.limiter.remove(&AppId(path.clone())),
            };
            if let Err(e) = lifted {
                tracing::warn!(error = %e, "could not remove a limit");
                let cap_only = row.is_some_and(|r| !r.blocked);
                return Err(if cap_only { CAP } else { FIREWALL }.to_owned());
            }
            if let Err(e) = self.history.with_store(|s| s.delete_limit(&path)) {
                tracing::warn!(error = %e, "could not delete a limit");
                return Err(UNSAVED.to_owned());
            }
        }
        drop(inner);
        self.refresh_follow();
        Ok(())
    }

    /// As if `REREAD_AFTER` had passed.
    #[cfg(test)]
    fn forget_read(&self) {
        lock(&self.inner).seen = None;
    }

    /// Whether changes need admin approval. Yes when it cannot be read.
    pub fn prompt(&self) -> bool {
        self.history
            .with_store(|s| s.limit_prompt())
            .unwrap_or(true)
    }

    pub fn set_prompt(&self, on: bool) -> Result<(), String> {
        self.history
            .with_store(|s| s.set_limit_prompt(on))
            .map_err(|e| {
                tracing::warn!(error = %e, "could not save the prompt setting");
                UNSAVED.to_owned()
            })
    }

    /// Every limit, and whether each is in effect.
    pub fn reply(&self) -> Result<LimitsReply, String> {
        // So a schedule that has just started or ended is not told as a fault.
        self.tick();
        let mut inner = lock(&self.inner);
        let rules = stored(&self.history)?;
        if inner
            .seen
            .as_ref()
            .is_none_or(|s| s.at.elapsed() >= REREAD_AFTER)
        {
            let due: Vec<StoredLimit> = rules.iter().map(|r| self.effective(r)).collect();
            repair(&mut inner, &due);
            let caps = rules.iter().any(|r| r.up_bps.is_some());
            let applied = inner.limiter.applied(caps).unwrap_or_else(|e| {
                tracing::warn!(error = %e, "could not read the firewall rules");
                Vec::new()
            });
            let problems = inner.limiter.problems(caps);
            let lockdown = match inner.limiter.lockdown_state() {
                Ok(state) => state,
                Err(e) => {
                    tracing::warn!(error = %e, "could not read the firewall rules");
                    inner.last_lockdown
                }
            };
            inner.last_lockdown = lockdown;
            inner.seen = Some(Seen {
                at: Instant::now(),
                applied,
                problems,
                lockdown,
            });
        }
        let seen = inner.seen.as_ref().expect("read above");
        let problem = seen.problems.block.clone();
        let cap_problem = seen.problems.cap.clone();
        let lockdown =
            !inner.lift_unsaved && self.history.with_store(|s| s.lockdown()).unwrap_or(false);
        let lockdown_state = seen.lockdown;
        let made: HashSet<String> = self
            .history
            .with_store(|s| s.blocked_new())
            .unwrap_or_default()
            .iter()
            .map(|path| key_of(path))
            .collect();
        let rules = rules
            .into_iter()
            .map(|r| {
                let have = seen.applied.iter().find(|a| a.app.0 == r.app);
                let (due, used) = self.standing(&r);
                LimitStatus {
                    for_new: made.contains(&key_of(&r.app)),
                    waiting: !due,
                    used,
                    schedule: r.schedule,
                    quota: r.quota,
                    active: r.blocked && problem.is_none() && have.is_some_and(|a| a.blocked),
                    cap_active: r.up_bps.is_some()
                        && cap_problem.is_none()
                        && have.is_some_and(|a| a.up_bps == r.up_bps),
                    app: r.app,
                    name: r.name,
                    blocked: r.blocked,
                    up_bps: r.up_bps,
                }
            })
            .collect();
        let (profiles, network) = self.profile_info();
        Ok(LimitsReply {
            profiles,
            network,
            own_network: self.own_network(),
            rules,
            block_new: self.history.with_store(|s| s.block_new()).unwrap_or(false),
            block_new_from: self
                .history
                .with_store(|s| s.quiet_until(unix_secs()))
                .unwrap_or_default(),
            lockdown,
            lockdown_state,
            prompt: self.prompt(),
            problem,
            cap_problem,
        })
    }

    /// Whether `app` is a new path of a limited app, answering yes only once.
    /// Reads nothing, so the tick may ask.
    pub fn claim_follow(&self, app: &AppId) -> bool {
        let mut follow = lock(&self.follow);
        if follow.keys.is_empty() || follow.known.contains(app) {
            return false;
        }
        if !follow.keys.contains(&version_key(app)) || !limitable(app) {
            return false;
        }
        follow.known.insert(app.clone());
        true
    }

    /// Give a new version of a limited app the same limit, and drop the rules
    /// of versions whose file is gone (`exists` says which are).
    pub fn follow(&self, app: &AppId, name: &str, exists: impl Fn(&AppId) -> bool) {
        if !limitable(app) {
            return;
        }
        let mut inner = lock(&self.inner);
        // Read under the lock: the limit may have been lifted meanwhile.
        let Ok(rules) = stored(&self.history) else {
            return;
        };
        let key = version_key(app);
        let same: Vec<&StoredLimit> = rules.iter().filter(|r| key_of(&r.app) == key).collect();
        let Some(source) = same.first() else {
            return;
        };
        if same.iter().any(|r| r.app == app.0) {
            return;
        }
        let limit = StoredLimit {
            app: app.0.clone(),
            name: name.to_owned(),
            ..(*source).clone()
        };
        inner.seen = None;
        // Each kind on its own: a cap that cannot be set must not cost the
        // block. The row is saved whatever happens, so what failed shows as
        // not in effect and is put back at the next start.
        let now = self.effective(&limit);
        let block = now.blocked.then(|| inner.limiter.set_block(app, true));
        let cap = now
            .up_bps
            .map(|rate| inner.limiter.set_cap(app, Some(rate)));
        for e in [block, cap].into_iter().flatten().filter_map(Result::err) {
            tracing::warn!(error = %e, "could not limit a new version");
        }
        if let Err(e) = self.history.with_store(|s| s.put_limit(&limit)) {
            tracing::warn!(error = %e, "could not save a new version's limit");
            let _ = lift(inner.limiter.as_mut(), &limit);
            return;
        }
        for old in same {
            let path = AppId(old.app.clone());
            if !exists(&path) && lift(inner.limiter.as_mut(), old).is_ok() {
                if let Err(e) = self.history.with_store(|s| s.delete_limit(&old.app)) {
                    tracing::warn!(error = %e, "could not delete an old version's limit");
                }
            }
        }
        drop(inner);
        self.refresh_follow();
    }

    /// Bring [`Follow`] in line with the list. A claim that failed is offered
    /// again after the next change.
    fn refresh_follow(&self) {
        let Ok(rules) = stored(&self.history) else {
            return;
        };
        let mut follow = lock(&self.follow);
        follow.keys = rules.iter().map(|r| key_of(&r.app)).collect();
        follow.known = rules.into_iter().map(|r| AppId(r.app)).collect();
    }
}

#[cfg(test)]
mod tests {
    use sluice_core::{AppId, MAX_CAP_BPS};
    use sluice_store::{Store, StoredLimit};

    use super::*;
    use crate::history::History;
    use crate::testutil::{Fake, TempDir};

    const APP: &str = r"c:\games\a.exe";
    const OTHER: &str = r"c:\games\b.exe";
    const OLD: &str = r"c:\u\app-1.0.9\a.exe";
    const NEW: &str = r"c:\u\app-1.0.10\a.exe";

    fn id(path: &str) -> AppId {
        AppId(path.to_owned())
    }

    fn block(limits: &Limits, path: &str) -> Result<(), String> {
        limits.set_blocked(&id(path), true)
    }

    fn cap(limits: &Limits, path: &str, up_bps: u64) -> Result<(), String> {
        limits.set_cap(&id(path), Some(up_bps))
    }

    /// Each row as (path, blocked, cap).
    fn rows(limits: &Limits) -> Vec<(String, bool, Option<u64>)> {
        limits
            .reply()
            .unwrap()
            .rules
            .into_iter()
            .map(|r| (r.app, r.blocked, r.up_bps))
            .collect()
    }

    fn held_cap(fake: &Fake, path: &str) -> Option<u64> {
        fake.state().applied.get(&id(path)).and_then(|a| a.up_bps)
    }

    fn stored(path: &str) -> StoredLimit {
        StoredLimit {
            app: path.to_owned(),
            name: "A".to_owned(),
            blocked: true,
            up_bps: None,
            schedule: None,
            quota: None,
        }
    }

    fn setup(owns_rules: bool) -> (Limits, Fake, History) {
        let history = History::in_memory();
        let fake = Fake::default();
        let limits = Limits::new(history.clone(), Box::new(fake.clone()), owns_rules);
        (limits, fake, history)
    }

    /// The weekday and minute a test's clock shows.
    type Hand = Arc<Mutex<(u8, u16)>>;

    /// The date number the tests' clocks show.
    const TODAY: i64 = 20_000;

    /// Monday the 15th of some month, at the hand's time.
    fn at(weekday: u8, minute: u16) -> Now {
        Now {
            weekday,
            minute,
            day: 15,
            today: TODAY,
        }
    }

    /// Limits whose clock the test sets, starting at Monday noon.
    fn clocked() -> (Limits, Fake, History, Hand) {
        let (limits, fake, history) = setup(true);
        let now = Arc::new(Mutex::new((0, 720)));
        let read = now.clone();
        let limits = limits.with_clock(Arc::new(move || {
            let (weekday, minute) = *lock(&read);
            at(weekday, minute)
        }));
        (limits, fake, history, now)
    }

    /// 22:00 to 06:00, every day.
    const NIGHT: Schedule = Schedule {
        from: 1320,
        to: 360,
        days: 0x7f,
    };

    fn held(fake: &Fake, path: &str) -> (bool, Option<u64>) {
        fake.state()
            .applied
            .get(&id(path))
            .map_or((false, None), |a| (a.blocked, a.up_bps))
    }

    #[test]
    fn a_scheduled_limit_is_in_force_only_in_its_hours() {
        let (limits, fake, _, now) = clocked();
        block(&limits, APP).unwrap();
        cap(&limits, APP, 125_000).unwrap();
        limits.set_schedule(&id(APP), Some(NIGHT)).unwrap();
        assert_eq!(held(&fake, APP), (false, None), "noon");
        let rule = limits.reply().unwrap().rules.remove(0);
        assert!(rule.blocked && rule.waiting && !rule.active && !rule.cap_active);
        assert_eq!(rule.schedule, Some(NIGHT));

        limits.tick();
        *lock(&now) = (0, 1320);
        limits.tick();
        assert_eq!(held(&fake, APP), (true, Some(125_000)));
        let rule = limits.reply().unwrap().rules.remove(0);
        assert!(!rule.waiting && rule.active && rule.cap_active);

        *lock(&now) = (1, 360);
        limits.tick();
        assert_eq!(held(&fake, APP), (false, None));
    }

    #[test]
    fn a_change_outside_the_hours_waits_and_lifting_forgets_the_schedule() {
        let (limits, fake, history, now) = clocked();
        block(&limits, APP).unwrap();
        limits.set_schedule(&id(APP), Some(NIGHT)).unwrap();
        cap(&limits, APP, 125_000).unwrap();
        assert_eq!(held(&fake, APP), (false, None));
        // A restart at noon puts nothing back, and one at night both.
        limits.reconcile();
        assert_eq!(held(&fake, APP), (false, None));
        *lock(&now) = (0, 0);
        limits.reconcile();
        assert_eq!(held(&fake, APP), (true, Some(125_000)));

        limits.set_schedule(&id(APP), None).unwrap();
        *lock(&now) = (0, 720);
        limits.reconcile();
        assert_eq!(held(&fake, APP), (true, Some(125_000)), "always again");

        limits.set_schedule(&id(APP), Some(NIGHT)).unwrap();
        limits.remove(&id(APP)).unwrap();
        block(&limits, APP).unwrap();
        assert_eq!(limits.reply().unwrap().rules[0].schedule, None);
        assert_eq!(history.with_store(|s| s.limits()).unwrap().len(), 1);
    }

    #[test]
    fn a_schedule_needs_a_limit_and_sense() {
        let (limits, _, _, _) = clocked();
        assert_eq!(
            limits.set_schedule(&id(APP), Some(NIGHT)),
            Err(NO_LIMIT.to_owned())
        );
        block(&limits, APP).unwrap();
        let none = Schedule { days: 0, ..NIGHT };
        assert_eq!(
            limits.set_schedule(&id(APP), Some(none)),
            Err(BAD_SCHEDULE.to_owned())
        );
    }

    #[test]
    fn a_cap_is_lifted_at_the_end_even_when_it_cannot_be_read() {
        let (limits, fake, _, now) = clocked();
        cap(&limits, APP, 125_000).unwrap();
        limits.set_schedule(&id(APP), Some(NIGHT)).unwrap();
        *lock(&now) = (0, 1320);
        limits.tick();
        assert_eq!(held(&fake, APP), (false, Some(125_000)));
        fake.state().blind_caps = true;
        *lock(&now) = (1, 360);
        limits.tick();
        assert_eq!(held(&fake, APP), (false, None));
    }

    #[test]
    fn a_rule_that_will_not_go_is_told_and_tried_less_often() {
        let (limits, fake, _, now) = clocked();
        block(&limits, APP).unwrap();
        limits.set_schedule(&id(APP), Some(NIGHT)).unwrap();
        *lock(&now) = (0, 1320);
        limits.tick();
        fake.state().fail = true;
        *lock(&now) = (1, 360);
        let rule = limits.reply().unwrap().rules.remove(0);
        assert!(rule.waiting && rule.active, "off by its times, still on");
        // Not again at once, even though it is behind.
        fake.state().fail = false;
        limits.tick();
        assert_eq!(held(&fake, APP), (true, None));
        lock(&limits.schedules).retry_at = None;
        limits.tick();
        assert_eq!(held(&fake, APP), (false, None));
    }

    #[test]
    fn times_that_cannot_be_applied_leave_the_old_ones() {
        let (limits, fake, _, _) = clocked();
        block(&limits, APP).unwrap();
        cap(&limits, APP, 125_000).unwrap();
        limits.set_schedule(&id(APP), Some(NIGHT)).unwrap();
        limits.tick();
        // The block goes back on and then the cap fails.
        fake.state().fail_caps = true;
        assert_eq!(limits.set_schedule(&id(APP), None), Err(CAP.to_owned()));
        assert_eq!(
            limits.reply().unwrap().rules[0].schedule,
            Some(NIGHT),
            "the list is as it was"
        );
        fake.state().fail_caps = false;
        lock(&limits.schedules).retry_at = None;
        limits.tick();
        assert_eq!(held(&fake, APP), (false, None));
    }

    const WHOLE: Limit = Limit {
        blocked: true,
        up_bps: Some(125_000),
        schedule: Some(NIGHT),
        quota: None,
    };

    #[test]
    fn a_whole_limit_goes_on_in_one_change_and_only_in_its_hours() {
        let (limits, fake, _, now) = clocked();
        limits.set_limit(&id(APP), WHOLE).unwrap();
        assert_eq!(held(&fake, APP), (false, None), "never blocked at noon");
        let rule = limits.reply().unwrap().rules.remove(0);
        assert!(rule.blocked && rule.waiting && !rule.active);
        assert_eq!((rule.up_bps, rule.schedule), (Some(125_000), Some(NIGHT)));

        *lock(&now) = (0, 1320);
        limits.tick();
        assert_eq!(held(&fake, APP), (true, Some(125_000)));
    }

    #[test]
    fn a_whole_limit_replaces_the_one_before_and_nothing_removes_it() {
        let (limits, fake, history, now) = clocked();
        *lock(&now) = (0, 1380);
        limits.set_limit(&id(APP), WHOLE).unwrap();
        let slow = Limit {
            up_bps: Some(8_000),
            ..Limit::default()
        };
        limits.set_limit(&id(APP), slow).unwrap();
        assert_eq!(held(&fake, APP), (false, Some(8_000)));
        let rule = limits.reply().unwrap().rules.remove(0);
        assert_eq!((rule.blocked, rule.schedule), (false, None));

        // Times alone limit nothing, so they are not kept.
        let times = Limit {
            schedule: Some(NIGHT),
            ..Limit::default()
        };
        limits.set_limit(&id(APP), times).unwrap();
        assert_eq!(held(&fake, APP), (false, None));
        assert!(history.with_store(|s| s.limits()).unwrap().is_empty());
    }

    #[test]
    fn a_whole_limit_covers_every_version() {
        let (limits, fake, _, now) = clocked();
        *lock(&now) = (0, 1380);
        block(&limits, OLD).unwrap();
        limits.follow(&id(NEW), "A", |_| true);
        limits.set_limit(&id(NEW), WHOLE).unwrap();
        for path in [OLD, NEW] {
            assert_eq!(held(&fake, path), (true, Some(125_000)), "{path}");
        }
        let rules = limits.reply().unwrap().rules;
        assert_eq!(rules.len(), 2);
        assert!(rules.iter().all(|r| r.schedule == Some(NIGHT)));
        limits.set_limit(&id(OLD), Limit::default()).unwrap();
        assert!(rows(&limits).is_empty() && fake.applied_paths().is_empty());
    }

    #[test]
    fn a_whole_limit_that_fails_half_way_changes_nothing() {
        let (limits, fake, _) = setup(true);
        cap(&limits, OLD, 250_000).unwrap();
        limits.follow(&id(NEW), "A", |_| true);
        let before = rows(&limits);
        // The block goes on, then the cap is lost and fails.
        fake.state().drop_next_cap = true;
        let both = Limit {
            schedule: None,
            ..WHOLE
        };
        assert_eq!(limits.set_limit(&id(NEW), both), Err(CAP.to_owned()));
        assert_eq!(rows(&limits), before);
        for path in [OLD, NEW] {
            assert_eq!(held(&fake, path), (false, Some(250_000)), "{path}");
        }
        // An app without a limit is not left with half of one.
        fake.state().fail_caps = true;
        assert_eq!(limits.set_limit(&id(APP), both), Err(CAP.to_owned()));
        assert_eq!(rows(&limits), before);
        assert_eq!(held(&fake, APP), (false, None));
    }

    #[test]
    fn a_whole_limit_that_cannot_be_undone_at_once_is_undone_later() {
        let (limits, fake, _) = setup(true);
        cap(&limits, APP, 250_000).unwrap();
        fake.state().drop_next_cap = true;
        fake.state().stall = true;
        let both = Limit {
            schedule: None,
            ..WHOLE
        };
        limits.set_limit(&id(APP), both).unwrap_err();
        assert_eq!(held(&fake, APP), (false, None));
        fake.state().fail_caps = false;
        limits.tick();
        assert_eq!(held(&fake, APP), (false, Some(250_000)));
    }

    #[test]
    fn a_whole_limit_is_held_to_the_same_bounds() {
        let (limits, fake, history) = setup(true);
        let shared = r"c:\windows\system32\svchost.exe";
        assert_eq!(
            limits.set_limit(&id(shared), WHOLE),
            Err(REFUSED.to_owned())
        );
        for (bad, why) in [
            (
                Limit {
                    up_bps: Some(1),
                    ..WHOLE
                },
                OUT_OF_RANGE,
            ),
            (
                Limit {
                    schedule: Some(Schedule { days: 0, ..NIGHT }),
                    ..WHOLE
                },
                BAD_SCHEDULE,
            ),
            (
                Limit {
                    quota: Some(Quota {
                        bytes: 1,
                        period: Period::Day,
                    }),
                    ..WHOLE
                },
                BAD_QUOTA,
            ),
        ] {
            assert_eq!(limits.set_limit(&id(APP), bad), Err(why.to_owned()));
        }
        assert!(rows(&limits).is_empty() && fake.applied_paths().is_empty());
        history.with_store(|s| {
            for i in 0..200 {
                s.put_limit(&stored(&format!(r"c:\many\{i}.exe"))).unwrap();
            }
        });
        assert_eq!(limits.set_limit(&id(APP), WHOLE), Err(TOO_MANY.to_owned()));
        limits.set_limit(&id(r"c:\many\0.exe"), WHOLE).unwrap();
    }

    /// Count `bytes` of internet traffic for `path` at unix time `at`.
    fn used(history: &History, path: &str, at: i64, bytes: u64) {
        let row = sluice_store::TrafficRow {
            app: path,
            app_name: "A",
            host: "example.com",
            ip: None,
            kind: "HTTPS",
            scope: sluice_store::Scope::Internet,
            up: bytes,
            down: 0,
        };
        history
            .with_store_mut(|store| store.add_traffic_batch(at, 0, &[row]))
            .unwrap();
    }

    /// Long after the quiet day of a database made by the test.
    const LATER: i64 = 4_000_000_000;

    fn online(history: &History, app: &str) {
        history
            .with_store(|s| s.saw_online(app, "A", LATER))
            .unwrap();
    }

    #[test]
    fn new_programs_are_blocked_only_when_asked() {
        let (limits, fake, history) = setup(true);
        online(&history, r"c:\before.exe");
        limits.tick();
        assert!(fake.state().applied.is_empty());

        limits.set_block_new(true).unwrap();
        online(&history, OLD);
        limits.tick();
        assert_eq!(held(&fake, OLD), (true, None));
        let reply = limits.reply().unwrap();
        assert!(reply.block_new && reply.rules[0].for_new && reply.rules.len() == 1);

        // Once the user chooses, it is their block, and lifting it lasts.
        limits.set_blocked(&id(OLD), false).unwrap();
        limits.tick();
        assert!(!held(&fake, OLD).0);
        assert!(history.with_store(|s| s.blocked_new()).unwrap().is_empty());
    }

    #[test]
    fn a_choice_made_first_wins_over_the_automatic_block() {
        let (limits, fake, history) = setup(true);
        limits.set_block_new(true).unwrap();
        cap(&limits, OLD, 125_000).unwrap();
        online(&history, OLD);
        limits.tick();
        assert_eq!(held(&fake, OLD), (false, Some(125_000)));
    }

    #[test]
    fn a_block_of_a_new_program_that_fails_is_tried_again() {
        let (limits, fake, history) = setup(true);
        limits.set_block_new(true).unwrap();
        fake.state().fail = true;
        online(&history, OLD);
        limits.tick();
        assert_eq!(history.with_store(|s| s.blocks_pending()).unwrap(), [OLD]);
        fake.state().fail = false;
        *lock(&limits.holding) = None;
        limits.tick();
        assert_eq!(held(&fake, OLD), (true, None));
    }

    #[test]
    fn many_new_programs_at_once_are_not_blocked() {
        let (limits, fake, history) = setup(true);
        limits.set_block_new(true).unwrap();
        for i in 0..=NEW_BURST {
            online(&history, &format!(r"c:\burst\{i}a\b.exe"));
        }
        limits.tick();
        assert!(fake.state().applied.is_empty());
        assert!(history
            .with_store(|s| s.blocks_pending())
            .unwrap()
            .is_empty());
    }

    #[test]
    fn what_comes_with_windows_is_spared() {
        let spare = Spare::windows(|_| None);
        for path in [
            r"c:\windows\system32\curl.exe",
            r"C:\ProgramData\Microsoft\Windows Defender\Platform\4.18\MsMpEng.exe",
            r"c:\program files\windows defender advanced threat protection\a.exe",
            r"c:\program files\windowsapps\microsoft.desktopappinstaller_1\winget.exe",
            r"c:\program files (x86)\microsoft\edgeupdate\microsoftedgeupdate.exe",
            r"c:\program files (x86)\microsoft\edgewebview\application\1\msedgewebview2.exe",
            r"c:\$windows.~bt\sources\setuphost.exe",
        ] {
            assert!(spare.covers(path), "{path}");
        }
        for path in [
            r"c:\windows\temp\a.exe",
            r"c:\windows\tasks\a.exe",
            r"c:\windowsapps\a.exe",
            r"c:\program files\windowsapps\vendor.app_1\a.exe",
            r"c:\program files\vendor\a.exe",
            r"c:\users\u\appdata\local\temp\a.exe",
        ] {
            assert!(!spare.covers(path), "{path}");
        }
    }

    #[test]
    fn on_linux_the_system_is_spared_and_what_people_install_is_not() {
        let spare = Spare::linux();
        for system in [
            "/usr/lib/apt/methods/https",
            "/usr/bin/python3.12",
            "/usr/libexec/goa-daemon",
            "/usr/bin/gnome-software",
            "/usr/sbin/chronyd",
        ] {
            assert!(spare.covers(system), "{system}");
        }
        for installed in [
            "/usr/lib/firefox/firefox",
            "/usr/bin/curl",
            "/usr/share/discord/Discord",
            "/opt/google/chrome/chrome",
            "/home/nimal/usr/sbin/tool",
            "/usr/local/sbin/tool",
        ] {
            assert!(!spare.covers(installed), "{installed}");
        }
    }

    #[test]
    fn an_app_is_named_after_its_file() {
        assert_eq!(stem(r"c:\games\Steam.exe"), "Steam");
        assert_eq!(stem("/usr/bin/python3.12"), "python3.12");
        assert_eq!(stem("/home/a/Apps/Obsidian.AppImage"), "Obsidian");
    }

    #[test]
    fn a_lockdown_is_kept_restored_and_lifted() {
        let (limits, fake, history) = setup(true);
        limits.set_lockdown(true).unwrap();
        assert_eq!(fake.state().lockdown, Lockdown::On);
        let reply = limits.reply().unwrap();
        assert!(reply.lockdown && reply.rules.is_empty());
        assert_eq!(reply.lockdown_state, Lockdown::On);

        // Someone removed a rule, and the service starts again.
        fake.state().lockdown = Lockdown::Partial;
        limits.start();
        assert_eq!(fake.state().lockdown, Lockdown::On);

        limits.set_lockdown(false).unwrap();
        assert_eq!(fake.state().lockdown, Lockdown::Off);
        assert!(!history.with_store(|s| s.lockdown()).unwrap());

        // Half a lockdown that nobody chose is cleared away.
        fake.state().lockdown = Lockdown::Partial;
        limits.reconcile();
        assert_eq!(fake.state().lockdown, Lockdown::Off);

        fake.state().fail = true;
        assert_eq!(limits.set_lockdown(true), Err(FIREWALL.to_owned()));
        assert!(!limits.reply().unwrap().lockdown, "not taken as chosen");
        assert!(limits.set_blocked(&id(""), false).is_err());
        assert!(limits.remove(&id("")).is_err());
    }

    #[test]
    fn a_restore_that_cannot_be_saved_still_holds() {
        let dir = TempDir::new("limits-lift");
        let path = dir.path().join("history.db");
        let history = History::from_store(Store::open(&path).unwrap());
        let fake = Fake::default();
        let limits = Limits::new(history.clone(), Box::new(fake.clone()), true);
        limits.set_lockdown(true).unwrap();
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch(
            "CREATE TRIGGER full BEFORE INSERT ON settings BEGIN SELECT RAISE(ABORT, 'full'); END",
        )
        .unwrap();

        assert_eq!(limits.set_lockdown(false), Err(LIFT_UNSAVED.to_owned()));
        limits.reconcile();
        limits.tick();
        assert_eq!(fake.state().lockdown, Lockdown::Off, "not cut again");
        assert!(!limits.reply().unwrap().lockdown);

        db.execute_batch("DROP TRIGGER full").unwrap();
        limits.tick();
        assert!(!history.with_store(|s| s.lockdown()).unwrap());
    }

    #[test]
    fn a_quota_holds_the_limit_back_until_it_is_used_up() {
        let (limits, fake, history, _) = clocked();
        block(&limits, OLD).unwrap();
        let quota = Quota {
            bytes: 5_000_000,
            period: Period::Day,
        };
        limits.set_quota(&id(OLD), Some(quota)).unwrap();
        let noon = TODAY * 86_400 + 43_200;
        used(&history, OLD, noon, 3_000_000);
        // Yesterday does not count.
        used(&history, OLD, noon - 86_400, 9_000_000);
        *lock(&limits.usage) = None;
        limits.tick();
        assert_eq!(held(&fake, OLD), (false, None));
        let rule = limits.reply().unwrap().rules.remove(0);
        assert_eq!((rule.waiting, rule.used), (true, 3_000_000));

        // A new version's traffic is the same program's.
        used(&history, NEW, noon, 2_000_000);
        *lock(&limits.usage) = None;
        limits.tick();
        assert_eq!(held(&fake, OLD), (true, None));
        assert!(!limits.reply().unwrap().rules[0].waiting);

        // Over a month, yesterday and the 1st count, not the month before
        // and not a day still to come.
        used(&history, OLD, noon - 14 * 86_400, 1_000_000);
        used(&history, OLD, noon - 15 * 86_400, 50_000_000);
        used(&history, OLD, noon + 86_400, 50_000_000);
        *lock(&limits.usage) = None;
        let month = Quota {
            bytes: 15_000_000,
            period: Period::Month,
        };
        limits.set_quota(&id(OLD), Some(month)).unwrap();
        assert_eq!(held(&fake, OLD), (true, None));
        assert_eq!(limits.reply().unwrap().rules[0].used, 15_000_000);
        let small = Quota { bytes: 1, ..month };
        assert_eq!(
            limits.set_quota(&id(OLD), Some(small)),
            Err(BAD_QUOTA.to_owned())
        );
    }

    #[test]
    fn a_new_version_keeps_the_schedule() {
        let (limits, fake, _, now) = clocked();
        block(&limits, OLD).unwrap();
        limits.set_schedule(&id(OLD), Some(NIGHT)).unwrap();
        limits.follow(&id(NEW), "A", |_| true);
        assert_eq!(held(&fake, NEW), (false, None));
        assert!(limits
            .reply()
            .unwrap()
            .rules
            .iter()
            .all(|r| r.schedule == Some(NIGHT)));
        limits.tick();
        *lock(&now) = (0, 1380);
        limits.tick();
        assert_eq!(held(&fake, NEW), (true, None));
    }

    fn listed(limits: &Limits) -> Vec<(String, bool)> {
        limits
            .reply()
            .unwrap()
            .rules
            .into_iter()
            .map(|r| (r.app, r.active))
            .collect()
    }

    #[test]
    fn only_admins_may_change_while_the_prompt_is_on() {
        assert!(!may_change(true, false));
        assert!(may_change(true, true));
        assert!(may_change(false, false));
        assert!(may_change(false, true));
    }

    #[test]
    fn the_prompt_is_on_and_can_be_switched_off() {
        let (limits, _, _) = setup(true);
        assert!(limits.prompt());
        assert!(limits.reply().unwrap().prompt);
        limits.set_prompt(false).unwrap();
        assert!(!limits.prompt());
        assert!(!limits.reply().unwrap().prompt);
    }

    #[test]
    fn a_block_is_applied_then_stored() {
        let (limits, fake, _) = setup(true);
        block(&limits, APP).unwrap();
        assert_eq!(fake.applied_paths(), [APP]);
        let rules = limits.reply().unwrap().rules;
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].name, "a"); // the file stem: history knows no name
        assert!(rules[0].blocked && rules[0].active);
    }

    #[test]
    fn lifting_the_only_limit_removes_the_row() {
        let (limits, fake, _) = setup(true);
        block(&limits, APP).unwrap();
        limits.set_blocked(&id(APP), false).unwrap();
        assert!(fake.applied_paths().is_empty());
        assert!(listed(&limits).is_empty());
    }

    #[test]
    fn a_failed_firewall_change_stores_nothing() {
        let (limits, fake, _) = setup(true);
        fake.state().fail = true;
        assert_eq!(block(&limits, APP).unwrap_err(), FIREWALL);
        assert!(listed(&limits).is_empty());
    }

    #[test]
    fn refused_apps_change_nothing() {
        let (limits, fake, _) = setup(true);
        let shared = r"c:\windows\system32\svchost.exe";
        for refused in [block(&limits, shared), cap(&limits, shared, 125_000)] {
            assert_eq!(refused.unwrap_err(), "This app cannot be limited.");
        }
        assert!(fake.applied_paths().is_empty());
        assert!(listed(&limits).is_empty());
    }

    #[test]
    fn a_cap_and_a_block_do_not_wipe_each_other() {
        let (limits, fake, _) = setup(true);
        block(&limits, APP).unwrap();
        cap(&limits, APP, 125_000).unwrap();
        assert_eq!(rows(&limits), [(APP.to_owned(), true, Some(125_000))]);
        limits.set_blocked(&id(APP), false).unwrap();
        assert_eq!(rows(&limits), [(APP.to_owned(), false, Some(125_000))]);
        assert_eq!(held_cap(&fake, APP), Some(125_000));
        limits.set_cap(&id(APP), None).unwrap();
        assert!(rows(&limits).is_empty());
        assert!(fake.applied_paths().is_empty());
    }

    #[test]
    fn a_cap_out_of_range_never_reaches_the_os() {
        let (limits, fake, _) = setup(true);
        for bad in [0, 7_999, MAX_CAP_BPS + 1, u64::MAX] {
            assert_eq!(
                cap(&limits, APP, bad).unwrap_err(),
                "That cap is out of range."
            );
        }
        assert!(fake.applied_paths().is_empty());
        assert!(rows(&limits).is_empty());
        cap(&limits, APP, 8_000).unwrap();
        cap(&limits, APP, MAX_CAP_BPS).unwrap();
        assert_eq!(held_cap(&fake, APP), Some(MAX_CAP_BPS));
    }

    #[test]
    fn a_failed_cap_change_stores_nothing() {
        let (limits, fake, _) = setup(true);
        fake.state().fail = true;
        assert_eq!(
            cap(&limits, APP, 125_000).unwrap_err(),
            "Could not change the upload cap."
        );
        assert!(rows(&limits).is_empty());
    }

    #[test]
    fn a_lost_or_changed_cap_is_not_in_effect_and_is_restored() {
        let (limits, fake, _) = setup(true);
        cap(&limits, APP, 125_000).unwrap();
        fake.hold(APP, false, Some(8_000));
        assert!(!limits.reply().unwrap().rules[0].cap_active);
        limits.reconcile();
        assert_eq!(held_cap(&fake, APP), Some(125_000));
        assert!(limits.reply().unwrap().rules[0].cap_active);
    }

    #[test]
    fn a_cap_problem_does_not_turn_blocks_off() {
        let (limits, fake, _) = setup(true);
        fake.state().problems.cap = Some("x".into());
        block(&limits, APP).unwrap();
        cap(&limits, APP, 125_000).unwrap();
        let reply = limits.reply().unwrap();
        assert!(reply.rules[0].active && !reply.rules[0].cap_active);
        assert_eq!(reply.problem, None);
        assert_eq!(reply.cap_problem.as_deref(), Some("x"));
    }

    #[test]
    fn a_new_version_gets_the_same_cap() {
        let (limits, fake, _) = setup(true);
        cap(&limits, OLD, 125_000).unwrap();
        limits.follow(&id(NEW), "A", |a| !a.0.contains("1.0.9"));
        assert_eq!(rows(&limits), [(NEW.to_owned(), false, Some(125_000))]);
        assert_eq!(held_cap(&fake, NEW), Some(125_000));
        assert_eq!(held_cap(&fake, OLD), None);
    }

    #[test]
    fn broken_caps_do_not_stop_block_changes() {
        let (limits, fake, _) = setup(true);
        fake.state().fail_caps = true;
        block(&limits, OLD).unwrap();
        limits.follow(&id(NEW), "A", |_| true);
        assert_eq!(fake.applied_paths(), [NEW, OLD]);
        limits.set_blocked(&id(NEW), false).unwrap();
        assert!(fake.applied_paths().is_empty());
        block(&limits, APP).unwrap();
        limits.remove(&id(APP)).unwrap();
        assert!(rows(&limits).is_empty());
    }

    #[test]
    fn a_cap_that_fails_does_not_cost_a_new_version_its_block() {
        let (limits, fake, _) = setup(true);
        block(&limits, OLD).unwrap();
        cap(&limits, OLD, 125_000).unwrap();
        fake.state().fail_caps = true;
        limits.follow(&id(NEW), "A", |_| true);
        assert!(fake.state().applied[&id(NEW)].blocked);
        let reply = limits.reply().unwrap();
        let new = reply.rules.iter().find(|r| r.app == NEW).unwrap();
        assert!(new.active && !new.cap_active);
    }

    #[test]
    fn a_new_version_that_cannot_be_capped_is_listed_and_capped_at_start() {
        let (limits, fake, _) = setup(true);
        cap(&limits, OLD, 125_000).unwrap();
        fake.state().fail_caps = true;
        limits.follow(&id(NEW), "A", |_| true);
        let reply = limits.reply().unwrap();
        let new = reply.rules.iter().find(|r| r.app == NEW).expect("listed");
        assert_eq!(new.up_bps, Some(125_000));
        assert!(!new.cap_active);
        fake.state().fail_caps = false;
        limits.reconcile();
        assert_eq!(held_cap(&fake, NEW), Some(125_000));
    }

    #[test]
    fn a_change_to_a_version_not_yet_listed_keeps_its_other_limit() {
        let (limits, fake, _) = setup(true);
        block(&limits, OLD).unwrap();
        cap(&limits, NEW, 125_000).unwrap();
        let both = |path: &str| (path.to_owned(), true, Some(125_000));
        assert_eq!(rows(&limits), [both(NEW), both(OLD)]);
        assert!(fake.state().applied[&id(NEW)].blocked);
    }

    #[test]
    fn unblocking_a_version_not_yet_listed_keeps_its_cap() {
        let (limits, fake, _) = setup(true);
        cap(&limits, OLD, 125_000).unwrap();
        limits.set_blocked(&id(NEW), false).unwrap();
        assert_eq!(held_cap(&fake, NEW), Some(125_000));
        assert_eq!(rows(&limits).len(), 2);
    }

    #[test]
    fn a_failed_cap_change_leaves_the_old_cap_in_place() {
        let (limits, fake, _) = setup(true);
        cap(&limits, APP, 125_000).unwrap();
        fake.state().drop_next_cap = true;
        cap(&limits, APP, 250_000).unwrap_err();
        assert_eq!(held_cap(&fake, APP), Some(125_000));
        assert_eq!(rows(&limits), [(APP.to_owned(), false, Some(125_000))]);
    }

    #[test]
    fn a_cap_that_cannot_be_put_back_at_once_is_put_back_later() {
        let (limits, fake, _) = setup(true);
        cap(&limits, APP, 125_000).unwrap();
        fake.state().drop_next_cap = true;
        fake.state().stall = true;
        cap(&limits, APP, 250_000).unwrap_err();
        assert!(!limits.reply().unwrap().rules[0].cap_active);
        assert_eq!(held_cap(&fake, APP), None);
        fake.state().fail_caps = false;
        limits.forget_read();
        assert!(limits.reply().unwrap().rules[0].cap_active);
        assert_eq!(held_cap(&fake, APP), Some(125_000));
    }

    #[test]
    fn a_new_version_that_cannot_be_saved_leaves_nothing_behind() {
        let dir = TempDir::new("limits-full");
        let path = dir.path().join("history.db");
        let history = History::from_store(Store::open(&path).unwrap());
        let fake = Fake::default();
        let limits = Limits::new(history, Box::new(fake.clone()), true);
        block(&limits, OLD).unwrap();
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch(
                "CREATE TRIGGER full BEFORE INSERT ON limits WHEN NEW.app LIKE '%1.0.10%'
                 BEGIN SELECT RAISE(ABORT, 'full'); END",
            )
            .unwrap();
        cap(&limits, NEW, 125_000).unwrap_err();
        assert!(!fake.state().applied.contains_key(&id(NEW)));
    }

    #[test]
    fn unblocking_new_versions_cannot_grow_the_list_past_its_bound() {
        let (limits, fake, history) = setup(true);
        history.with_store(|s| {
            for i in 0..199 {
                s.put_limit(&stored(&format!(r"c:\many\{i}.exe"))).unwrap();
            }
        });
        cap(&limits, OLD, 125_000).unwrap();
        limits.set_blocked(&id(NEW), false).unwrap();
        assert_eq!(rows(&limits).len(), 200);
        assert_eq!(held_cap(&fake, NEW), None);
    }

    #[test]
    fn caps_are_left_alone_while_no_app_has_one() {
        let (limits, fake, _) = setup(true);
        fake.state().problems.cap = Some("off".into());
        block(&limits, APP).unwrap();
        assert_eq!(limits.reply().unwrap().cap_problem, None);
        assert_eq!(fake.state().cap_reads, 0);
        cap(&limits, APP, 125_000).unwrap();
        assert_eq!(limits.reply().unwrap().cap_problem.as_deref(), Some("off"));
        assert!(fake.state().cap_reads > 0);
    }

    #[test]
    fn lifting_a_cap_covers_every_version() {
        let (limits, fake, _) = setup(true);
        cap(&limits, OLD, 125_000).unwrap();
        limits.follow(&id(NEW), "A", |_| true);
        limits.set_cap(&id(NEW), None).unwrap();
        assert!(rows(&limits).is_empty());
        assert!(fake.applied_paths().is_empty());
    }

    #[test]
    fn the_number_of_rules_is_bounded() {
        let (limits, _, history) = setup(true);
        history.with_store(|s| {
            for i in 0..200 {
                s.put_limit(&stored(&format!(r"c:\many\{i}.exe"))).unwrap();
            }
        });
        assert_eq!(
            block(&limits, APP).unwrap_err(),
            "Too many apps are limited."
        );
        // An app that already has a rule can still be changed.
        block(&limits, r"c:\many\0.exe").unwrap();
    }

    #[test]
    fn reconcile_adds_missing_rules_and_removes_leftovers() {
        let (limits, fake, history) = setup(true);
        history.with_store(|s| s.put_limit(&stored(APP)).unwrap());
        fake.hold(OTHER, true, None);
        limits.reconcile();
        assert_eq!(fake.applied_paths(), [APP]);
    }

    #[test]
    fn a_leftover_half_block_is_removed() {
        let (limits, fake, _) = setup(true);
        fake.state().partial.insert(id(OTHER));
        limits.reconcile();
        assert!(fake.state().partial.is_empty());
    }

    #[test]
    fn a_developer_service_has_firewall_rules_of_its_own() {
        assert_eq!(firewall_group(true), "Sluice");
        assert_ne!(firewall_group(false), firewall_group(true));
        // Uninstalling clears the rules that service made, and no others.
        assert_eq!(group_to_clear(true, true), Some("Sluice"));
        assert_eq!(group_to_clear(false, true), None);
        for real_name in [true, false] {
            assert_eq!(
                group_to_clear(real_name, false),
                Some(firewall_group(false))
            );
        }
    }

    #[test]
    fn a_second_service_removes_nothing() {
        let (limits, fake, _) = setup(false);
        fake.hold(OTHER, true, None);
        limits.reconcile();
        assert_eq!(fake.applied_paths(), [OTHER]);
    }

    #[test]
    fn an_unreadable_list_changes_no_rules() {
        let dir = TempDir::new("limits-broken");
        let path = dir.path().join("history.db");
        let history = History::from_store(Store::open(&path).unwrap());
        let fake = Fake::default();
        fake.hold(OTHER, true, None);
        let limits = Limits::new(history, Box::new(fake.clone()), true);
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch("DROP TABLE limits")
            .unwrap();

        limits.reconcile();
        assert_eq!(fake.applied_paths(), [OTHER]);
        assert_eq!(limits.reply().unwrap_err(), "limits unavailable");
        assert_eq!(block(&limits, APP).unwrap_err(), "limits unavailable");
        assert_eq!(limits.remove(&id(APP)).unwrap_err(), "limits unavailable");
        assert_eq!(fake.applied_paths(), [OTHER]);
    }

    #[test]
    fn a_new_version_keeps_the_block() {
        let (limits, fake, _) = setup(true);
        block(&limits, OLD).unwrap();
        assert!(!limits.claim_follow(&id(OLD)));
        assert!(!limits.claim_follow(&id(OTHER)));
        assert!(limits.claim_follow(&id(NEW)));
        assert!(!limits.claim_follow(&id(NEW)));
        limits.follow(&id(NEW), "A", |a| !a.0.contains("1.0.9"));
        assert_eq!(fake.applied_paths(), [NEW]);
        assert_eq!(listed(&limits), [(NEW.to_owned(), true)]);
    }

    #[test]
    fn a_version_still_installed_keeps_its_own_block() {
        let (limits, fake, _) = setup(true);
        block(&limits, OLD).unwrap();
        limits.follow(&id(NEW), "A", |_| true);
        assert_eq!(fake.applied_paths(), [NEW, OLD]);
    }

    #[test]
    fn unblocking_removes_every_version() {
        let (limits, fake, _) = setup(true);
        block(&limits, OLD).unwrap();
        limits.follow(&id(NEW), "A", |_| true);
        limits.remove(&id(NEW)).unwrap();
        assert!(fake.applied_paths().is_empty());
        assert!(listed(&limits).is_empty());
        assert!(!limits.claim_follow(&id(OLD)));
        // A follow that was already on its way adds nothing back.
        limits.follow(&id(NEW), "A", |_| true);
        assert!(fake.applied_paths().is_empty());
    }

    #[test]
    fn a_firewall_that_is_off_shows_nothing_active() {
        let (limits, fake, _) = setup(true);
        fake.state().problems.block = Some("off".into());
        block(&limits, APP).unwrap();
        assert_eq!(listed(&limits), [(APP.to_owned(), false)]);
        assert_eq!(limits.reply().unwrap().problem.as_deref(), Some("off"));
    }

    #[test]
    fn an_unapplied_rule_is_not_active() {
        let (limits, _, history) = setup(true);
        history.with_store(|s| s.put_limit(&stored(APP)).unwrap());
        assert_eq!(listed(&limits), [(APP.to_owned(), false)]);
    }

    #[test]
    fn the_firewall_is_not_read_again_until_something_changes() {
        let (limits, fake, _) = setup(true);
        block(&limits, APP).unwrap();
        assert_eq!(listed(&limits), [(APP.to_owned(), true)]);
        fake.state().applied.clear();
        assert_eq!(listed(&limits), [(APP.to_owned(), true)]); // cached
        block(&limits, OTHER).unwrap();
        assert_eq!(
            listed(&limits),
            [(APP.to_owned(), false), (OTHER.to_owned(), true)]
        );
    }
}
