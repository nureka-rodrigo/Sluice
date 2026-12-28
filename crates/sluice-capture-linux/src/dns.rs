//! Reading DNS answers, as they arrive over UDP.
//!
//! The bytes come from the network and are read in the privileged service, so
//! nothing here trusts a length or a pointer, and nothing can panic or loop.

use std::net::IpAddr;

use sluice_core::canonical;

/// Longest host name in its written form, in bytes.
const MAX_NAME_LEN: usize = 253;
/// Compression pointers followed in one name. Real names need one or two.
const MAX_JUMPS: usize = 16;
/// Addresses taken from one answer.
const MAX_ADDRESSES: usize = 64;

const HEADER: usize = 12;
const TYPE_A: u16 = 1;
const TYPE_AAAA: u16 = 28;
const CLASS_IN: u16 = 1;

/// The name that was asked for and the addresses it was answered with.
///
/// `None` unless `message` is a successful answer to one question about a
/// host name. An answer cut short gives the addresses before the cut. An
/// address counts whatever name it is listed under: behind an alias that is
/// not the one asked for.
pub fn read_answer(message: &[u8]) -> Option<(String, Vec<IpAddr>)> {
    let flags = u16_at(message, 2)?;
    let is_response = flags & 0x8000 != 0;
    let standard = flags & 0x7800 == 0;
    let failed = flags & 0x000f != 0;
    if !is_response || !standard || failed || u16_at(message, 4)? != 1 {
        return None;
    }
    let answers = u16_at(message, 6)?;
    let (name, after) = name_at(message, HEADER)?;
    let kind = u16_at(message, after)?;
    if kind != TYPE_A && kind != TYPE_AAAA {
        return None;
    }
    let mut at = after + 4;
    let mut addresses = Vec::new();
    for _ in 0..answers {
        let Some((address, next)) = record_at(message, at) else {
            break;
        };
        at = next;
        addresses.extend(address);
        if addresses.len() == MAX_ADDRESSES {
            break;
        }
    }
    (!addresses.is_empty()).then_some((name, addresses))
}

/// The address in the record at `at`, if it has one, and where the next
/// record starts.
fn record_at(message: &[u8], at: usize) -> Option<(Option<IpAddr>, usize)> {
    let at = skip_name(message, at)?;
    let kind = u16_at(message, at)?;
    let class = u16_at(message, at + 2)?;
    let length = usize::from(u16_at(message, at + 8)?);
    let start = at + 10;
    let data = message.get(start..start + length)?;
    let address = match (kind, class) {
        (TYPE_A, CLASS_IN) => <[u8; 4]>::try_from(data).ok().map(IpAddr::from),
        (TYPE_AAAA, CLASS_IN) => <[u8; 16]>::try_from(data).ok().map(IpAddr::from),
        _ => None,
    };
    Some((address.map(canonical), start + length))
}

fn u16_at(message: &[u8], at: usize) -> Option<u16> {
    let bytes = message.get(at..at + 2)?;
    Some(u16::from_be_bytes([bytes[0], bytes[1]]))
}

/// Where the name at `at` ends. A pointer ends it, so nothing is followed.
fn skip_name(message: &[u8], mut at: usize) -> Option<usize> {
    loop {
        let length = *message.get(at)?;
        match length {
            0 => return Some(at + 1),
            1..=63 => at += 1 + usize::from(length),
            0xc0.. => return Some(at + 2),
            _ => return None,
        }
    }
}

