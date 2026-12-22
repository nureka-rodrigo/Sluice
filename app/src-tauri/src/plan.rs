//! The data plan: how much of the allowance this cycle has used, when it will
//! run out, and a warning at half, four fifths and all of it.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use sluice_ipc::{ScopeTotals, TrafficFilter, TrafficQuery};
use tauri::{AppHandle, Manager};
use time::{Date, Month, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};

use crate::prefs::PrefsState;

const DAY: i64 = 86_400;
/// How far back the service keeps hourly data. A minute short of it, so a
/// query still counts as inside when it arrives.
const HOURLY_REACH: i64 = 31 * DAY - 60;
/// The least and most an allowance may be, in bytes.
const ALLOWANCE: std::ops::RangeInclusive<u64> = 100_000_000..=1_000_000_000_000_000;
const THRESHOLDS: [u8; 3] = [50, 80, 100];
const CHECK_EVERY: Duration = Duration::from_secs(5 * 60);
/// After a failed check, such as at sign-in before the service is up.
const RETRY: Duration = Duration::from_secs(30);

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct Plan {
    pub enabled: bool,
    pub allowance_bytes: u64,
    /// Day of the month, 1 to 31. A month without it resets on its last day.
    pub reset_day: u8,
    /// Local hour, 0 to 23.
    pub reset_hour: u8,
}

impl Default for Plan {
    fn default() -> Self {
        Self {
            enabled: false,
            allowance_bytes: 100_000_000_000,
            reset_day: 1,
            reset_hour: 0,
        }
    }
}

impl Plan {
    fn check(&self) -> Result<(), &'static str> {
        if !ALLOWANCE.contains(&self.allowance_bytes) {
            return Err("the allowance must be between 0.1 GB and 1,000,000 GB");
        }
        if !(1..=31).contains(&self.reset_day) || self.reset_hour > 23 {
            return Err("that reset day or hour does not exist");
        }
        Ok(())
    }
}

/// The last warning given, so each is given once a cycle.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Told {
    /// [`cycle_key`] of the cycle it was given in.
    pub cycle: u64,
    pub percent: u8,
}

/// The reset that started the cycle `now` is in, and the next one.
pub fn cycle(
    now: PrimitiveDateTime,
    reset_day: u8,
    reset_hour: u8,
) -> (PrimitiveDateTime, PrimitiveDateTime) {
    let reset = |year: i32, month: Month| {
        let day = reset_day.clamp(1, month.length(year));
        let date = Date::from_calendar_date(year, month, day).unwrap_or(now.date());
        let time = Time::from_hms(reset_hour.min(23), 0, 0).unwrap_or(Time::MIDNIGHT);
        PrimitiveDateTime::new(date, time)
    };
    let (year, month) = (now.year(), now.month());
    let this = reset(year, month);
    if now >= this {
        let year = if month == Month::December {
            year + 1
        } else {
            year
        };
        (this, reset(year, month.next()))
    } else {
        let year = if month == Month::January {
            year - 1
        } else {
            year
        };
        (reset(year, month.previous()), this)
    }
}

/// A cycle by the local date and hour it began, which a change of time zone
/// leaves alone.
pub fn cycle_key(start: PrimitiveDateTime) -> u64 {
    let date = u64::try_from(start.year()).unwrap_or(0) * 10_000
        + u64::from(u8::from(start.month())) * 100
        + u64::from(start.day());
    date * 100 + u64::from(start.hour())
}

/// What a plan counts: internet traffic, and bytes no address could be put to.
pub fn counted(scopes: &ScopeTotals) -> (u64, u64) {
    let bytes = |a: i64, b: i64| u64::try_from(a.saturating_add(b)).unwrap_or(0);
    (
        bytes(scopes.internet.up, scopes.unclassified.up),
        bytes(scopes.internet.down, scopes.unclassified.down),
    )
}

