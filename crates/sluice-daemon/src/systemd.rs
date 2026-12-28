//! Running under systemd, and the commands that ask it about the service.
//! The package brings the unit, so there is nothing to install from here.

use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixDatagram};
use std::process::{Command as Process, Stdio};

use anyhow::{bail, Context, Result};

use crate::cli::{Command, EXIT_FAILED, EXIT_NEEDS_ADMIN, EXIT_OK, EXIT_USAGE};

const UNIT: &str = "sluiced.service";

/// Run as the unit does, until systemd says to stop.
pub fn run_as_service() -> u8 {
    // To the journal, which adds the time itself.
    tracing_subscriber::fmt()
        .with_env_filter(crate::env_filter())
        .with_ansi(false)
        .without_time()
        .init();
    crate::log_start();
    let shutdown = async {
        let result = crate::shutdown_signal().await;
        notify("STOPPING=1");
        result
    };
    match crate::run_until(shutdown, || notify("READY=1")) {
        Ok(()) => EXIT_OK,
        Err(e) => {
            tracing::error!(error = format!("{e:#}"), "sluiced stopped with an error");
            EXIT_FAILED
        }
    }
}

/// Tells systemd how the service is doing. Nobody listens outside a unit.
fn notify(state: &str) {
    let Some(to) = std::env::var_os("NOTIFY_SOCKET") else {
        return;
    };
    if let Err(e) = send(to.as_encoded_bytes(), state) {
        tracing::warn!(error = %e, state, "could not tell systemd");
    }
}

fn send(to: &[u8], state: &str) -> std::io::Result<()> {
    // `@` stands for a name that is not in the file system.
    let to = match to.strip_prefix(b"@") {
        Some(name) => SocketAddr::from_abstract_name(name)?,
        None => SocketAddr::from_pathname(String::from_utf8_lossy(to).as_ref())?,
    };
    UnixDatagram::unbound()?.send_to_addr(state.as_bytes(), &to)?;
    Ok(())
}

/// Run one of the management commands and return its exit code.
pub fn run(command: Command) -> u8 {
    // SAFETY: no arguments, and it cannot fail.
    let root = unsafe { libc::geteuid() } == 0;
    if matches!(command, Command::Start | Command::Stop) && !root {
        eprintln!("sluiced: Run this as root, for example with sudo.");
        return EXIT_NEEDS_ADMIN;
    }
    let result = match command {
        Command::Start => {
            systemctl(&["start", UNIT]).map(|_| println!("The sluiced service is running."))
        }
        Command::Stop => {
            systemctl(&["stop", UNIT]).map(|_| println!("The sluiced service is stopped."))
        }
        Command::Status { json } => status().map(|state| {
            if json {
                println!(r#"{{"state":"{state}"}}"#);
            } else {
                println!("{state}");
            }
        }),
        Command::Install { .. } | Command::Uninstall { .. } | Command::Setup { .. } => Err(
            anyhow::anyhow!("on Linux, install or remove the Sluice package instead"),
        ),
        Command::Limit(_) => Err(anyhow::anyhow!("limits do not work on Linux yet")),
        Command::Console | Command::Service => return EXIT_USAGE,
    };
    match result {
        Ok(()) => EXIT_OK,
        Err(e) => {
            eprintln!("sluiced: {e:#}");
            EXIT_FAILED
        }
    }
}

fn status() -> Result<&'static str> {
    systemctl(&["show", UNIT, "--property=LoadState,ActiveState"]).map(|shown| state_of(&shown))
}

/// The state in the words that Windows has for it too.
fn state_of(shown: &str) -> &'static str {
    let value = |name: &str| {
        shown
            .lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
            .unwrap_or_default()
    };
    match (value("LoadState"), value("ActiveState")) {
        ("not-found", _) => "not_installed",
        (_, "active" | "reloading") => "running",
        (_, "activating") => "start_pending",
        (_, "deactivating") => "stop_pending",
        _ => "stopped",
    }
}

fn systemctl(args: &[&str]) -> Result<String> {
    let done = Process::new("systemctl")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .context("could not run systemctl. Sluice needs systemd")?;
    if !done.status.success() {
        bail!("{}", String::from_utf8_lossy(&done.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&done.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    #[test]
    fn states_have_the_names_windows_has() {
        for (load, active, state) in [
            ("not-found", "inactive", "not_installed"),
            ("loaded", "active", "running"),
            ("loaded", "activating", "start_pending"),
            ("loaded", "deactivating", "stop_pending"),
            ("loaded", "inactive", "stopped"),
            ("loaded", "failed", "stopped"),
        ] {
            let shown = format!("LoadState={load}\nActiveState={active}\n");
            assert_eq!(state_of(&shown), state, "{shown}");
        }
    }

    #[test]
    fn systemd_is_told_at_a_path_and_at_a_name() {
        let dir = TempDir::new("notify");
        let path = dir.path().join("notify");
        let by_path = UnixDatagram::bind(&path).unwrap();
        let name = format!("sluice-test-{}", std::process::id());
        let address = SocketAddr::from_abstract_name(&name).unwrap();
        let by_name = UnixDatagram::bind_addr(&address).unwrap();
        let mut got = [0; 16];

        send(path.as_os_str().as_encoded_bytes(), "READY=1").unwrap();
        assert_eq!(by_path.recv(&mut got).unwrap(), 7);
        send(format!("@{name}").as_bytes(), "STOPPING=1").unwrap();
        let n = by_name.recv(&mut got).unwrap();
        assert_eq!(&got[..n], b"STOPPING=1");
    }
}
