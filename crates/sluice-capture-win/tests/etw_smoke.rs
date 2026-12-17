//! Real ETW session smoke test. Needs administrator rights, so it is ignored
//! by default; CI runs it with `--ignored` on GitHub's elevated Windows runner.

#![cfg(windows)]

use sluice_core::{Capture, Direction, Protocol};

#[test]
#[ignore = "needs administrator rights; CI runs it with --ignored"]
fn sees_udp_send_of_this_process() {
    let name = format!("Sluice-test-{}", std::process::id());
    let mut cap =
        sluice_capture_win::EtwCapture::with_session_name(&name).expect("start ETW (admin?)");
    let sock = std::net::UdpSocket::bind("0.0.0.0:0").unwrap();
    let me = std::process::id();
    let mut seen = 0u64;
    let mut out = Vec::new();
    // Up to ~3 s: ETW real-time buffers flush about once per second.
    for _ in 0..30 {
        // TEST-NET-1: routed out, never answered.
        sock.send_to(&[0u8; 512], "192.0.2.1:9").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
        out.clear();
        cap.drain(&mut out).unwrap();
        seen += out
            .iter()
            .filter(|d| d.pid == me && d.direction == Direction::Up && d.protocol == Protocol::Udp)
            .map(|d| d.bytes)
            .sum::<u64>();
        if seen >= 512 {
            break;
        }
    }
    assert!(
        seen >= 512,
        "expected at least 512 B of UDP send from pid {me}, saw {seen}"
    );
    // Leave the session registered without stopping it, as a crash or kill
    // would. Starting the same name again must clear the stale session.
    std::mem::forget(cap);
    let again = sluice_capture_win::EtwCapture::with_session_name(&name)
        .expect("restart over a stale session");
    // The restarted capture stops its session cleanly.
    drop(again);
}