/// The traffic to read for a cycle that began at `start`.
pub fn usage_query(start: i64, now: i64) -> TrafficQuery {
    let start = start.max(now - HOURLY_REACH);
    TrafficQuery {
        start,
        end: now.max(start + 60),
        // A bucket of a day or more would drop the reset hour.
        bucket_secs: 3600,
        utc_offset_secs: 0,
        filter: TrafficFilter::default(),
    }
}

/// When the allowance runs out at the rate so far (averaged over at least a
/// day), or `None` when it lasts to the reset.
pub fn runs_out(used: u64, allowance: u64, start: i64, end: i64, now: i64) -> Option<i64> {
    let rate = used as f64 / (now - start).max(DAY) as f64;
    (rate * (end - start) as f64 > allowance as f64)
        .then(|| start + (allowance as f64 / rate) as i64)
}

/// The highest threshold reached that is above the last one told.
pub fn to_tell(used: u64, allowance: u64, told: u8) -> Option<u8> {
    THRESHOLDS
        .into_iter()
        .rev()
        .find(|&t| u128::from(used) * 100 >= u128::from(allowance) * u128::from(t))
        .filter(|&t| t > told)
}

fn offset_at(at: OffsetDateTime) -> UtcOffset {
    UtcOffset::local_offset_at(at).unwrap_or(UtcOffset::UTC)
}

fn to_local(unix: i64) -> PrimitiveDateTime {
    let utc = OffsetDateTime::from_unix_timestamp(unix).unwrap_or(OffsetDateTime::UNIX_EPOCH);
    let local = utc.to_offset(offset_at(utc));
    PrimitiveDateTime::new(local.date(), local.time())
}

fn from_local(local: PrimitiveDateTime) -> i64 {
    let guess = local.assume_utc();
    let near = guess.unix_timestamp() - i64::from(offset_at(guess).whole_seconds());
    // The offset at the real instant may differ from the one at the guess.
    let near = OffsetDateTime::from_unix_timestamp(near).unwrap_or(guess);
    local.assume_offset(offset_at(near)).unix_timestamp()
}

/// How the cycle in progress stands.
#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
pub struct PlanStatus {
    pub up: u64,
    pub down: u64,
    pub allowance: u64,
    /// Unix seconds.
    pub start: i64,
    pub end: i64,
    pub runs_out: Option<i64>,
    #[serde(skip)]
    pub key: u64,
}

impl PlanStatus {
    pub fn used(&self) -> u64 {
        self.up.saturating_add(self.down)
    }
}

async fn status(plan: Plan) -> Result<PlanStatus, String> {
    let now = OffsetDateTime::now_utc().unix_timestamp();
    let (first, next) = cycle(to_local(now), plan.reset_day, plan.reset_hour);
    let (start, end) = (from_local(first), from_local(next));
    let reply = crate::daemon::traffic_query(usage_query(start, now)).await?;
    let (up, down) = counted(&reply.scopes);
    let allowance = plan.allowance_bytes;
    Ok(PlanStatus {
        up,
        down,
        allowance,
        start,
        end,
        runs_out: runs_out(up.saturating_add(down), allowance, start, end, now),
        key: cycle_key(first),
    })
}

/// Bytes as the window writes them: `formatBytes` in `app/src/format.ts`.
fn bytes_text(bytes: u64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit < units.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    let digits = usize::from(unit > 0 && value < 100.0);
    format!("{value:.digits$} {}", units[unit])
}

/// Title and body of the warning at `percent`.
fn warning(percent: u8, status: &PlanStatus) -> (String, String) {
    let title = match percent {
        50 => "Half of your data plan is used".to_string(),
        100 => "Your data plan is used up".to_string(),
        other => format!("{other}% of your data plan is used"),
    };
    let start = to_local(status.start);
    let month = start.month().to_string();
    let body = format!(
        "{} of {} since {} {}.",
        bytes_text(status.used()),
        bytes_text(status.allowance),
        month.get(..3).unwrap_or(&month),
        start.day(),
    );
    (title, body)
}

