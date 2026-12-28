//! The local date and time, from the system's time zone.

use crate::history::unix_secs;

/// The local time of now.
pub fn now() -> libc::tm {
    at(unix_secs())
}

fn at(unix_secs: i64) -> libc::tm {
    // SAFETY: the structure is plain numbers and a pointer that may be null.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let secs = unix_secs as libc::time_t;
    // SAFETY: both pointers are valid for the call. `tzset` first, as
    // `localtime_r` alone keeps the zone that was set at the first call.
    unsafe {
        libc::tzset();
        libc::localtime_r(&secs, &mut tm);
    }
    tm
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fields_and_the_offset_agree() {
        // 2026-12-28 12:34:56 UTC.
        let secs = 1_798_461_296;
        let tm = at(secs);
        let local = secs + tm.tm_gmtoff;
        assert_eq!(i64::from(tm.tm_hour), local.rem_euclid(86_400) / 3_600);
        assert_eq!(i64::from(tm.tm_min), local.rem_euclid(3_600) / 60);
        assert_eq!(tm.tm_year, 126);
    }
}
