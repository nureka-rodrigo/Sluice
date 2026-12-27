//! Host names from `Microsoft-Windows-DNS-Client` query-completed events.
//!
//! The ETW callback hands each answer to a [`sluice_core::NameCache`], which
//! maps the answered addresses to the queried name per process. Nothing here
//! touches the OS.

use std::net::IpAddr;

use sluice_core::canonical;

/// Parses a DNS-Client `QueryResults` string into `out`.
///
/// Entries are separated by `;`. Each is an address (`93.184.216.34`,
/// `2606:2800:220:1::248`) or a record of another type (`type:  5 edge.example.net`),
/// which is skipped, as is anything else that is not an address. IPv4-mapped
/// IPv6 addresses become plain IPv4.
pub fn parse_results(s: &str, out: &mut Vec<IpAddr>) {
    for entry in s.split(';') {
        if let Ok(ip) = entry.trim().parse::<IpAddr>() {
            out.push(canonical(ip));
        }
    }
}

/// The event layout [`decode_query_completed`] reads: DNS-Client event 3008,
/// version 0. Checked against the provider's manifest on Windows 11:
/// `QueryName` (UnicodeString), `QueryType` (UInt32), `QueryOptions`
/// (UInt64), `QueryStatus` (UInt32), `QueryResults` (UnicodeString).
pub const QUERY_COMPLETED_VERSION: u8 = 0;

/// Bytes between the two strings: `QueryType`, `QueryOptions`, `QueryStatus`.
const QUERY_FIXED_BYTES: usize = 4 + 8 + 4;

/// A NUL-terminated UTF-16LE string at the start of `data`: its text and
/// the bytes it takes, terminator included. `None` if there is no
/// terminator before the end of `data`.
fn utf16z(data: &[u8]) -> Option<(String, usize)> {
    let mut units = Vec::new();
    for (i, pair) in data.as_chunks::<2>().0.iter().enumerate() {
        let unit = u16::from_le_bytes(*pair);
        if unit == 0 {
            return Some((String::from_utf16_lossy(&units), (i + 1) * 2));
        }
        units.push(unit);
    }
    None
}

/// `(QueryName, QueryStatus, QueryResults)` from the user data of a
/// DNS-Client query-completed event, or `None` when the data does not have
/// the layout of [`QUERY_COMPLETED_VERSION`].
///
/// Reads the bytes itself rather than through ferrisetw's string parser,
/// which hits `unimplemented!()` on a counted-string property. A panic in an
/// ETW callback exits the process, and the release build aborts on panic, so
/// no code on this path may panic: every access is bounds-checked.
///
/// A missing or empty `QueryResults` gives an empty string.
pub fn decode_query_completed(data: &[u8]) -> Option<(String, u32, String)> {
    let (name, name_len) = utf16z(data)?;
    let rest = data.get(name_len..)?;
    let status_at = QUERY_FIXED_BYTES - 4;
    let status: [u8; 4] = rest.get(status_at..QUERY_FIXED_BYTES)?.try_into().ok()?;
    let status = u32::from_le_bytes(status);
    let results = rest.get(QUERY_FIXED_BYTES..)?;
    let results = if results.is_empty() {
        String::new()
    } else {
        // Terminated, or (leniently) running to the end of the data.
        match utf16z(results) {
            Some((text, _)) => text,
            None if results.len() % 2 == 0 => {
                let units: Vec<u16> = results
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|p| u16::from_le_bytes(*p))
                    .collect();
                String::from_utf16_lossy(&units)
            }
            None => return None,
        }
    };
    Some((name, status, results))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    /// The user data of a 3008 event: name, type, options, status, results.
    fn event(name: &str, status: u32, results: Option<&str>) -> Vec<u8> {
        let z = |s: &str| -> Vec<u8> {
            s.encode_utf16()
                .chain([0])
                .flat_map(u16::to_le_bytes)
                .collect()
        };
        let mut data = z(name);
        data.extend(1u32.to_le_bytes()); // QueryType
        data.extend(0x1000u64.to_le_bytes()); // QueryOptions
        data.extend(status.to_le_bytes());
        if let Some(r) = results {
            data.extend(z(r));
        }
        data
    }

    #[test]
    fn decode_query_completed_reads_the_fields() {
        let data = event("cdn.example.com", 0, Some("93.184.216.34;"));
        assert_eq!(
            decode_query_completed(&data),
            Some(("cdn.example.com".into(), 0, "93.184.216.34;".into()))
        );
        let data = event("n\u{e9}t.example", 9003, Some(""));
        assert_eq!(
            decode_query_completed(&data),
            Some(("n\u{e9}t.example".into(), 9003, String::new()))
        );
    }

    #[test]
    fn decode_query_completed_allows_missing_results() {
        let data = event("a.example", 0, None);
        assert_eq!(
            decode_query_completed(&data),
            Some(("a.example".into(), 0, String::new()))
        );
    }

    #[test]
    fn decode_query_completed_never_panics_on_bad_data() {
        let good = event("a.example", 0, Some("1.2.3.4;"));
        // Every truncation, and every single-byte-shifted prefix, must come
        // back as a value or None, never a panic.
        for end in 0..=good.len() {
            let _ = decode_query_completed(&good[..end]);
            let _ = decode_query_completed(&good[end.min(good.len())..]);
        }
        assert_eq!(decode_query_completed(&[]), None);
        // Name with no terminator.
        assert_eq!(decode_query_completed(&[b'a', 0, b'b', 0]), None);
        // Cut inside the fixed fields.
        let fixed = event("a.example", 0, None);
        assert_eq!(decode_query_completed(&fixed[..fixed.len() - 4]), None);
        // Results of odd length with no terminator.
        let mut odd = event("a.example", 0, None);
        odd.extend([b'1', 0, b'2']);
        assert_eq!(decode_query_completed(&odd), None);
        // Unpaired surrogate decodes lossily instead of failing.
        let mut lone = event("a.example", 0, None);
        lone.extend([0x00, 0xd8, 0x00, 0x00]);
        assert_eq!(
            decode_query_completed(&lone),
            Some(("a.example".into(), 0, "\u{fffd}".into()))
        );
    }

    #[test]
    fn parse_results_cname_v6_mapped() {
        let mut out = Vec::new();
        parse_results(
            "type:  5 edge.example.net;::ffff:93.184.216.34;2606:2800:220:1::248;",
            &mut out,
        );
        assert_eq!(out, [ip("93.184.216.34"), ip("2606:2800:220:1::248")]);
    }

    #[test]
    fn parse_results_ignores_garbage() {
        let mut out = Vec::new();
        parse_results("", &mut out);
        parse_results(";;  ;", &mut out);
        parse_results("not an ip;type:  5 a.b;999.1.1.1;fe80::1%5;1.2.3", &mut out);
        assert!(out.is_empty());
        parse_results(" 1.2.3.4 ;; 5.6.7.8", &mut out);
        assert_eq!(out, [ip("1.2.3.4"), ip("5.6.7.8")]);
    }
}