/// Look once, and warn if a threshold has been passed.
async fn check(app: &AppHandle) -> Result<(), String> {
    let prefs = app.state::<PrefsState>();
    let plan = prefs.get().plan;
    if !plan.enabled {
        return Ok(());
    }
    let status = status(plan).await?;
    let mut tell = None;
    // Decided inside the update, so two checks at once give one warning.
    prefs.update(|p| {
        let told = p
            .plan_told
            .filter(|t| t.cycle == status.key)
            .map_or(0, |t| t.percent);
        // Not for a plan that was changed while the service was answering.
        if p.plan == plan {
            if let Some(percent) = to_tell(status.used(), status.allowance, told) {
                p.plan_told = Some(Told {
                    cycle: status.key,
                    percent,
                });
                tell = Some(percent);
            }
        }
    })?;
    if let Some(percent) = tell {
        let (title, body) = warning(percent, &status);
        crate::notify::show(app, &title, &body);
    }
    Ok(())
}

/// Check now, without waiting for the next round.
pub fn check_soon(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = check(&app).await {
            eprintln!("could not check the data plan: {e}");
        }
    });
}

/// Check the plan for as long as the program runs.
pub fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            let wait = match check(&app).await {
                Ok(()) => CHECK_EVERY,
                Err(_) => RETRY,
            };
            tokio::time::sleep(wait).await;
        }
    });
}

/// How the plan stands, or `None` when there is no plan.
#[tauri::command]
pub async fn plan_status(app: AppHandle) -> Result<Option<PlanStatus>, String> {
    let plan = app.state::<PrefsState>().get().plan;
    if !plan.enabled {
        return Ok(None);
    }
    status(plan).await.map(Some)
}

