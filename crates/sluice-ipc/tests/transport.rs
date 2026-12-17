//! The transport over a real OS endpoint: a named pipe on Windows, a Unix
//! socket elsewhere.

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use sluice_ipc::transport::{connect_at, Listener};
use sluice_ipc::{read_frame, write_frame, Request};
use tokio::time::timeout;

/// An endpoint no other test or process uses.
fn unique_endpoint() -> String {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    if cfg!(windows) {
        format!(r"\\.\pipe\sluice-test-{pid}-{n}")
    } else {
        std::env::temp_dir()
            .join(format!("sluice-test-{pid}-{n}"))
            .join("sluiced.sock")
            .to_string_lossy()
            .into_owned()
    }
}

const LIMIT: Duration = Duration::from_secs(10);

#[tokio::test]
async fn roundtrip_over_real_endpoint() {
    let endpoint = unique_endpoint();
    let listener = Listener::bind_at(&endpoint).unwrap();

    let server = tokio::spawn(async move {
        let mut conn = listener.accept().await.unwrap();
        let got: Request = read_frame(&mut conn).await.unwrap();
        write_frame(&mut conn, &got).await.unwrap();
        got
    });

    let mut client = timeout(LIMIT, connect_at(&endpoint))
        .await
        .unwrap()
        .unwrap();
    write_frame(&mut client, &Request::Snapshot).await.unwrap();
    let echoed: Request = timeout(LIMIT, read_frame(&mut client))
        .await
        .unwrap()
        .unwrap();

    assert_eq!(echoed, Request::Snapshot);
    assert_eq!(
        timeout(LIMIT, server).await.unwrap().unwrap(),
        Request::Snapshot
    );
}

/// A client that connects and leaves before the server accepts must not
/// wedge the listener for the clients after it.
#[tokio::test]
async fn early_hangup_does_not_break_the_listener() {
    let endpoint = unique_endpoint();
    let listener = Listener::bind_at(&endpoint).unwrap();

    drop(connect_at(&endpoint).await.unwrap());

    let server = tokio::spawn(async move {
        // The hung-up client may surface as an accept error or as a
        // connection that reads EOF; either is fine, as long as the next
        // client gets through.
        for _ in 0..100 {
            let Ok(mut conn) = listener.accept().await else {
                continue;
            };
            if let Ok(got) = read_frame::<_, Request>(&mut conn).await {
                write_frame(&mut conn, &got).await.unwrap();
                return;
            }
        }
        panic!("listener never produced a working connection");
    });

    let mut client = timeout(LIMIT, connect_at(&endpoint))
        .await
        .unwrap()
        .unwrap();
    write_frame(&mut client, &Request::Subscribe).await.unwrap();
    let echoed: Request = timeout(LIMIT, read_frame(&mut client))
        .await
        .expect("listener wedged after an early hang-up")
        .unwrap();
    assert_eq!(echoed, Request::Subscribe);
    timeout(LIMIT, server).await.unwrap().unwrap();
}

#[tokio::test]
async fn connect_to_missing_endpoint_fails() {
    let endpoint = unique_endpoint();
    let result = timeout(LIMIT, connect_at(&endpoint)).await.unwrap();
    assert!(result.is_err());
}
