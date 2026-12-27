//! Traffic detail: bytes per app, remote host, traffic type and scope, kept
//! per minute for 24 hours, per hour for 31 days and per day for two years.
//!
//! One closed minute is written into all three tiers in one transaction. A
//! query reads the finest tier that still holds its whole window, so the
//! graph and the lists come from the same rows and always add up.

use std::collections::HashMap;
use std::net::IpAddr;

use rusqlite::{params, Connection, OptionalExtension};

use super::{
    named_app_id, AppUsage, Bucket, Error, Plan, Result, Store, DAY, MAX_APP_ROWS, MAX_BUCKETS,
    MAX_OFFSET_SECS, MINUTE, OTHER_NAME,
};

pub(crate) const HOUR: i64 = 3_600;

/// A query whose window starts within this many seconds of now reads minutes.
/// Half an hour over a day: the last 24 hours are asked for from a round time
/// before that, and the window grows a little older while it is on show.
const MINUTE_TIER: i64 = DAY + HOUR / 2;
/// Minute rows are deleted past this age: a margin over the tier above, so a
/// window that starts just inside it still has all its rows.
pub const MINUTE_KEEP_HOURS: i64 = 25;
/// A query whose window starts within this many days of now reads hours;
/// older ones read days.
pub const HOUR_TIER_DAYS: i64 = 31;

/// Most apps, or traffic types, in one filter.
pub const MAX_FILTER_ENTRIES: usize = 32;
/// Most hosts in one filter: all that a reply lists, as a country can have
/// hundreds.
pub const MAX_FILTER_HOSTS: usize = MAX_APP_ROWS;
/// Longest filter entry, in bytes.
pub const MAX_FILTER_BYTES: usize = 1_024;

/// The host that folds hosts past the per-minute row cap and past the list
/// cap.
pub const OTHER_HOSTS: &str = "Other hosts";
/// The host for bytes an app moved that no flow accounted for.
pub const UNATTRIBUTED: &str = "(not attributed)";

/// Where the other end of a flow is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Internet,
    Local,
    /// Bytes no flow accounted for, so no address to judge.
    Unclassified,
}

impl Scope {
    fn code(self) -> i64 {
        match self {
            Scope::Internet => 0,
            Scope::Local => 1,
            Scope::Unclassified => 2,
        }
    }

    fn of_code(code: i64) -> Self {
        match code {
            0 => Scope::Internet,
            1 => Scope::Local,
            _ => Scope::Unclassified,
        }
    }
}

/// Bytes one app moved to one host over one kind of traffic, to be stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrafficRow<'a> {
    /// The app's identity: its normalised executable path.
    pub app: &'a str,
    pub app_name: &'a str,
    /// DNS name if known, else the IP.
    pub host: &'a str,
    /// The address behind a name on the internet, if it is known.
    pub ip: Option<IpAddr>,
    /// The traffic type label ("HTTPS", "DNS", "Other", ...).
    pub kind: &'a str,
    pub scope: Scope,
    pub up: u64,
    pub down: u64,
}

