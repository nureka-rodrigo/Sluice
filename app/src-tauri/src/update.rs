//! Opening the download page of a newer release. The page asks GitHub what the
//! newest version is (`app/src/update.ts`). This only opens its release page.

const TAGS_URL: &str = "https://github.com/nureka-rodrigo/Sluice/releases/tag/v";

/// The release page for `version`, or `None` unless it is three short numbers
/// joined by dots, so nothing else from the page reaches the shell.
fn release_url(version: &str) -> Option<String> {
    let number =
        |part: &str| (1..=9).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit());
    let parts: Vec<&str> = version.split('.').collect();
    (parts.len() == 3 && parts.into_iter().all(number)).then(|| format!("{TAGS_URL}{version}"))
}

/// Opens the release page of `version` in the default browser. The webview
/// sends a version, never a link.
#[tauri::command]
pub fn open_release_page(version: String) -> Result<(), String> {
    let url = release_url(&version).ok_or("not a version")?;
    crate::icons::open_url(&url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_opens_its_release_page() {
        assert_eq!(
            release_url("0.2.0").as_deref(),
            Some("https://github.com/nureka-rodrigo/Sluice/releases/tag/v0.2.0")
        );
    }

    #[test]
    fn anything_but_three_numbers_is_refused() {
        for text in [
            "",
            "0.2",
            "0.2.0.1",
            "v0.2.0",
            "0.2.0-rc.1",
            "0.2.0 ",
            "0..0",
            "+1.0.0",
            "1.0.0/../../..",
            "1.0.0?q=1",
            "１.0.0",
            "12345678901.0.0",
        ] {
            assert_eq!(release_url(text), None, "{text:?}");
        }
    }
}
