//! The local endpoint between `sluiced` and its clients: a named pipe on
//! Windows, a Unix socket elsewhere. Never a TCP port.

use std::io;

/// The daemon's end of one client connection.
#[cfg(windows)]
pub type Connection = interprocess::os::windows::named_pipe::tokio::DuplexPipeStream<
    interprocess::os::windows::named_pipe::pipe_mode::Bytes,
>;

/// A client's end of its connection to the daemon.
#[cfg(windows)]
pub type ClientConnection = tokio::net::windows::named_pipe::NamedPipeClient;

/// The daemon's end of one client connection.
#[cfg(unix)]
pub type Connection = tokio::net::UnixStream;

/// A client's end of its connection to the daemon.
#[cfg(unix)]
pub type ClientConnection = tokio::net::UnixStream;

/// Connect to the daemon's default endpoint.
pub async fn connect() -> io::Result<ClientConnection> {
    connect_at(default_endpoint()).await
}

#[cfg(windows)]
fn default_endpoint() -> &'static str {
    crate::PIPE_NAME
}

#[cfg(unix)]
fn default_endpoint() -> &'static str {
    crate::SOCKET_PATH
}

#[cfg(windows)]
pub use windows::{connect_at, is_elevated, Listener};

#[cfg(unix)]
pub use unix::{connect_at, Listener};