/// The name at `at` in its written form, and where it ends. `None` for a name
/// that is not an ordinary host name: it is shown to the user, so it must not
/// hold anything that could pass for something else.
fn name_at(message: &[u8], at: usize) -> Option<(String, usize)> {
    let end = skip_name(message, at)?;
    let mut name = String::new();
    let mut at = at;
    let mut jumps = 0;
    loop {
        let length = *message.get(at)?;
        match length {
            0 => break,
            1..=63 => {
                let label = message.get(at + 1..at + 1 + usize::from(length))?;
                let plain = |b: &u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_');
                if !label.iter().all(plain) {
                    return None;
                }
                if !name.is_empty() {
                    name.push('.');
                }
                name.extend(label.iter().map(|b| char::from(*b)));
                if name.len() > MAX_NAME_LEN {
                    return None;
                }
                at += 1 + usize::from(length);
            }
            0xc0.. => {
                jumps += 1;
                if jumps > MAX_JUMPS {
                    return None;
                }
                at = usize::from(u16_at(message, at)? & 0x3fff);
            }
            _ => return None,
        }
    }
    (!name.is_empty()).then_some((name, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    fn name(text: &str) -> Vec<u8> {
        let mut out = Vec::new();
        for label in text.split('.') {
            out.push(label.len() as u8);
            out.extend(label.as_bytes());
        }
        out.push(0);
        out
    }

    /// An answer to a question about `host`, with these records in it.
    fn answer(host: &str, kind: u16, records: &[Vec<u8>]) -> Vec<u8> {
        let mut m = vec![0x12, 0x34, 0x81, 0x80, 0, 1];
        m.extend((records.len() as u16).to_be_bytes());
        m.extend([0, 0, 0, 0]);
        m.extend(name(host));
        m.extend(kind.to_be_bytes());
        m.extend(CLASS_IN.to_be_bytes());
        m.extend(records.iter().flatten());
        m
    }

    /// A record about the name at the start of the question.
    fn record(kind: u16, data: &[u8]) -> Vec<u8> {
        let mut r = vec![0xc0, HEADER as u8];
        r.extend(kind.to_be_bytes());
        r.extend(CLASS_IN.to_be_bytes());
        r.extend(300u32.to_be_bytes());
        r.extend((data.len() as u16).to_be_bytes());
        r.extend(data);
        r
    }

    #[test]
    fn every_address_goes_with_the_name_that_was_asked_for() {
        let alias = record(5, &name("edge.example.net"));
        let m = answer(
            "www.example.com",
            TYPE_A,
            &[
                alias,
                record(TYPE_A, &[93, 184, 216, 34]),
                record(TYPE_A, &[1, 1, 1, 1]),
            ],
        );
        assert_eq!(
            read_answer(&m),
            Some((
                "www.example.com".into(),
                vec![ip("93.184.216.34"), ip("1.1.1.1")]
            ))
        );
        let v6: std::net::Ipv6Addr = "2606:4700::1111".parse().unwrap();
        let m = answer("a.example", TYPE_AAAA, &[record(TYPE_AAAA, &v6.octets())]);
        assert_eq!(
            read_answer(&m),
            Some(("a.example".into(), vec![ip("2606:4700::1111")]))
        );
    }

    #[test]
    fn questions_failures_and_other_types_say_nothing() {
        let good = answer("a.example", TYPE_A, &[record(TYPE_A, &[1, 2, 3, 4])]);
        assert!(read_answer(&good).is_some());
        let with = |at: usize, byte: u8| {
            let mut m = good.clone();
            m[at] = byte;
            read_answer(&m)
        };
        assert_eq!(with(2, 0x01), None); // a question
        assert_eq!(with(3, 0x83), None); // no such name
        assert_eq!(with(5, 2), None); // two questions
        assert_eq!(read_answer(&answer("a.example", TYPE_A, &[])), None);
        let text = answer("a.example", 16, &[record(TYPE_A, &[1, 2, 3, 4])]);
        assert_eq!(read_answer(&text), None);
    }

    #[test]
    fn an_answer_cut_short_gives_what_came_before() {
        let m = answer(
            "a.example",
            TYPE_A,
            &[record(TYPE_A, &[1, 2, 3, 4]), record(TYPE_A, &[5, 6, 7, 8])],
        );
        assert_eq!(
            read_answer(&m[..m.len() - 1]),
            Some(("a.example".into(), vec![ip("1.2.3.4")]))
        );
    }

    #[test]
    fn a_name_that_could_deceive_is_refused() {
        for host in [
            "a b.example",
            "a\n.example",
            "\u{202e}moc.example",
            "a/b.example",
        ] {
            let m = answer(host, TYPE_A, &[record(TYPE_A, &[1, 2, 3, 4])]);
            assert_eq!(read_answer(&m), None, "{host:?}");
        }
        let long = ["a".repeat(63).as_str(); 5].join(".");
        let m = answer(&long, TYPE_A, &[record(TYPE_A, &[1, 2, 3, 4])]);
        assert_eq!(read_answer(&m), None);
    }

    #[test]
    fn broken_messages_end() {
        let good = answer(
            "www.example.com",
            TYPE_A,
            &[record(5, &name("b.example")), record(TYPE_A, &[1, 2, 3, 4])],
        );
        for end in 0..=good.len() {
            let _ = read_answer(&good[..end]);
            let _ = read_answer(&good[end..]);
        }
        // Every byte at its extremes: lengths and pointers that lead astray.
        for at in 0..good.len() {
            for byte in [0, 1, 0x3f, 0x40, 0xc0, 0xff] {
                let mut m = good.clone();
                m[at] = byte;
                let _ = read_answer(&m);
            }
        }
        // A question whose name points at itself.
        let mut m = good[..HEADER].to_vec();
        m.extend([0xc0, HEADER as u8, 0, 1, 0, 1]);
        assert_eq!(read_answer(&m), None);
    }
}
