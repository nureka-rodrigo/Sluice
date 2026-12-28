//! The transport over a real OS endpoint: a named pipe on Windows, a Unix
//! socket elsewhere.

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

#[cfg(windows)]
use sluice_ipc::transport::Caller;
use sluice_ipc::transport::{connect_at, Listener};
use sluice_ipc::{read_frame, write_frame, Request};
#[cfg(windows)]
use tokio::io::{AsyncReadExt, AsyncWriteExt};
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
/// that serve clients. An elevated run (CI) never skips: any failure there
/// fails the test.
fn can_serve() -> bool {
    #[cfg(windows)]
    if !sluice_ipc::transport::is_elevated().unwrap() {
        eprintln!("skipped: serving the pipe needs an elevated process");
        return false;
    }
    true
}

#[tokio::test]
async fn roundtrip_over_real_endpoint() {
    if !can_serve() {
        return;
    }
    let endpoint = unique_endpoint();
    let listener = Listener::bind_at(&endpoint).unwrap();

    // The server hands back its connection, because dropping it would
    // disconnect the client before it reads the echo.
    let server = tokio::spawn(async move {
        let mut conn = listener.accept().await.unwrap();
        let got: Request = read_frame(&mut conn).await.unwrap();
        write_frame(&mut conn, &got).await.unwrap();
        (got, conn)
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
        timeout(LIMIT, server).await.unwrap().unwrap().0,
        Request::Snapshot
    );
}

/// A client that connects and leaves before the server accepts must not
/// wedge the listener for the clients after it.
#[tokio::test]
async fn early_hangup_does_not_break_the_listener() {
    if !can_serve() {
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
                return conn; // kept open until the client has read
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

/// The daemon's pipe belongs to Administrators, so clients trust it; a
/// pipe an ordinary user made does not (see the client's tests).
#[cfg(windows)]
#[tokio::test]
async fn daemon_pipe_is_trusted() {
    if !can_serve() {
        return;
    }
    let endpoint = unique_endpoint();
    let _listener = Listener::bind_at(&endpoint).unwrap();
    let client = connect_at(&endpoint).await.unwrap();
    assert!(sluice_ipc::transport::server_is_trusted(&client).unwrap());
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
    // an unelevated run proves anything; `pipe_dacl_is_applied` covers the
    // DACL in elevated runs (CI).
    if sluice_ipc::transport::is_elevated().unwrap() {
        eprintln!("skipped: elevated processes may add instances by design");
        return;
    }
    let err = rogue.expect_err("an unelevated process added a pipe instance");
    assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied, "{err}");
}

/// The live pipe carries the mandated DACL: users get exactly
/// `FILE_GENERIC_READ | FILE_WRITE_DATA` (no `FILE_CREATE_PIPE_INSTANCE`)
/// and network logons are denied. Runs elevated or not, so CI checks it.
#[cfg(windows)]
#[tokio::test]
async fn pipe_dacl_is_applied() {
    let endpoint = unique_endpoint();
    let _listener = Listener::bind_at(&endpoint).unwrap();

    let sddl = win::dacl_sddl(&endpoint).unwrap();

    assert!(sddl.starts_with("D:P"), "DACL is not protected: {sddl}");
    assert!(sddl.contains("(D;;FA;;;NU)"), "no network deny: {sddl}");
    let users: Vec<&str> = sddl
        .split(['(', ')'])
        .filter(|ace| ace.ends_with(";;;AU"))
        .collect();
    assert_eq!(users.len(), 1, "expected one AU ACE: {sddl}");
    assert!(
        users[0].eq_ignore_ascii_case("A;;0x12008b;;;AU"),
        "AU ACE is {:?}: {sddl}",
        users[0]
    );
}

/// The server's flush must never wait for the client to read: on a pipe a
/// real flush (`FlushFileBuffers`) blocks a thread until the client drains
/// the pipe, so clients that never read could pin every blocking thread.
/// The first instance needs no elevation, so this runs everywhere.
#[cfg(windows)]
#[tokio::test]
async fn server_flush_does_not_wait_for_the_client() {
    use tokio::io::AsyncWriteExt;

    let endpoint = unique_endpoint();
    let listener = Listener::bind_at(&endpoint).unwrap();
    let (client, conn) = tokio::join!(connect_at(&endpoint), listener.accept());
    let _client = client.unwrap(); // connected, never reads
    let mut conn = conn.unwrap();

    conn.write_all(&[0u8; 1024]).await.unwrap();
    timeout(Duration::from_secs(1), conn.flush())
        .await
        .expect("flush waited for the client to read")
        .unwrap();
}

#[cfg(windows)]
mod win {
    use std::io;
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use std::ptr;

    use windows_sys::Win32::Foundation::{LocalFree, ERROR_SUCCESS, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Security::Authorization::{
        ConvertSecurityDescriptorToStringSecurityDescriptorW, GetNamedSecurityInfoW,
        SDDL_REVISION_1, SE_FILE_OBJECT,
    };
    use windows_sys::Win32::Security::DACL_SECURITY_INFORMATION;
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX};
    use windows_sys::Win32::System::Pipes::{
        CreateNamedPipeW, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES,
    };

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

    /// Thin wrapper: the live DACL of the object `name`, in SDDL form.
    pub fn dacl_sddl(name: &str) -> io::Result<String> {
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let mut sd = ptr::null_mut();
        // SAFETY: `wide` is NUL-terminated and outlives the call; only the
        // descriptor is requested, which the system allocates for us.
        let status = unsafe {
            GetNamedSecurityInfoW(
                wide.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                &mut sd,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        let mut text = ptr::null_mut();
        let mut len = 0u32;
        // SAFETY: `sd` is the valid descriptor returned above; on success
        // `text` points at `len` UTF-16 units allocated by the system.
        let ok = unsafe {
            ConvertSecurityDescriptorToStringSecurityDescriptorW(
                sd,
                SDDL_REVISION_1,
                DACL_SECURITY_INFORMATION,
                &mut text,
                &mut len,
            )
        };
        let result = if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            // SAFETY: `text` holds `len` initialised units (len counts the NUL).
            let units = unsafe { std::slice::from_raw_parts(text, len as usize) };
            Ok(String::from_utf16_lossy(units)
                .trim_end_matches('\0')
                .to_owned())
        };
        // SAFETY: both buffers were allocated by the system with LocalAlloc
        // and are not used after this.
        unsafe {
            LocalFree(text.cast());
            LocalFree(sd);
        }
        result
    }
}

/// Runs elevated or not: only the first pipe instance is needed, which any
/// user may create. Unelevated, this also proves that an administrator's
/// ordinary token, where the group is only there to deny, does not count.
#[cfg(windows)]
#[tokio::test]
async fn the_caller_is_an_admin_only_when_elevated() {
    let endpoint = unique_endpoint();
    let listener = Listener::bind_at(&endpoint).unwrap();
    let (server, client) = tokio::join!(
        timeout(LIMIT, listener.accept()),
        timeout(LIMIT, connect_at(&endpoint))
    );
    let mut server = server.unwrap().unwrap();
    let mut client = client.unwrap().unwrap();
    client.write_all(b"x").await.unwrap();
    server.read_exact(&mut [0u8; 1]).await.unwrap();

    let elevated = sluice_ipc::transport::is_elevated().unwrap();
    assert_eq!(server.is_admin(), elevated);
    assert_eq!(server.is_admin(), elevated); // the thread was reverted
}

/// A second daemon must not take the first one's clients.
#[cfg(unix)]
#[tokio::test]
async fn a_second_daemon_is_refused_until_the_first_is_gone() {
    let endpoint = unique_endpoint();
    let first = Listener::bind_at(&endpoint).unwrap();
    let refused = Listener::bind_at(&endpoint).unwrap_err();
    assert_eq!(refused.kind(), std::io::ErrorKind::AddrInUse);
    // And the first still serves.
    let (client, server) = tokio::join!(connect_at(&endpoint), first.accept());
    client.unwrap();
    server.unwrap();

    drop(first);
    let gone = connect_at(&endpoint).await.unwrap_err();
    assert_eq!(gone.kind(), std::io::ErrorKind::NotFound);
    Listener::bind_at(&endpoint).unwrap();
}

/// What a crash leaves behind: the file, and nobody listening.
#[cfg(unix)]
#[tokio::test]
async fn a_socket_left_behind_is_replaced() {
    let endpoint = unique_endpoint();
    std::fs::create_dir_all(std::path::Path::new(&endpoint).parent().unwrap()).unwrap();
    drop(std::os::unix::net::UnixListener::bind(&endpoint).unwrap());
    let listener = Listener::bind_at(&endpoint).unwrap();
    let (client, server) = tokio::join!(connect_at(&endpoint), listener.accept());
    client.unwrap();
    server.unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn both_ends_know_who_the_other_is() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    use sluice_ipc::transport::{server_is_trusted, Caller};

    let endpoint = unique_endpoint();
    let listener = Listener::bind_at(&endpoint).unwrap();
    let socket = std::fs::metadata(&endpoint).unwrap();
    assert_eq!(socket.permissions().mode() & 0o777, 0o666);
    let (client, server) = tokio::join!(connect_at(&endpoint), listener.accept());
    assert!(server_is_trusted(&client.unwrap()).unwrap());
    // The file's owner is who runs this test.
    assert_eq!(server.unwrap().is_admin(), socket.uid() == 0);
}
