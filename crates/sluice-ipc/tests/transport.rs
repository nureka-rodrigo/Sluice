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

/// Whether this process may serve clients on the endpoint. On Windows the
/// pipe's DACL lets only SYSTEM and Administrators create the instances that
/// `accept` needs, so an unelevated run (a developer's shell) skips the tests
/// that serve clients; CI runs elevated and covers them.
async fn can_serve() -> bool {
    let endpoint = unique_endpoint();
    let listener = Listener::bind_at(&endpoint).unwrap();
    let _client = connect_at(&endpoint).await.unwrap();
    match listener.accept().await {
        Ok(_) => true,
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            eprintln!("skipped: serving the pipe needs an elevated process");
            false
        }
        Err(e) => panic!("probe accept failed: {e}"),
    }
}

#[tokio::test]
async fn roundtrip_over_real_endpoint() {
    if !can_serve().await {
        return;
    }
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
    if !can_serve().await {
        return;
    }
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
    let err = timeout(LIMIT, connect_at(&endpoint))
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
}

/// The pipe's DACL must stop an ordinary user from adding server instances
/// of the daemon's pipe (which would let them serve forged data to other
/// users' clients, or use up the instances).
#[cfg(windows)]
#[tokio::test]
async fn users_cannot_add_pipe_instances() {
    let endpoint = unique_endpoint();
    let _listener = Listener::bind_at(&endpoint).unwrap();

    let rogue = win::create_pipe_instance(&endpoint);

    // Administrators are granted every right, this one included, so only
    // an unelevated run proves anything. CI runs elevated.
    if win::is_elevated() {
        eprintln!("skipped: elevated processes may add instances by design");
        return;
    }
    let err = rogue.expect_err("an unelevated process added a pipe instance");
    assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied, "{err}");
}

#[cfg(windows)]
mod win {
    use std::io;
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use std::ptr;

    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX};
    use windows_sys::Win32::System::Pipes::{
        CreateNamedPipeW, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES,
    };
    use windows_sys::Win32::UI::Shell::IsUserAnAdmin;

    /// Thin wrapper: create one more server instance of the pipe `name`,
    /// as a rogue server would (no first-instance flag).
    pub fn create_pipe_instance(name: &str) -> io::Result<OwnedHandle> {
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: `wide` is NUL-terminated and outlives the call; null
        // security attributes are allowed.
        let handle = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED,
                PIPE_TYPE_BYTE,
                PIPE_UNLIMITED_INSTANCES,
                512,
                512,
                0,
                ptr::null(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a valid handle that nothing else owns.
        Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
    }

    /// Whether this process runs elevated.
    pub fn is_elevated() -> bool {
        // SAFETY: no arguments; only reads this process's token.
        unsafe { IsUserAnAdmin() != 0 }
    }
}
