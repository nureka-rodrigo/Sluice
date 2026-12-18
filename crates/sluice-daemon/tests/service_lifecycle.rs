//! The real binary under the real Windows service manager.
#![cfg(windows)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::Duration;

/// The service name the lifecycle test registers (the binary reads it from
/// `SLUICE_SERVICE_NAME`), so a real install is never touched.
const NAME: &str = "SluiceLifecycleTest";

fn sluiced(exe: &Path, args: &[&str]) -> Output {
    Command::new(exe)
        .args(args)
        .env("SLUICE_SERVICE_NAME", NAME)
        .output()
        .expect("run sluiced")
}

fn ok(exe: &Path, args: &[&str]) -> String {
    let out = sluiced(exe, args);
    assert!(
        out.status.success(),
        "sluiced {args:?} failed ({:?}): {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Run from a console, not from the service manager: it must say so and
/// fail, not hang or claim to be built later.
#[test]
fn service_mode_outside_the_service_manager_explains_itself() {
    let out = Command::new(env!("CARGO_BIN_EXE_sluiced"))
        .arg("service")
        .output()
        .expect("run sluiced");
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("service manager"), "{stderr}");
}

/// Removes the test service and its folder, also when the test fails.
struct Cleanup {
    exe: PathBuf,
    dir: PathBuf,
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = sluiced(&self.exe, &["stop"]);
        let _ = sluiced(&self.exe, &["uninstall"]);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Starts a real capture session and takes the real pipe, so it runs only
/// on CI (elevated, with `SLUICE_TEST_SERVICE=1`) and never beside a real
/// install on a developer's machine.
#[test]
fn install_start_serve_stop_uninstall() {
    if std::env::var_os("SLUICE_TEST_SERVICE").is_none_or(|v| v != "1") {
        eprintln!("skipped: set SLUICE_TEST_SERVICE=1 (CI does)");
        return;
    }
    // On CI the runner must be elevated: a skip there would hide a test that
    // never ran.
    assert!(
        sluice_ipc::transport::is_elevated().unwrap(),
        "SLUICE_TEST_SERVICE=1 but this process is not elevated"
    );
    let dir = std::env::temp_dir().join(format!("sluiced-lifecycle-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("sluiced.exe");
    std::fs::copy(env!("CARGO_BIN_EXE_sluiced"), &exe).unwrap();
    let _cleanup = Cleanup {
        exe: exe.clone(),
        dir: dir.clone(),
    };

    let program_data = std::env::var_os("ProgramData").expect("ProgramData");
    let log = PathBuf::from(program_data)
        .join("Sluice")
        .join("logs")
        .join("sluiced.log");
    let log_len_before = std::fs::metadata(&log).map_or(0, |m| m.len() as usize);

    ok(&exe, &["install", "--allow-any-path"]);
    assert!(ok(&exe, &["status", "--json"]).contains(r#""state":"stopped""#));

    ok(&exe, &["start"]);
    assert!(ok(&exe, &["status", "--json"]).contains(r#""state":"running""#));

    // It really serves: one snapshot over the pipe.
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let mut sub =
            tokio::time::timeout(Duration::from_secs(10), sluice_ipc::client::subscribe())
                .await
                .expect("subscribe timed out")
                .expect("subscribe failed");
        tokio::time::timeout(Duration::from_secs(10), sub.next())
            .await
            .expect("snapshot timed out")
            .expect("snapshot failed");
    });

    ok(&exe, &["stop"]);
    assert!(ok(&exe, &["status", "--json"]).contains(r#""state":"stopped""#));

    // A service has no console, so its log file is the only record. Only
    // what this run added counts: the file is appended to across runs.
    let bytes = std::fs::read(&log).expect("service log");
    let text = String::from_utf8_lossy(&bytes[log_len_before.min(bytes.len())..]);
    assert!(text.contains("sluiced starting"), "{text}");
    assert!(text.contains("shutting down"), "{text}");

    ok(&exe, &["uninstall"]);
    assert!(ok(&exe, &["status", "--json"]).contains(r#""state":"not_installed""#));
}
