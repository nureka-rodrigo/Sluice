//! Downloads of the lists the user may ask for. The addresses are fixed here,
//! so the webview cannot have anything else fetched.

/// The files of a list, or `None` for a name that is not one.
fn urls(name: &str) -> Option<&'static [&'static str]> {
    match name {
        // Public-domain (PDDL) IPtoASN country ranges, rebuilt daily.
        "countries" => Some(&[
            "https://github.com/sapics/ip-location-db/releases/download/latest/iptoasn-country-ipv4-num.csv",
            "https://github.com/sapics/ip-location-db/releases/download/latest/iptoasn-country-ipv6-num.csv",
        ]),
        // Steven Black's merged list of ad and malware hosts, MIT licensed.
        "hosts" => Some(&["https://raw.githubusercontent.com/StevenBlack/hosts/master/hosts"]),
        _ => None,
    }
}

/// More than any of the files is, so that a wrong answer is not taken in.
#[cfg(windows)]
const MOST_BYTES: u64 = 25_000_000;

#[cfg(windows)]
fn fetch(urls: &[&str]) -> Result<Vec<String>, ureq::Error> {
    use ureq::config::IpFamily;
    // IPv4 first: the addresses are tried one after another, so a network
    // with a dead IPv6 route would wait out each of those first.
    fetch_over(urls, IpFamily::Ipv4Only).or_else(|_| fetch_over(urls, IpFamily::Any))
}

#[cfg(windows)]
fn fetch_over(urls: &[&str], family: ureq::config::IpFamily) -> Result<Vec<String>, ureq::Error> {
    use std::time::Duration;
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .ip_family(family)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_global(Some(Duration::from_secs(180)))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into();
    urls.iter()
        .map(|url| {
            agent
                .get(*url)
                .call()?
                .body_mut()
                .with_config()
                .limit(MOST_BYTES)
                .read_to_string()
        })
        .collect()
}

#[cfg(not(windows))]
fn fetch(_urls: &[&str]) -> Result<Vec<String>, &'static str> {
    Err("only on Windows")
}

/// Download one list, when the user asks for it.
#[tauri::command]
pub async fn list_fetch(name: String) -> Result<Vec<String>, String> {
    let urls = urls(&name).ok_or("not a list")?;
    tauri::async_runtime::spawn_blocking(move || fetch(urls).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_known_lists_and_only_over_https() {
        assert!(urls("https://example.com/").is_none());
        for name in ["countries", "hosts"] {
            assert!(urls(name)
                .unwrap()
                .iter()
                .all(|u| u.starts_with("https://")));
        }
    }
}
