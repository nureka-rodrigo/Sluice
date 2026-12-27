//! The country set in Windows, where the lines of the world map begin. It is
//! read from the settings of the user and never looked up online.

/// The two letters of a country, or `None` for a region that is none, such as
/// "001" for the world.
#[cfg(any(windows, test))]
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

#[cfg(not(windows))]
fn region() -> Option<String> {
    None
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

    #[cfg(windows)]
    #[test]
    fn windows_answers_with_a_country_or_nothing() {
        if let Some(code) = region() {
            assert_eq!(code.len(), 2);
        }
    }
}