/// Narrow a query. Empty lists mean "no filter"; entries within a list are
/// alternatives, lists combine with AND.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TrafficFilter {
    /// App paths.
    pub apps: Vec<String>,
    /// Host names (as listed).
    pub hosts: Vec<String>,
    /// Traffic type labels.
    pub kinds: Vec<String>,
    pub scope: Option<Scope>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrafficQuery {
    /// Unix seconds. Rounded down to a bucket unit of the tier read.
    pub start: i64,
    /// Unix seconds. The last bucket ends at or after this.
    pub end: i64,
    /// Wanted bucket length: a multiple of 60. Raised to the tier's
    /// resolution (an hour, a day) when the window needs a coarser tier.
    pub bucket_secs: i64,
    /// Local time minus UTC, in seconds. Day buckets follow it.
    pub utc_offset_secs: i64,
    /// The current time, which decides which tier holds the window.
    pub now_secs: i64,
    pub filter: TrafficFilter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Totals {
    pub up: i64,
    pub down: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ScopeTotals {
    pub internet: Totals,
    pub local: Totals,
    pub unclassified: Totals,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostUsage {
    pub name: String,
    /// The last address seen behind the name. None for a host that is known
    /// by its address only, and for one on the local network.
    pub ip: Option<IpAddr>,
    /// The internet as soon as any of its bytes went there.
    pub scope: Scope,
    /// Path and name of the app that moved the most bytes to this host.
    pub top_app: String,
    pub top_app_name: String,
    pub up: i64,
    pub down: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KindUsage {
    pub name: String,
    pub up: i64,
    pub down: i64,
}

/// The answer to a [`TrafficQuery`]. Without filters the buckets, each list
/// and the scope totals all add up to the same number. With filters, each
/// list leaves out its own dimension's filter, so more rows can be added;
/// the buckets and scope totals follow every filter except scope's own.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TrafficUsage {
    /// The bucket length actually used.
    pub bucket_secs: i64,
    pub buckets: Vec<Bucket>,
    pub apps: Vec<AppUsage>,
    pub hosts: Vec<HostUsage>,
    pub kinds: Vec<KindUsage>,
    pub scopes: ScopeTotals,
    /// The same bytes as `buckets`, app by app, busiest first. Unlike
    /// `apps` they follow the app filter too.
    pub streams: Vec<Stream>,
}

/// Most apps with a stream of their own in one answer. The others share one.
pub const MAX_STREAMS: usize = 8;

/// One app's bytes in every bucket. An empty path stands for all the apps
/// past [`MAX_STREAMS`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Stream {
    pub path: String,
    pub name: String,
    pub up: Vec<i64>,
    pub down: Vec<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tier {
    Minute,
    Hour,
    Day,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dim {
    App,
    Host,
    Kind,
    Scope,
    None,
}

/// A filter turned into ids. `None` is no filter; an empty list matches
/// nothing (the names are unknown).
struct Resolved {
    apps: Option<Vec<i64>>,
    hosts: Option<Vec<i64>>,
    kinds: Option<Vec<i64>>,
    scope: Option<i64>,
}

impl Store {
    /// Add one closed minute of traffic to all three tiers in a single
    /// transaction. Rows that moved nothing are skipped.
    pub fn add_traffic_batch(
        &mut self,
        unix_secs: i64,
        utc_offset_secs: i64,
        rows: &[TrafficRow<'_>],
    ) -> Result<()> {
        let tx = self.conn.transaction()?;
        write_rows(&tx, unix_secs, utc_offset_secs, rows)?;
        tx.commit()?;
        Ok(())
    }

    /// Read traffic back as dense buckets plus the lists.
    pub fn query_traffic(&self, q: &TrafficQuery) -> Result<TrafficUsage> {
        run_query(&self.conn, q)
    }

    /// Like [`Store::query_traffic`], counting `open` too: a minute that is
    /// still in progress and not stored yet. The rows go in through the same
    /// writer as stored ones, inside a transaction that is rolled back, so the
    /// answer has exactly the shape of a stored one and nothing is kept.
    pub fn query_traffic_with_open(
        &mut self,
        q: &TrafficQuery,
        open: &OpenMinute<'_>,
    ) -> Result<TrafficUsage> {
        if open.rows.is_empty() {
            return run_query(&self.conn, q);
        }
        let tx = self.conn.transaction()?;
        write_rows(&tx, open.unix_secs, open.utc_offset_secs, open.rows)?;
        let usage = run_query(&tx, q);
        // Dropped without a commit: rolled back.
        drop(tx);
        usage
    }
}

fn resolve(conn: &Connection, f: &TrafficFilter) -> Result<Resolved> {
    let ids = |sql: &str, names: &[String]| -> Result<Option<Vec<i64>>> {
        if names.is_empty() {
            return Ok(None);
        }
        let mut out = Vec::new();
        let mut stmt = conn.prepare(sql)?;
        for name in names {
            if let Some(id) = stmt
                .query_row(params![name], |r| r.get::<_, i64>(0))
                .optional()?
            {
                out.push(id);
            }
        }
        Ok(Some(out))
    };
    Ok(Resolved {
        apps: ids("SELECT id FROM apps WHERE path = ?1", &f.apps)?,
        hosts: ids("SELECT id FROM hosts WHERE name = ?1", &f.hosts)?,
        kinds: ids("SELECT id FROM kinds WHERE name = ?1", &f.kinds)?,
        scope: f.scope.map(Scope::code),
    })
}

/// An app that gets a stream of its own.
struct Top {
    id: i64,
    path: String,
    name: String,
}

/// Bytes per bucket, for each app in `top` and for all the others together.
/// The streams that moved nothing are left out.
fn traffic_streams(
    conn: &Connection,
    plan: &Plan,
    f: &Resolved,
    top: Vec<Top>,
) -> Result<Vec<Stream>> {
    let ids: Vec<String> = top.iter().map(|t| t.id.to_string()).collect();
    let sql = format!(
        "SELECT (t.{key} - {lo}) / {step},
                CASE WHEN t.app_id IN ({ids}) THEN t.app_id END,
                SUM(t.up), SUM(t.down)
             FROM {table} t WHERE {w} GROUP BY 1, 2",
        key = plan.key,
        table = plan.table,
        lo = plan.lo,
        step = plan.step,
        ids = ids.join(","),
        w = where_clause(plan, f, Dim::None),
    );
    let n = usize::try_from(plan.n).unwrap_or(0);
    let row_of: HashMap<i64, usize> = top.iter().enumerate().map(|(i, t)| (t.id, i)).collect();
    let rest = Top {
        id: -1,
        path: String::new(),
        name: OTHER_NAME.to_owned(),
    };
    let mut streams: Vec<Stream> = top
        .into_iter()
        .chain([rest])
        .map(|t| Stream {
            path: t.path,
            name: t.name,
            up: vec![0; n],
            down: vec![0; n],
        })
        .collect();
    let last = streams.len() - 1;
    let mut stmt = conn.prepare(&sql)?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let id: Option<i64> = r.get(1)?;
        let stream = id.and_then(|id| row_of.get(&id)).copied().unwrap_or(last);
        let Some(at) = usize::try_from(r.get::<_, i64>(0)?).ok().filter(|&i| i < n) else {
            continue;
        };
        streams[stream].up[at] = r.get(2)?;
        streams[stream].down[at] = r.get(3)?;
    }
    streams.retain(|s| s.up.iter().chain(&s.down).any(|&b| b > 0));
    Ok(streams)
}

/// The graph: the streams added up. Reading it from them instead of the
/// database means the two can never disagree.
fn traffic_buckets(plan: &Plan, streams: &[Stream]) -> Vec<Bucket> {
    let sums: Vec<(i64, i64, i64)> = (0..plan.n)
        .zip(0usize..)
        .map(|(at, i)| {
            (
                at,
                streams.iter().map(|s| s.up[i]).sum(),
                streams.iter().map(|s| s.down[i]).sum(),
            )
        })
        .collect();
    plan.buckets(&sums)
}

/// The apps list, and the busiest apps the filter lets through.
fn traffic_apps(conn: &Connection, plan: &Plan, f: &Resolved) -> Result<(Vec<AppUsage>, Vec<Top>)> {
    let sql = format!(
        "SELECT t.app_id, a.path, COALESCE(a.display_name, a.path), SUM(t.up), SUM(t.down)
             FROM {table} t JOIN apps a ON a.id = t.app_id
             WHERE {w} GROUP BY t.app_id",
        table = plan.table,
        w = where_clause(plan, f, Dim::App),
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut found = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                AppUsage {
                    path: r.get(1)?,
                    name: r.get(2)?,
                    up: r.get(3)?,
                    down: r.get(4)?,
                },
            ))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    found.sort_by(|(_, a), (_, b)| {
        (b.up + b.down)
            .cmp(&(a.up + a.down))
            .then_with(|| a.path.cmp(&b.path))
    });
    let top = found
        .iter()
        .filter(|(id, _)| f.apps.as_ref().is_none_or(|ids| ids.contains(id)))
        .take(MAX_STREAMS)
        .map(|(id, a)| Top {
            id: *id,
            path: a.path.clone(),
            name: a.name.clone(),
        })
        .collect();
    let mut apps: Vec<AppUsage> = found.into_iter().map(|(_, a)| a).collect();
    if apps.len() > MAX_APP_ROWS {
        let rest = apps.split_off(MAX_APP_ROWS);
        apps.push(AppUsage {
            path: String::new(),
            name: OTHER_NAME.to_owned(),
            up: rest.iter().map(|a| a.up).sum(),
            down: rest.iter().map(|a| a.down).sum(),
        });
    }
    Ok((apps, top))
}

fn traffic_hosts(conn: &Connection, plan: &Plan, f: &Resolved) -> Result<Vec<HostUsage>> {
    let sql = format!(
        "SELECT h.name, a.path, COALESCE(a.display_name, a.path), SUM(t.up), SUM(t.down),
                MIN(t.scope), i.ip
             FROM {table} t
             JOIN hosts h ON h.id = t.host_id
             JOIN apps a ON a.id = t.app_id
             LEFT JOIN host_ips i ON i.host_id = t.host_id
             WHERE {w} GROUP BY t.host_id, t.app_id",
        table = plan.table,
        w = where_clause(plan, f, Dim::Host),
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, Option<String>>(6)?,
            ))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;

    // Sum per host; the busiest app of each host is its `top_app`.
    struct Acc {
        host: HostUsage,
        top: i64,
    }
    let mut by_host: HashMap<String, Acc> = HashMap::new();
    for (host, path, name, up, down, scope, ip) in rows {
        let acc = by_host.entry(host.clone()).or_insert_with(|| Acc {
            host: HostUsage {
                name: host,
                ip: ip.and_then(|ip| ip.parse().ok()),
                scope: Scope::of_code(scope),
                top_app: String::new(),
                top_app_name: String::new(),
                up: 0,
                down: 0,
            },
            top: -1,
        });
        acc.host.up += up;
        acc.host.down += down;
        // The internet has the lowest code.
        acc.host.scope = Scope::of_code(scope.min(acc.host.scope.code()));
        // Ties go to the smaller path, so the answer does not depend on
        // row order.
        if up + down > acc.top || (up + down == acc.top && path < acc.host.top_app) {
            acc.top = up + down;
            acc.host.top_app = path;
            acc.host.top_app_name = name;
        }
    }
    let mut hosts: Vec<HostUsage> = by_host.into_values().map(|a| a.host).collect();

    // The row that stands for "other hosts" always goes last and takes
    // what the cap cuts off.
    let mut other = HostUsage {
        name: OTHER_HOSTS.to_owned(),
        ip: None,
        scope: Scope::Unclassified,
        top_app: String::new(),
        top_app_name: String::new(),
        up: 0,
        down: 0,
    };
    let mut other_top = -1;
    let mut named: Vec<HostUsage> = Vec::with_capacity(hosts.len());
    for h in hosts.drain(..) {
        if h.name == OTHER_HOSTS {
            other = h;
            other_top = i64::MAX; // keep its own top app
        } else {
            named.push(h);
        }
    }
    named.sort_by(|a, b| {
        (b.up + b.down)
            .cmp(&(a.up + a.down))
            .then_with(|| a.name.cmp(&b.name))
    });
    if named.len() > MAX_APP_ROWS {
        for h in named.split_off(MAX_APP_ROWS) {
            other.up += h.up;
            other.down += h.down;
            other.scope = Scope::of_code(h.scope.code().min(other.scope.code()));
            if other_top != i64::MAX && h.up + h.down > other_top {
                other_top = h.up + h.down;
                other.top_app = h.top_app;
                other.top_app_name = h.top_app_name;
            }
        }
    }
    if other.up + other.down > 0 {
        named.push(other);
    }
    Ok(named)
}

fn traffic_kinds(conn: &Connection, plan: &Plan, f: &Resolved) -> Result<Vec<KindUsage>> {
    let sql = format!(
        "SELECT k.name, SUM(t.up), SUM(t.down)
             FROM {table} t JOIN kinds k ON k.id = t.kind_id
             WHERE {w} GROUP BY t.kind_id",
        table = plan.table,
        w = where_clause(plan, f, Dim::Kind),
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut kinds = stmt
        .query_map([], |r| {
            Ok(KindUsage {
                name: r.get(0)?,
                up: r.get(1)?,
                down: r.get(2)?,
            })
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    kinds.sort_by(|a, b| {
        (b.up + b.down)
            .cmp(&(a.up + a.down))
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(kinds)
}

fn traffic_scopes(conn: &Connection, plan: &Plan, f: &Resolved) -> Result<ScopeTotals> {
    let sql = format!(
        "SELECT t.scope, SUM(t.up), SUM(t.down) FROM {table} t
             WHERE {w} GROUP BY t.scope",
        table = plan.table,
        w = where_clause(plan, f, Dim::Scope),
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut totals = ScopeTotals::default();
    for (scope, up, down) in rows {
        let slot = match scope {
            0 => &mut totals.internet,
            1 => &mut totals.local,
            _ => &mut totals.unclassified,
        };
        *slot = Totals { up, down };
    }
    Ok(totals)
}

impl Store {
    /// Delete traffic rows past each tier's retention, then hosts and
    /// traffic types nothing refers to.
    pub(crate) fn prune_traffic(&self, now_secs: i64, day_cutoff: i64) -> Result<()> {
        let minute_cutoff = (now_secs - MINUTE_KEEP_HOURS * HOUR).div_euclid(MINUTE);
        let hour_cutoff = (now_secs - HOUR_TIER_DAYS * DAY).div_euclid(HOUR);
        self.conn.execute(
            "DELETE FROM traffic_minute WHERE minute < ?1",
            params![minute_cutoff],
        )?;
        self.conn.execute(
            "DELETE FROM traffic_hour WHERE hour < ?1",
            params![hour_cutoff],
        )?;
        self.conn.execute(
            "DELETE FROM traffic_day WHERE day < ?1",
            params![day_cutoff],
        )?;
        for (dict, column) in [("hosts", "host_id"), ("kinds", "kind_id")] {
            self.conn.execute(
                &format!(
                    "DELETE FROM {dict} WHERE id NOT IN (SELECT {column} FROM traffic_minute)
                                         AND id NOT IN (SELECT {column} FROM traffic_hour)
                                         AND id NOT IN (SELECT {column} FROM traffic_day)"
                ),
                [],
            )?;
        }
        Ok(())
    }
}

/// A minute still in progress, not stored yet.
#[derive(Debug, Clone, Copy)]
pub struct OpenMinute<'a> {
    /// The minute's start, in unix seconds.
    pub unix_secs: i64,
    pub utc_offset_secs: i64,
    pub rows: &'a [TrafficRow<'a>],
}

fn run_query(conn: &Connection, q: &TrafficQuery) -> Result<TrafficUsage> {
    let plan = traffic_plan(q)?;
    let filter = resolve(conn, &q.filter)?;
    let (apps, top) = traffic_apps(conn, &plan, &filter)?;
    let streams = traffic_streams(conn, &plan, &filter, top)?;
    Ok(TrafficUsage {
        bucket_secs: plan.span,
        buckets: traffic_buckets(&plan, &streams),
        apps,
        hosts: traffic_hosts(conn, &plan, &filter)?,
        kinds: traffic_kinds(conn, &plan, &filter)?,
        scopes: traffic_scopes(conn, &plan, &filter)?,
        streams,
    })
}

/// What an hour here is ahead of one in UTC, in seconds. Where clocks are half
/// an hour off, hours are kept as they are there, so that they add up to days.
fn past_the_hour(utc_offset_secs: i64) -> i64 {
    utc_offset_secs.rem_euclid(HOUR)
}

/// Add one minute of rows to all three tiers.
fn write_rows(
    conn: &Connection,
    unix_secs: i64,
    utc_offset_secs: i64,
    rows: &[TrafficRow<'_>],
) -> Result<()> {
    let minute = unix_secs.div_euclid(MINUTE);
    let hour = (unix_secs + past_the_hour(utc_offset_secs)).div_euclid(HOUR);
    let day = (unix_secs + utc_offset_secs).div_euclid(DAY);
    let mut apps: HashMap<&str, i64> = HashMap::new();
    let mut hosts: HashMap<&str, i64> = HashMap::new();
    let mut kinds: HashMap<&str, i64> = HashMap::new();
    for row in rows.iter().filter(|r| r.up > 0 || r.down > 0) {
        let app = match apps.get(row.app) {
            Some(&id) => id,
            None => {
                let id = named_app_id(conn, row.app, row.app_name)?;
                apps.insert(row.app, id);
                id
            }
        };
        let host = match hosts.get(row.host) {
            Some(&id) => id,
            None => {
                let id = dict_id(conn, "hosts", row.host)?;
                if let Some(ip) = row.ip {
                    keep_address(conn, id, ip)?;
                }
                hosts.insert(row.host, id);
                id
            }
        };
        let kind = match kinds.get(row.kind) {
            Some(&id) => id,
            None => {
                let id = dict_id(conn, "kinds", row.kind)?;
                kinds.insert(row.kind, id);
                id
            }
        };
        let (up, down) = (clamp(row.up), clamp(row.down));
        for (table, key, bucket) in [
            ("traffic_minute", "minute", minute),
            ("traffic_hour", "hour", hour),
            ("traffic_day", "day", day),
        ] {
            let sql = format!(
                "INSERT INTO {table} ({key}, app_id, host_id, kind_id, scope, up, down)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                     ON CONFLICT({key}, app_id, host_id, kind_id, scope)
                     DO UPDATE SET up = up + ?6, down = down + ?7"
            );
            conn.prepare_cached(&sql)?.execute(params![
                bucket,
                app,
                host,
                kind,
                row.scope.code(),
                up,
                down
            ])?;
        }
    }
    Ok(())
}

/// Validate the query and pick the tier and bucket geometry.
fn traffic_plan(q: &TrafficQuery) -> Result<Plan> {
    if q.end <= q.start {
        return Err(Error::BadQuery("end is not after start"));
    }
    if q.bucket_secs < MINUTE || q.bucket_secs % MINUTE != 0 {
        return Err(Error::BadQuery("bucket is not a whole number of minutes"));
    }
    if q.utc_offset_secs.abs() > MAX_OFFSET_SECS {
        return Err(Error::BadQuery("UTC offset out of range"));
    }
    for (list, most) in [
        (&q.filter.apps, MAX_FILTER_ENTRIES),
        (&q.filter.hosts, MAX_FILTER_HOSTS),
        (&q.filter.kinds, MAX_FILTER_ENTRIES),
    ] {
        if list.len() > most || list.iter().any(|n| n.len() > MAX_FILTER_BYTES) {
            return Err(Error::BadQuery("filter too large"));
        }
    }

    let tier = if q.bucket_secs >= DAY || q.start < q.now_secs - HOUR_TIER_DAYS * DAY {
        Tier::Day
    } else if q.start < q.now_secs - MINUTE_TIER {
        Tier::Hour
    } else {
        Tier::Minute
    };
    let (table, key, unit, local_offset, bucket) = match tier {
        Tier::Minute => ("traffic_minute", "minute", MINUTE, None, q.bucket_secs),
        Tier::Hour => (
            "traffic_hour",
            "hour",
            HOUR,
            None,
            round_up(q.bucket_secs, HOUR),
        ),
        Tier::Day => (
            "traffic_day",
            "day",
            DAY,
            Some(q.utc_offset_secs),
            round_up(q.bucket_secs, DAY),
        ),
    };
    let shift = match tier {
        Tier::Minute => 0,
        Tier::Hour => past_the_hour(q.utc_offset_secs),
        Tier::Day => q.utc_offset_secs,
    };
    let lo = (q.start + shift).div_euclid(unit);
    let origin = lo * unit - shift;
    let n = (q.end - origin + bucket - 1) / bucket;
    if n > MAX_BUCKETS {
        return Err(Error::BadQuery("too many buckets"));
    }
    let step = bucket / unit;
    Ok(Plan {
        table,
        key,
        lo,
        hi: lo + n * step,
        step,
        n,
        origin,
        span: bucket,
        local_offset,
    })
}

fn round_up(value: i64, unit: i64) -> i64 {
    (value + unit - 1) / unit * unit
}

/// The WHERE clause for a plan and filter, leaving out `skip`'s filter. Every
/// value is a number the store computed, so it is written into the SQL.
fn where_clause(plan: &Plan, f: &Resolved, skip: Dim) -> String {
    let mut w = format!(
        "t.{key} >= {lo} AND t.{key} < {hi}",
        key = plan.key,
        lo = plan.lo,
        hi = plan.hi
    );
    for (dim, column, ids) in [
        (Dim::App, "t.app_id", &f.apps),
        (Dim::Host, "t.host_id", &f.hosts),
        (Dim::Kind, "t.kind_id", &f.kinds),
    ] {
        if dim == skip {
            continue;
        }
        if let Some(ids) = ids {
            if ids.is_empty() {
                w.push_str(" AND 0");
            } else {
                let list: Vec<String> = ids.iter().map(i64::to_string).collect();
                w.push_str(&format!(" AND {column} IN ({})", list.join(",")));
            }
        }
    }
    if skip != Dim::Scope {
        if let Some(scope) = f.scope {
            w.push_str(&format!(" AND t.scope = {scope}"));
        }
    }
    w
}

/// Id for a dictionary entry, creating it on first sight. `table` is one of
/// the two dictionary table names, never user input.
fn dict_id(conn: &Connection, table: &str, name: &str) -> Result<i64> {
    conn.prepare_cached(&format!(
        "INSERT INTO {table} (name) VALUES (?1) ON CONFLICT(name) DO NOTHING"
    ))?
    .execute(params![name])?;
    Ok(conn
        .prepare_cached(&format!("SELECT id FROM {table} WHERE name = ?1"))?
        .query_row(params![name], |r| r.get(0))?)
}

/// Remember the address behind a host. Most of the time it is the one that is
/// there already, and nothing is written.
fn keep_address(conn: &Connection, host: i64, ip: IpAddr) -> Result<()> {
    conn.prepare_cached(
        "INSERT INTO host_ips (host_id, ip) VALUES (?1, ?2)
             ON CONFLICT(host_id) DO UPDATE SET ip = ?2 WHERE ip <> ?2",
    )?
    .execute(params![host, ip.to_string()])?;
    Ok(())
}

fn clamp(bytes: u64) -> i64 {
    i64::try_from(bytes).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DAY_RETENTION_DAYS;

    /// A Monday, 00:00 UTC.
    const T0: i64 = 20_000 * DAY;

    fn row<'a>(
        app: &'a str,
        host: &'a str,
        kind: &'a str,
        scope: Scope,
        up: u64,
        down: u64,
    ) -> TrafficRow<'a> {
        TrafficRow {
            app,
            app_name: app,
            host,
            ip: None,
            kind,
            scope,
            up,
            down,
        }
    }

    /// Internet traffic to a named host at an address.
    fn at<'a>(host: &'a str, ip: &str) -> TrafficRow<'a> {
        TrafficRow {
            ip: Some(ip.parse().unwrap()),
            ..row("a.exe", host, "HTTPS", Scope::Internet, 1, 10)
        }
    }

    fn address_of(u: &TrafficUsage, host: &str) -> Option<String> {
        let host = u.hosts.iter().find(|h| h.name == host).unwrap();
        host.ip.map(|ip| ip.to_string())
    }

    fn q(start: i64, end: i64, bucket_secs: i64, now_secs: i64) -> TrafficQuery {
        TrafficQuery {
            start,
            end,
            bucket_secs,
            utc_offset_secs: 0,
            now_secs,
            filter: TrafficFilter::default(),
        }
    }

    fn sum(rows: impl Iterator<Item = (i64, i64)>) -> i64 {
        rows.map(|(u, d)| u + d).sum()
    }

    /// Every list, the buckets and the scope totals describe the same bytes.
    fn assert_adds_up(u: &TrafficUsage) -> i64 {
        let total = sum(u.buckets.iter().map(|b| (b.up, b.down)));
        assert_eq!(total, sum(u.apps.iter().map(|a| (a.up, a.down))), "apps");
        assert_eq!(total, sum(u.hosts.iter().map(|h| (h.up, h.down))), "hosts");
        assert_eq!(total, sum(u.kinds.iter().map(|k| (k.up, k.down))), "kinds");
        assert_streams_add_up(u);
        let s = &u.scopes;
        assert_eq!(
            total,
            [s.internet, s.local, s.unclassified]
                .iter()
                .map(|t| t.up + t.down)
                .sum::<i64>(),
            "scopes"
        );
        total
    }

    /// In every bucket the streams hold the bytes the graph shows.
    fn assert_streams_add_up(u: &TrafficUsage) {
        for s in &u.streams {
            assert_eq!(
                (s.up.len(), s.down.len()),
                (u.buckets.len(), u.buckets.len())
            );
        }
        for (i, b) in u.buckets.iter().enumerate() {
            let up: i64 = u.streams.iter().map(|s| s.up[i]).sum();
            let down: i64 = u.streams.iter().map(|s| s.down[i]).sum();
            assert_eq!((up, down), (b.up, b.down), "bucket {i}");
        }
    }

    fn sample(store: &mut Store, at: i64) {
        store
            .add_traffic_batch(
                at,
                0,
                &[
                    row(
                        "steam.exe",
                        "cdn.steam.com",
                        "HTTPS",
                        Scope::Internet,
                        10,
                        1_000,
                    ),
                    row("steam.exe", "192.168.1.5", "SMB", Scope::Local, 5, 50),
                    row(
                        "chrome.exe",
                        "cdn.steam.com",
                        "HTTPS",
                        Scope::Internet,
                        1,
                        100,
                    ),
                    row("chrome.exe", "8.8.8.8", "DNS", Scope::Internet, 2, 3),
                    row("idle.exe", "x", "Other", Scope::Internet, 0, 0),
                    row(
                        "steam.exe",
                        UNATTRIBUTED,
                        "Other",
                        Scope::Unclassified,
                        7,
                        70,
                    ),
                ],
            )
            .unwrap();
    }

    #[test]
    fn lists_buckets_and_scopes_add_up() {
        let mut store = Store::open_in_memory().unwrap();
        sample(&mut store, T0 + 100);
        sample(&mut store, T0 + 100 + 120);

        let u = store.query_traffic(&q(T0, T0 + 600, 60, T0 + 600)).unwrap();

        assert_eq!(assert_adds_up(&u), 2 * (1_010 + 55 + 101 + 5 + 77));
        assert_eq!(u.bucket_secs, 60);
        assert_eq!(u.buckets.len(), 10);
        // Idle rows write nothing.
        assert!(!u.hosts.iter().any(|h| h.name == "x"));
        // Busiest first.
        assert_eq!(u.apps[0].path, "steam.exe");
        assert_eq!(u.hosts[0].name, "cdn.steam.com");
        assert_eq!(u.kinds[0].name, "HTTPS");
        assert_eq!(u.scopes.local.down, 100);
        assert_eq!(u.scopes.unclassified.up, 14);
    }

    #[test]
    fn a_host_lists_its_busiest_app() {
        let mut store = Store::open_in_memory().unwrap();
        sample(&mut store, T0);

        let u = store.query_traffic(&q(T0, T0 + 60, 60, T0 + 60)).unwrap();

        let host = u.hosts.iter().find(|h| h.name == "cdn.steam.com").unwrap();
        assert_eq!(host.top_app, "steam.exe");
        assert_eq!((host.up, host.down), (11, 1_100));
    }

    #[test]
    fn a_host_keeps_its_last_address() {
        let mut store = Store::open_in_memory().unwrap();
        let read = |store: &Store| store.query_traffic(&q(T0, T0 + 300, 60, T0 + 300)).unwrap();

        store
            .add_traffic_batch(T0, 0, &[at("cdn.example.com", "203.0.113.9")])
            .unwrap();
        assert_eq!(
            address_of(&read(&store), "cdn.example.com").as_deref(),
            Some("203.0.113.9")
        );

        store
            .add_traffic_batch(T0 + 60, 0, &[at("cdn.example.com", "2001:db8::7")])
            .unwrap();
        assert_eq!(
            address_of(&read(&store), "cdn.example.com").as_deref(),
            Some("2001:db8::7")
        );

        // A minute that does not know it takes nothing away.
        let unknown = row("a.exe", "cdn.example.com", "HTTPS", Scope::Internet, 1, 1);
        store.add_traffic_batch(T0 + 120, 0, &[unknown]).unwrap();
        assert_eq!(
            address_of(&read(&store), "cdn.example.com").as_deref(),
            Some("2001:db8::7")
        );
    }

    #[test]
    fn a_host_says_where_it_is() {
        let mut store = Store::open_in_memory().unwrap();
        sample(&mut store, T0);
        // The same name inside and outside of the local network.
        for scope in [Scope::Local, Scope::Internet] {
            store
                .add_traffic_batch(T0, 0, &[row("a.exe", "both.example", "HTTPS", scope, 1, 1)])
                .unwrap();
        }

        let u = store.query_traffic(&q(T0, T0 + 60, 60, T0 + 60)).unwrap();

        let scope = |name: &str| u.hosts.iter().find(|h| h.name == name).unwrap().scope;
        assert_eq!(scope("cdn.steam.com"), Scope::Internet);
        assert_eq!(scope("192.168.1.5"), Scope::Local);
        assert_eq!(scope(UNATTRIBUTED), Scope::Unclassified);
        assert_eq!(scope("both.example"), Scope::Internet);
        assert!(u.hosts.iter().all(|h| h.ip.is_none()));
    }

    #[test]
    fn a_damaged_address_is_none() {
        let mut store = Store::open_in_memory().unwrap();
        store
            .add_traffic_batch(T0, 0, &[at("cdn.example.com", "203.0.113.9")])
            .unwrap();
        store
            .conn
            .execute("UPDATE host_ips SET ip = 'not an address'", [])
            .unwrap();

        let u = store.query_traffic(&q(T0, T0 + 60, 60, T0 + 60)).unwrap();

        assert_eq!(address_of(&u, "cdn.example.com"), None);
        assert_eq!(assert_adds_up(&u), 11);
    }

    #[test]
    fn as_many_hosts_as_a_reply_lists_can_be_filtered_on() {
        let mut store = Store::open_in_memory().unwrap();
        let names: Vec<String> = (0..=MAX_FILTER_HOSTS).map(|i| format!("h{i}")).collect();
        let rows: Vec<TrafficRow> = names
            .iter()
            .map(|n| row("a.exe", n, "HTTPS", Scope::Internet, 0, 1))
            .collect();
        store.add_traffic_batch(T0, 0, &rows).unwrap();
        let mut query = q(T0, T0 + 60, 60, T0 + 60);

        query.filter.hosts = names[..MAX_FILTER_HOSTS].to_vec();
        let u = store.query_traffic(&query).unwrap();
        assert_eq!(u.buckets[0].down, MAX_FILTER_HOSTS as i64);

        query.filter.hosts = names;
        assert!(matches!(
            store.query_traffic(&query),
            Err(Error::BadQuery(_))
        ));
    }

    #[test]
    fn filters_narrow_the_graph_and_other_lists_but_not_their_own() {
        let mut store = Store::open_in_memory().unwrap();
        sample(&mut store, T0);
        let mut query = q(T0, T0 + 60, 60, T0 + 60);
        let unfiltered = store.query_traffic(&query).unwrap();

        query.filter.apps = vec!["chrome.exe".into()];
        let u = store.query_traffic(&query).unwrap();

        // The graph and the other lists follow the app filter...
        assert_eq!(sum(u.buckets.iter().map(|b| (b.up, b.down))), 106);
        assert_eq!(
            u.hosts.iter().map(|h| h.name.as_str()).collect::<Vec<_>>(),
            ["cdn.steam.com", "8.8.8.8"]
        );
        assert_eq!(u.kinds.len(), 2);
        // ...the app list itself still shows everyone.
        assert_eq!(u.apps, unfiltered.apps);

        query.filter.hosts = vec!["8.8.8.8".into()];
        let u = store.query_traffic(&query).unwrap();
        assert_eq!(sum(u.buckets.iter().map(|b| (b.up, b.down))), 5);
        // The hosts list leaves out its own filter: chrome's two hosts.
        assert_eq!(u.hosts.len(), 2);

        query.filter = TrafficFilter {
            scope: Some(Scope::Local),
            ..TrafficFilter::default()
        };
        let u = store.query_traffic(&query).unwrap();
        assert_eq!(sum(u.buckets.iter().map(|b| (b.up, b.down))), 55);
        // Scope totals leave out the scope filter: both sides stay visible.
        assert!(u.scopes.internet.down > 0 && u.scopes.local.down > 0);
    }

    #[test]
    fn each_app_has_a_stream_that_follows_every_filter() {
        let mut store = Store::open_in_memory().unwrap();
        sample(&mut store, T0);
        sample(&mut store, T0 + 120);
        let mut query = q(T0, T0 + 180, 60, T0 + 180);

        let u = store.query_traffic(&query).unwrap();

        let names: Vec<_> = u.streams.iter().map(|s| s.path.as_str()).collect();
        assert_eq!(names, ["steam.exe", "chrome.exe"]); // busiest first
        assert_eq!(u.streams[0].down, [1_120, 0, 1_120]);
        assert_eq!(u.streams[1].up, [3, 0, 3]);

        for filter in [
            TrafficFilter {
                apps: vec!["chrome.exe".into()],
                ..TrafficFilter::default()
            },
            TrafficFilter {
                hosts: vec!["cdn.steam.com".into()],
                ..TrafficFilter::default()
            },
            TrafficFilter {
                kinds: vec!["DNS".into(), "SMB".into()],
                scope: Some(Scope::Local),
                ..TrafficFilter::default()
            },
            TrafficFilter {
                apps: vec!["no-such-app.exe".into()],
                ..TrafficFilter::default()
            },
        ] {
            query.filter = filter;
            let u = store.query_traffic(&query).unwrap();
            assert_streams_add_up(&u);
            assert!(u.streams.iter().all(|s| sum(s
                .up
                .iter()
                .copied()
                .zip(s.down.iter().copied()))
                > 0));
        }
    }

    #[test]
    fn apps_past_the_limit_share_the_last_stream() {
        let mut store = Store::open_in_memory().unwrap();
        let names: Vec<String> = (0..MAX_STREAMS + 3)
            .map(|i| format!("app{i}.exe"))
            .collect();
        let rows: Vec<_> = names
            .iter()
            .enumerate()
            .map(|(i, n)| row(n, "h", "HTTPS", Scope::Internet, 1, 100 - i as u64))
            .collect();
        store.add_traffic_batch(T0, 0, &rows).unwrap();

        let u = store.query_traffic(&q(T0, T0 + 60, 60, T0 + 60)).unwrap();

        assert_streams_add_up(&u);
        assert_eq!(u.streams.len(), MAX_STREAMS + 1);
        assert_eq!(u.streams[0].path, "app0.exe");
        let rest = u.streams.last().unwrap();
        assert_eq!((rest.path.as_str(), rest.name.as_str()), ("", OTHER_NAME));
        assert_eq!(rest.up, [3]);
    }

    #[test]
    fn unknown_filter_names_match_nothing() {
        let mut store = Store::open_in_memory().unwrap();
        sample(&mut store, T0);
        let mut query = q(T0, T0 + 60, 60, T0 + 60);
        query.filter.kinds = vec!["NoSuchKind".into()];

        let u = store.query_traffic(&query).unwrap();

        assert_eq!(sum(u.buckets.iter().map(|b| (b.up, b.down))), 0);
        assert!(u.hosts.is_empty());
        assert!(!u.kinds.is_empty()); // its own dimension is not filtered
    }

    #[test]
    fn windows_older_than_a_day_read_hours_and_raise_the_bucket() {
        let mut store = Store::open_in_memory().unwrap();
        let now = T0 + 5 * DAY;
        // Two minutes of the same hour, two days ago.
        sample(&mut store, now - 2 * DAY + 60);
        sample(&mut store, now - 2 * DAY + 600);

        let u = store
            .query_traffic(&q(now - 3 * DAY, now - DAY, 300, now))
            .unwrap();

        assert_eq!(u.bucket_secs, HOUR);
        assert_eq!(assert_adds_up(&u), 2 * (1_010 + 55 + 101 + 5 + 77));
        let busy: Vec<_> = u.buckets.iter().filter(|b| b.up + b.down > 0).collect();
        assert_eq!(busy.len(), 1); // one hour bucket holds both minutes
    }

    #[test]
    fn the_last_24_hours_read_minutes_from_the_round_time_they_start_at() {
        let mut store = Store::open_in_memory().unwrap();
        // 24 hours before this is 12:04, and its five minutes start at 12:00.
        let now = T0 + 5 * DAY + 12 * HOUR + 4 * MINUTE;
        let start = now - DAY - 4 * MINUTE;
        sample(&mut store, start);
        sample(&mut store, start + 10 * MINUTE);

        let u = store.query_traffic(&q(start, now, 300, now)).unwrap();

        assert_eq!(u.bucket_secs, 300);
        assert_eq!(u.buckets[0].start, start);
        let busy: Vec<_> = u.buckets.iter().filter(|b| b.up + b.down > 0).collect();
        assert_eq!(busy.len(), 2);

        // Its first minutes alone, too.
        let u = store
            .query_traffic(&q(start, start + 5 * MINUTE, 60, now))
            .unwrap();
        assert_eq!((u.bucket_secs, u.buckets.len()), (60, 5));
    }

    #[test]
    fn day_buckets_and_old_windows_read_days_in_local_time() {
        let mut store = Store::open_in_memory().unwrap();
        let offset = 5 * 3_600 + 1_800;
        let now = T0 + 100 * DAY;
        // 20:00 UTC is 01:30 the next local day.
        let at = T0 + 20 * 3_600;
        store
            .add_traffic_batch(
                at,
                offset,
                &[row("a.exe", "h", "HTTPS", Scope::Internet, 1, 2)],
            )
            .unwrap();
        let mut query = q(T0, T0 + 3 * DAY, DAY, now);
        query.utc_offset_secs = offset;

        let u = store.query_traffic(&query).unwrap();

        assert_eq!(u.bucket_secs, DAY);
        assert_eq!(u.buckets[0].start, T0 - offset);
        // Local day 1, not day 0.
        assert_eq!((u.buckets[0].down, u.buckets[1].down), (0, 2));
        assert_adds_up(&u);

        // A short bucket on a window past the hour tier also reads days.
        query.bucket_secs = HOUR;
        assert_eq!(store.query_traffic(&query).unwrap().bucket_secs, DAY);
    }

    #[test]
    fn hours_begin_with_the_local_hour_where_clocks_are_half_an_hour_off() {
        let mut store = Store::open_in_memory().unwrap();
        let offset = 5 * HOUR + 1_800;
        // Local midnight of three days ago, to the next one.
        let (from, to) = (T0 + 10 * DAY - offset, T0 + 11 * DAY - offset);
        let now = to + 2 * DAY;
        // A byte a minute, from an hour before that day to an hour after it.
        for minute in -60..(DAY + HOUR) / MINUTE {
            store
                .add_traffic_batch(
                    from + minute * MINUTE,
                    offset,
                    &[row("a.exe", "h", "HTTPS", Scope::Internet, 0, 1)],
                )
                .unwrap();
        }
        let mut query = q(from, to, HOUR, now);
        query.utc_offset_secs = offset;

        let u = store.query_traffic(&query).unwrap();

        assert_eq!((u.bucket_secs, u.buckets.len()), (HOUR, 24));
        assert_eq!(u.buckets[0].start, from);
        assert_eq!(u.buckets.iter().map(|b| b.down).sum::<i64>(), 1_440);
        // The day as such says the same.
        query.bucket_secs = DAY;
        assert_eq!(store.query_traffic(&query).unwrap().buckets[0].down, 1_440);
    }

    #[test]
    fn hosts_past_the_cap_fold_into_other_hosts() {
        let mut store = Store::open_in_memory().unwrap();
        let names: Vec<String> = (0..MAX_APP_ROWS + 3).map(|i| format!("h{i}")).collect();
        let mut rows: Vec<TrafficRow> = names
            .iter()
            .enumerate()
            .map(|(i, n)| row("a.exe", n, "HTTPS", Scope::Internet, 0, 1_000 - i as u64))
            .collect();
        // The daemon's own overflow row is a host of the same name.
        rows.push(row("a.exe", OTHER_HOSTS, "HTTPS", Scope::Internet, 0, 5));
        store.add_traffic_batch(T0, 0, &rows).unwrap();

        let u = store.query_traffic(&q(T0, T0 + 60, 60, T0 + 60)).unwrap();

        assert_eq!(u.hosts.len(), MAX_APP_ROWS + 1);
        let last = u.hosts.last().unwrap();
        assert_eq!(last.name, OTHER_HOSTS);
        assert_eq!(
            sum(u.hosts.iter().map(|h| (h.up, h.down))),
            u.buckets[0].down
        );
        assert_eq!(u.hosts.iter().filter(|h| h.name == OTHER_HOSTS).count(), 1);
    }

    #[test]
    fn apps_past_the_cap_fold_into_other() {
        let mut store = Store::open_in_memory().unwrap();
        let names: Vec<String> = (0..MAX_APP_ROWS + 2).map(|i| format!("a{i}.exe")).collect();
        let rows: Vec<TrafficRow> = names
            .iter()
            .map(|n| row(n, "h", "HTTPS", Scope::Internet, 0, 10))
            .collect();
        store.add_traffic_batch(T0, 0, &rows).unwrap();

        let u = store.query_traffic(&q(T0, T0 + 60, 60, T0 + 60)).unwrap();

        assert_eq!(u.apps.len(), MAX_APP_ROWS + 1);
        let other = u.apps.last().unwrap();
        assert_eq!((other.path.as_str(), other.name.as_str()), ("", OTHER_NAME));
        assert_adds_up(&u);
    }

    #[test]
    fn prune_keeps_each_tier_to_its_retention() {
        let mut store = Store::open_in_memory().unwrap();
        let now = T0 + 800 * DAY;
        for (age, host) in [
            (26 * HOUR, "old-minute"),
            (HOUR_TIER_DAYS * DAY + HOUR, "old-hour"),
            ((DAY_RETENTION_DAYS + 1) * DAY, "old-day"),
            (60, "fresh"),
        ] {
            store
                .add_traffic_batch(
                    now - age,
                    0,
                    &[row("a.exe", host, "Odd", Scope::Internet, 1, 1)],
                )
                .unwrap();
        }
        let count = |store: &Store, table: &str| -> i64 {
            store
                .conn
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
                .unwrap()
        };

        store.prune(now, 0).unwrap();

        // minute: only "fresh"; hour: "old-minute" and "fresh"; day: the
        // three inside two years.
        assert_eq!(count(&store, "traffic_minute"), 1);
        assert_eq!(count(&store, "traffic_hour"), 2);
        assert_eq!(count(&store, "traffic_day"), 3);
        // "old-day" is gone from every tier, so is its host entry.
        assert_eq!(count(&store, "hosts"), 3);
        assert_eq!(count(&store, "kinds"), 1);
    }

    #[test]
    fn a_forgotten_host_takes_its_address_along() {
        let mut store = Store::open_in_memory().unwrap();
        let now = T0 + 800 * DAY;
        let old = now - (DAY_RETENTION_DAYS + 1) * DAY;
        store
            .add_traffic_batch(old, 0, &[at("gone.example", "203.0.113.1")])
            .unwrap();
        store
            .add_traffic_batch(now, 0, &[at("here.example", "203.0.113.2")])
            .unwrap();

        store.prune(now, 0).unwrap();

        let left: Vec<String> = store
            .conn
            .prepare("SELECT ip FROM host_ips")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(left, ["203.0.113.2"]);
    }

    #[test]
    fn prune_keeps_apps_that_only_traffic_refers_to() {
        let mut store = Store::open_in_memory().unwrap();
        let now = T0 + 10 * DAY;
        store
            .add_traffic_batch(now, 0, &[row("a.exe", "h", "HTTPS", Scope::Internet, 1, 1)])
            .unwrap();

        store.prune(now, 0).unwrap();

        let u = store
            .query_traffic(&q(now - 60, now + 60, 60, now + 60))
            .unwrap();
        assert_eq!(u.apps.len(), 1);
    }

    #[test]
    fn bad_traffic_queries_are_refused() {
        let store = Store::open_in_memory().unwrap();
        let bad =
            |query: TrafficQuery| matches!(store.query_traffic(&query), Err(Error::BadQuery(_)));
        let now = T0 + 10 * DAY;

        assert!(bad(q(now, now, 60, now))); // empty
        assert!(bad(q(now - 600, now, 90, now))); // not whole minutes
        assert!(bad(q(now - 60, now + 4_000 * 60, 60, now))); // too many buckets
        let mut far = q(now - 60, now, 60, now);
        far.utc_offset_secs = MAX_OFFSET_SECS + 1;
        assert!(bad(far));
        let mut many = q(now - 60, now, 60, now);
        many.filter.apps = (0..=MAX_FILTER_ENTRIES).map(|i| i.to_string()).collect();
        assert!(bad(many));
        let mut long = q(now - 60, now, 60, now);
        long.filter.hosts = vec!["x".repeat(MAX_FILTER_BYTES + 1)];
        assert!(bad(long));
        assert!(!bad(q(now - MAX_BUCKETS * 60, now, 60, now)));
    }

    #[test]
    fn an_open_minute_counts_in_a_query_and_is_not_kept() {
        let mut store = Store::open_in_memory().unwrap();
        sample(&mut store, T0); // a stored minute
        let open = [row("steam.exe", "new.host", "QUIC", Scope::Internet, 4, 40)];
        let query = q(T0, T0 + 180, 60, T0 + 180);

        let with = store
            .query_traffic_with_open(
                &query,
                &OpenMinute {
                    unix_secs: T0 + 120,
                    utc_offset_secs: 0,
                    rows: &open,
                },
            )
            .unwrap();

        // The stored minute plus the open one, adding up everywhere.
        assert_eq!(assert_adds_up(&with), 1_010 + 55 + 101 + 5 + 77 + 44);
        assert_eq!(with.buckets[2].down, 40);
        assert!(with.hosts.iter().any(|h| h.name == "new.host"));
        assert!(with.kinds.iter().any(|k| k.name == "QUIC"));

        // Nothing was stored: the same query without it has none of it, and
        // the new host and type are not in the dictionaries.
        let without = store.query_traffic(&query).unwrap();
        assert_eq!(without.buckets[2].down, 0);
        assert!(!without.hosts.iter().any(|h| h.name == "new.host"));
        let hosts: i64 = store
            .conn
            .query_row(
                "SELECT COUNT(*) FROM hosts WHERE name = 'new.host'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(hosts, 0);

        // No open rows: the plain query.
        let empty = store
            .query_traffic_with_open(
                &query,
                &OpenMinute {
                    unix_secs: T0 + 120,
                    utc_offset_secs: 0,
                    rows: &[],
                },
            )
            .unwrap();
        assert_eq!(empty, without);
    }

    #[test]
    fn an_open_minute_brings_its_address_and_leaves_none() {
        let mut store = Store::open_in_memory().unwrap();
        store
            .add_traffic_batch(T0, 0, &[at("cdn.example.com", "203.0.113.9")])
            .unwrap();
        let query = q(T0, T0 + 180, 60, T0 + 180);

        let with = store
            .query_traffic_with_open(
                &query,
                &OpenMinute {
                    unix_secs: T0 + 120,
                    utc_offset_secs: 0,
                    rows: &[
                        at("cdn.example.com", "203.0.113.10"),
                        at("new.example", "203.0.113.11"),
                    ],
                },
            )
            .unwrap();

        assert_eq!(
            address_of(&with, "cdn.example.com").as_deref(),
            Some("203.0.113.10")
        );
        assert_eq!(
            address_of(&with, "new.example").as_deref(),
            Some("203.0.113.11")
        );
        let without = store.query_traffic(&query).unwrap();
        assert_eq!(
            address_of(&without, "cdn.example.com").as_deref(),
            Some("203.0.113.9")
        );
    }

    #[test]
    fn a_version_11_database_gains_the_addresses() {
        let mut old = Store::open_in_memory().unwrap();
        sample(&mut old, T0);
        old.conn
            .execute_batch("DROP TABLE host_ips; PRAGMA user_version=11")
            .unwrap();

        let mut store = Store::init(old.conn).unwrap();
        let read = |store: &Store| store.query_traffic(&q(T0, T0 + 60, 60, T0 + 60)).unwrap();

        let u = read(&store);
        assert_eq!(assert_adds_up(&u), 1_010 + 55 + 101 + 5 + 77);
        assert_eq!(address_of(&u, "cdn.steam.com"), None);

        store
            .add_traffic_batch(T0, 0, &[at("cdn.steam.com", "203.0.113.9")])
            .unwrap();
        assert_eq!(
            address_of(&read(&store), "cdn.steam.com").as_deref(),
            Some("203.0.113.9")
        );
    }

    #[test]
    fn a_version_2_database_gains_the_traffic_tables() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE apps (id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE, display_name TEXT);
             CREATE TABLE usage_minute (minute INTEGER NOT NULL, app_id INTEGER NOT NULL, up INTEGER NOT NULL DEFAULT 0, down INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (minute, app_id)) WITHOUT ROWID;
             CREATE TABLE usage_day (day INTEGER NOT NULL, app_id INTEGER NOT NULL, up INTEGER NOT NULL DEFAULT 0, down INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (day, app_id)) WITHOUT ROWID;
             PRAGMA user_version=2;",
        )
        .unwrap();

        let mut store = Store::init(conn).unwrap();
        sample(&mut store, T0);

        let u = store.query_traffic(&q(T0, T0 + 60, 60, T0 + 60)).unwrap();
        assert_adds_up(&u);
    }
}