#[cfg(windows)]
mod windows {
    use std::ffi::OsStr;
    use std::io;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, IntoRawHandle, OwnedHandle};
    use std::ptr;
    use std::time::Duration;

    use interprocess::os::windows::named_pipe::pipe_mode::Bytes;
    use interprocess::os::windows::named_pipe::tokio::PipeListener;
    use interprocess::os::windows::named_pipe::{PipeListenerOptions, PipeMode};
    use interprocess::os::windows::security_descriptor::SecurityDescriptor;
    use interprocess::os::windows::ToWtf16;

    use windows_sys::Win32::Foundation::{ERROR_PIPE_BUSY, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_OVERLAPPED, FILE_GENERIC_READ, FILE_WRITE_DATA, OPEN_EXISTING,
        SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    use super::{ClientConnection, Connection};

    /// Protected DACL: deny network logons; full access for SYSTEM and
    /// Administrators (so the elevated daemon can create its instances);
    /// for authenticated users (the unelevated GUI and CLI) only
    /// `FILE_GENERIC_READ | FILE_WRITE_DATA` (0x12008B).
    ///
    /// Not `GRGW`: `GENERIC_WRITE` maps to `FILE_GENERIC_WRITE`, which
    /// includes `FILE_APPEND_DATA`, and on a pipe that bit is
    /// `FILE_CREATE_PIPE_INSTANCE`. With it any user could add rogue server
    /// instances of the pipe, serve forged data to other users' clients and
    /// starve the daemon of instances.
    const PIPE_SDDL: &str = "D:P(D;;GA;;;NU)(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x12008B;;;AU)";

    /// The daemon's side of the pipe.
    pub struct Listener {
        inner: PipeListener<Bytes, Bytes>,
    }

    impl Listener {
        /// Listen on the default pipe, [`crate::PIPE_NAME`].
        pub fn bind() -> io::Result<Self> {
            Self::bind_at(crate::PIPE_NAME)
        }

        /// Listen on `endpoint` (a `\\.\pipe\...` path) with the restricted
        /// DACL, refusing remote clients. Fails if the pipe already exists,
        /// so a second daemon (or a squatter) cannot share it.
        ///
        /// Must be called inside a Tokio runtime.
        pub fn bind_at(endpoint: &str) -> io::Result<Self> {
            let sddl = OsStr::new(PIPE_SDDL).to_wtf_16().map_err(invalid_input)?;
            let path = OsStr::new(endpoint).to_wtf_16().map_err(invalid_input)?;
            let inner = PipeListenerOptions::new()
                .path(&*path)
                .mode(PipeMode::Bytes)
                .accept_remote(false)
                .security_descriptor(Some(SecurityDescriptor::deserialize(&sddl)?))
                .create_tokio_duplex::<Bytes>()?;
            Ok(Self { inner })
        }

        /// Wait for the next client.
        pub async fn accept(&self) -> io::Result<Connection> {
            self.inner.accept().await
        }
    }

    /// While every instance is busy, retry this often...
    const BUSY_RETRY: Duration = Duration::from_millis(20);
    /// ...this many times, before giving up.
    const BUSY_ATTEMPTS: u32 = 50;

    /// Connect to the pipe at `endpoint`.
    ///
    /// Fails with [`io::ErrorKind::NotFound`] if no daemon is listening.
    pub async fn connect_at(endpoint: &str) -> io::Result<ClientConnection> {
        let path = OsStr::new(endpoint).to_wtf_16().map_err(invalid_input)?;
        let mut attempt = 1;
        let handle = loop {
            match open_pipe(path.as_slice_with_nul()) {
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                    if attempt == BUSY_ATTEMPTS {
                        return Err(e);
                    }
                    attempt += 1;
                    tokio::time::sleep(BUSY_RETRY).await;
                }
                other => break other?,
            }
        };
        // SAFETY: `handle` is a pipe client handle opened with
        // `FILE_FLAG_OVERLAPPED`, as tokio requires, and tokio takes sole
        // ownership of it (closing it even if registration fails).
        unsafe { ClientConnection::from_raw_handle(handle.into_raw_handle()) }
    }

    /// Thin wrapper over `CreateFileW` for a pipe client.
    ///
    /// Asks only for the rights the DACL grants users: read, and write data
    /// (not `GENERIC_WRITE`, which the DACL denies). Connects at
    /// identification level, so a rogue server cannot impersonate the
    /// client. Errors come from `GetLastError`, so a missing pipe is
    /// [`io::ErrorKind::NotFound`].
    fn open_pipe(path: &[u16]) -> io::Result<OwnedHandle> {
        debug_assert_eq!(path.last(), Some(&0), "path must be NUL-terminated");
        // SAFETY: `path` is a NUL-terminated UTF-16 string that outlives the
        // call; the security attributes and template handle may be null.
        let handle = unsafe {
            CreateFileW(
                path.as_ptr(),
                FILE_GENERIC_READ | FILE_WRITE_DATA,
                0,
                ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `handle` is valid and nothing else owns it.
        Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
    }

    /// Whether this process runs elevated (with an administrator's full
    /// token). Test support: only an elevated process may serve the pipe,
    /// because the DACL gives instance creation to SYSTEM and Administrators.
    #[doc(hidden)]
    pub fn is_elevated() -> io::Result<bool> {
        let mut token = ptr::null_mut();
        // SAFETY: the current-process pseudo-handle needs no closing; on
        // success `token` receives a new handle that we own.
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `token` is valid and nothing else owns it.
        let token = unsafe { OwnedHandle::from_raw_handle(token) };
        let mut elevation = TOKEN_ELEVATION::default();
        let mut written = 0u32;
        // SAFETY: the buffer is a `TOKEN_ELEVATION` of the size passed, as
        // `TokenElevation` requires, and lives across the call.
        let ok = unsafe {
            GetTokenInformation(
                token.as_raw_handle(),
                TokenElevation,
                (&raw mut elevation).cast(),
                std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut written,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(elevation.TokenIsElevated != 0)
    }

    fn invalid_input(e: impl std::error::Error + Send + Sync + 'static) -> io::Error {
        io::Error::new(io::ErrorKind::InvalidInput, e)
    }
}

#[cfg(unix)]
mod unix {
    use std::io;
    use std::path::Path;

    use tokio::net::UnixListener;

    use super::{ClientConnection, Connection};

    /// The daemon's side of the socket.
    pub struct Listener {
        inner: UnixListener,
    }

    impl Listener {
        /// Listen on the default socket, [`crate::SOCKET_PATH`].
        pub fn bind() -> io::Result<Self> {
            Self::bind_at(crate::SOCKET_PATH)
        }

        /// Listen on the socket at `endpoint`, creating its directory and
        /// replacing a stale socket file left by an earlier run.
        ///
        /// Must be called inside a Tokio runtime.
        pub fn bind_at(endpoint: &str) -> io::Result<Self> {
            let path = Path::new(endpoint);
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            match std::fs::remove_file(path) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
            Ok(Self {
                inner: UnixListener::bind(path)?,
            })
        }

        /// Wait for the next client.
        pub async fn accept(&self) -> io::Result<Connection> {
            let (stream, _addr) = self.inner.accept().await?;
            Ok(stream)
        }
    }

    /// Connect to the socket at `endpoint`.
    pub async fn connect_at(endpoint: &str) -> io::Result<ClientConnection> {
        ClientConnection::connect(endpoint).await
    }
}