#[tauri::command]
pub fn prefs_set_plan(app: AppHandle, plan: Plan) -> Result<(), String> {
    plan.check()?;
    app.state::<PrefsState>().update(|p| p.plan = plan)?;
    check_soon(&app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sluice_ipc::ByteTotals;

    fn at(year: i32, month: u8, day: u8, hour: u8) -> PrimitiveDateTime {
        let month = Month::try_from(month).unwrap();
        PrimitiveDateTime::new(
            Date::from_calendar_date(year, month, day).unwrap(),
            Time::from_hms(hour, 0, 0).unwrap(),
        )
    }

    #[test]
    fn a_cycle_runs_from_reset_to_reset() {
        let now = at(2026, 12, 10, 12);
        assert_eq!(cycle(now, 5, 0), (at(2026, 12, 5, 0), at(2027, 1, 5, 0)));
        assert_eq!(
            cycle(now, 20, 0),
            (at(2026, 11, 20, 0), at(2026, 12, 20, 0))
        );
        // On the reset day the hour decides.
        assert_eq!(
            cycle(now, 10, 12),
            (at(2026, 12, 10, 12), at(2027, 1, 10, 12))
        );
        assert_eq!(
            cycle(now, 10, 13),
            (at(2026, 11, 10, 13), at(2026, 12, 10, 13))
        );
        assert_eq!(
            cycle(at(2027, 1, 2, 0), 15, 0),
            (at(2026, 12, 15, 0), at(2027, 1, 15, 0))
        );
    }

    #[test]
    fn a_short_month_resets_on_its_last_day() {
        assert_eq!(
            cycle(at(2027, 2, 28, 9), 31, 0),
            (at(2027, 2, 28, 0), at(2027, 3, 31, 0))
        );
        assert_eq!(
            cycle(at(2028, 2, 28, 9), 30, 0),
            (at(2028, 1, 30, 0), at(2028, 2, 29, 0))
        );
    }

    #[test]
    fn cycles_are_told_apart_by_their_start() {
        assert_eq!(cycle_key(at(2026, 12, 5, 7)), 2_026_120_507);
        assert_ne!(cycle_key(at(2026, 12, 5, 0)), cycle_key(at(2027, 1, 5, 0)));
    }

    #[test]
    fn local_network_traffic_is_not_counted() {
        let totals = |up, down| ByteTotals { up, down };
        let scopes = ScopeTotals {
            internet: totals(1, 10),
            local: totals(100, 1000),
            unclassified: totals(2, 20),
        };
        assert_eq!(counted(&scopes), (3, 30));
    }

    #[test]
    fn the_query_stays_within_the_hourly_data() {
        let now = 1_800_000_000;
        let q = usage_query(now - 5 * DAY, now);
        assert_eq!((q.start, q.end, q.bucket_secs), (now - 5 * DAY, now, 3600));
        // A 31 day cycle with a repeated hour, in its last hour.
        let q = usage_query(now - 31 * DAY - 3600, now);
        assert!(now - q.start < 31 * DAY);
        // At the instant of a reset the window is not empty.
        let q = usage_query(now, now);
        assert!(q.end > q.start);
    }

    #[test]
    fn the_forecast_names_the_day_the_allowance_ends() {
        let (start, end) = (0, 30 * DAY);
        // 10 a day against 300 for 30 days lasts exactly.
        assert_eq!(runs_out(100, 300, start, end, 10 * DAY), None);
        // 20 a day runs out after 15 days.
        assert_eq!(runs_out(200, 300, start, end, 10 * DAY), Some(15 * DAY));
        // The first hours count as a whole day.
        assert_eq!(runs_out(10, 300, start, end, 3600), None);
        assert_eq!(runs_out(30, 300, start, end, 3600), Some(10 * DAY));
        assert_eq!(runs_out(0, 300, start, end, DAY), None);
    }

    #[test]
    fn each_threshold_is_told_once_and_a_jump_tells_the_highest() {
        assert_eq!(to_tell(49, 100, 0), None);
        assert_eq!(to_tell(50, 100, 0), Some(50));
        assert_eq!(to_tell(60, 100, 50), None);
        assert_eq!(to_tell(85, 100, 0), Some(80));
        assert_eq!(to_tell(120, 100, 80), Some(100));
        assert_eq!(to_tell(200, 100, 100), None);
        assert_eq!(to_tell(u64::MAX, u64::MAX, 0), Some(100));
    }

    #[test]
    fn a_local_time_converts_there_and_back() {
        // Mid July and mid January, away from any clock change.
        for unix in [1_784_116_800, 1_800_014_400] {
            assert_eq!(from_local(to_local(unix)), unix);
        }
    }

    #[test]
    fn a_warning_says_how_much_of_what() {
        let status = PlanStatus {
            up: 2_000_000_000,
            down: 50_000_000_000,
            allowance: 100_000_000_000,
            start: from_local(at(2026, 12, 5, 0)),
            end: 0,
            runs_out: None,
            key: 0,
        };
        let (title, body) = warning(50, &status);
        assert_eq!(title, "Half of your data plan is used");
        assert_eq!(body, "52.0 GB of 100 GB since Dec 5.");
        assert_eq!(warning(80, &status).0, "80% of your data plan is used");
        assert_eq!(warning(100, &status).0, "Your data plan is used up");
        assert_eq!(bytes_text(999), "999 B");
    }

    #[test]
    fn a_plan_that_cannot_be_kept_is_refused() {
        let plan = |allowance_bytes, reset_day, reset_hour| Plan {
            enabled: true,
            allowance_bytes,
            reset_day,
            reset_hour,
        };
        assert!(plan(100_000_000, 31, 23).check().is_ok());
        for bad in [
            plan(0, 1, 0),
            plan(u64::MAX, 1, 0),
            plan(1_000_000_000, 0, 0),
            plan(1_000_000_000, 32, 0),
            plan(1_000_000_000, 1, 24),
        ] {
            assert!(bad.check().is_err(), "{bad:?}");
        }
    }
}
