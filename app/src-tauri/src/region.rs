//! The country this PC is set to, where the lines of the world map begin. It is
//! read from the settings and never looked up online.

/// The two letters of a country, or `None` for a region that is none, such as
/// "001" for the world.
fn country(name: &str) -> Option<String> {
    let two = name.len() == 2 && name.bytes().all(|b| b.is_ascii_alphabetic());
    two.then(|| name.to_ascii_uppercase())
}

#[cfg(windows)]
fn region() -> Option<String> {
    use windows_sys::Win32::Globalization::GetUserDefaultGeoName;

    let mut name = [0u16; 16];
    // SAFETY: the length given is that of the buffer.
    let written = unsafe { GetUserDefaultGeoName(name.as_mut_ptr(), name.len() as i32) };
    // It counts the zero at the end, and is zero after a failure.
    let length = usize::try_from(written).ok()?.checked_sub(1)?;
    country(&String::from_utf16_lossy(name.get(..length)?))
}

/// The country of the time zone. The language says less: many use an English
/// one that is not of their country.
#[cfg(not(windows))]
fn region() -> Option<String> {
    let link = std::fs::read_link("/etc/localtime").ok()?;
    let table = std::fs::read_to_string("/usr/share/zoneinfo/zone.tab").ok()?;
    country_of_zone(&table, zone(link.to_str()?)?)
}

/// `Asia/Colombo`, from what `/etc/localtime` links to.
#[cfg(any(not(windows), test))]
fn zone(link: &str) -> Option<&str> {
    link.split_once("/zoneinfo/").map(|(_, zone)| zone)
}

/// The country that `zone.tab` has for a zone. Each line is a country, a place
/// and a zone, with tabs between them.
#[cfg(any(not(windows), test))]
fn country_of_zone(table: &str, zone: &str) -> Option<String> {
    table
        .lines()
        .filter(|line| !line.starts_with('#'))
        .find_map(|line| {
            let mut fields = line.split('\t');
            let code = fields.next()?;
            (fields.nth(1)? == zone).then(|| country(code))?
        })
}

#[tauri::command]
pub fn home_country() -> Option<String> {
    region()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_country_is_one() {
        assert_eq!(country("IE").as_deref(), Some("IE"));
        assert_eq!(country("lk").as_deref(), Some("LK"));
        for region in ["001", "", "I", "IRL", "1E", "\u{e9}"] {
            assert_eq!(country(region), None, "{region}");
        }
    }

    #[test]
    fn a_time_zone_is_in_a_country() {
        let table = "# tzdb\n#country-\ncodes\tcoordinates\tTZ\tcomments\n\
                     IE\t+5320-00615\tEurope/Dublin\n\
                     LK\t+0656+07951\tAsia/Colombo\n\
                     US\t+404251-0740023\tAmerica/New_York\tEastern (most areas)\n";
        let of = |link| country_of_zone(table, zone(link)?);
        assert_eq!(
            of("/usr/share/zoneinfo/Asia/Colombo").as_deref(),
            Some("LK")
        );
        assert_eq!(
            of("../usr/share/zoneinfo/America/New_York").as_deref(),
            Some("US")
        );
        assert_eq!(of("/usr/share/zoneinfo/Etc/UTC"), None);
        assert_eq!(of("/etc/other"), None);
    }

    #[cfg(windows)]
    #[test]
    fn windows_answers_with_a_country_or_nothing() {
        if let Some(code) = region() {
            assert_eq!(code.len(), 2);
        }
    }
}
