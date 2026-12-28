//! The local endpoint between `sluiced` and its clients: a named pipe on
//! Windows, a Unix socket elsewhere. Never a TCP port.

use std::io;

/// A client's end of its connection to the daemon.
#[cfg(windows)]
pub type ClientConnection = tokio::net::windows::named_pipe::NamedPipeClient;

/// A client's end of its connection to the daemon.
#[cfg(unix)]
pub type ClientConnection = tokio::net::UnixStream;

/// Who is on the other end of a connection the daemon serves.
pub trait Caller {
    /// Whether the client runs as an elevated administrator or as SYSTEM.
    /// Ask after reading from it. Anything unclear is `false`.
    fn is_admin(&self) -> bool;
}

/// In-memory streams, which tests serve: never an administrator.
impl Caller for tokio::io::DuplexStream {
    fn is_admin(&self) -> bool {
        false
    }
}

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
pub use windows::{connect_at, is_elevated, server_is_trusted, Connection, Listener};

#[cfg(unix)]
pub use unix::{connect_at, server_is_trusted, Connection, Listener};

#[cfg(windows)]
mod windows {
    use std::ffi::OsStr;
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, IntoRawHandle, OwnedHandle};
    use std::pin::Pin;
    use std::ptr;
    use std::task::{Context, Poll};
    use std::time::Duration;

    use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
    use tokio::net::windows::named_pipe::{NamedPipeServer, PipeMode, ServerOptions};
    use tokio::sync::Mutex;

    use windows_sys::Win32::Foundation::{
        LocalFree, ERROR_INVALID_OWNER, ERROR_PIPE_BUSY, ERROR_SUCCESS, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
        SE_KERNEL_OBJECT,
    };
    use windows_sys::Win32::Security::{
        CheckTokenMembership, CreateWellKnownSid, GetTokenInformation, IsWellKnownSid,
        RevertToSelf, TokenElevation, WinBuiltinAdministratorsSid, WinLocalSystemSid,
        OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_ELEVATION,
        TOKEN_QUERY,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_OVERLAPPED, FILE_GENERIC_READ, FILE_WRITE_DATA, OPEN_EXISTING,
        SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
    };
    use windows_sys::Win32::System::Pipes::ImpersonateNamedPipeClient;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetCurrentThread, OpenProcessToken, OpenThreadToken,
    };

    use super::ClientConnection;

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

    /// Owner given to the pipe ahead of [`PIPE_SDDL`]: Administrators, so
    /// clients can tell the daemon's pipe from one an ordinary user made
    /// (see [`server_is_trusted`]), whatever the token's default owner is.
    const PIPE_OWNER_SDDL: &str = "O:BA";

    /// The daemon's end of one client connection.
    ///
    /// Flushing it is a no-op: a real flush of a pipe (`FlushFileBuffers`)
    /// blocks a thread until the client has read everything, so clients
    /// that never read could pin every blocking thread.
    ///
    /// Dropping it disconnects the client at once, discarding what it has
    /// not read yet, and so cancels writes it will never take. To make a
    /// final reply land, wait for the client to hang up before dropping.
    #[derive(Debug)]
    pub struct Connection(NamedPipeServer);

    impl super::Caller for Connection {
        /// Looks at the client's token by impersonating it for a moment. The
        /// client connects at identification level, which is enough to ask
        /// but not to act as it.
        fn is_admin(&self) -> bool {
            // SAFETY: an open server handle; on success this thread carries
            // the client's token until `RevertToSelf` below. There is no
            // `await` between the two.
            if unsafe { ImpersonateNamedPipeClient(self.0.as_raw_handle()) } == 0 {
                return false;
            }
            let admin = thread_token_is_admin();
            // SAFETY: no arguments.
            if unsafe { RevertToSelf() } == 0 {
                // Carrying on as someone else would be worse than stopping.
                std::process::abort();
            }
            admin
        }
    }

    /// Whether this thread's token has the Administrators group enabled. A
    /// normal token of an administrator has it for denying only, which does
    /// not count.
    fn thread_token_is_admin() -> bool {
        let mut token = ptr::null_mut();
        // SAFETY: the current-thread pseudo-handle needs no closing; on
        // success `token` receives a new handle that we own. `1` opens it
        // with the process's rights, as an identification token requires.
        if unsafe { OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, 1, &mut token) } == 0 {
            return false;
        }
        // SAFETY: `token` is valid and nothing else owns it.
        let token = unsafe { OwnedHandle::from_raw_handle(token) };
        // Room for the largest SID, aligned as one.
        let mut sid = [0u32; 17];
        let mut size = std::mem::size_of_val(&sid) as u32;
        // SAFETY: the buffer is writable and `size` is its length in bytes.
        let made = unsafe {
            CreateWellKnownSid(
                WinBuiltinAdministratorsSid,
                ptr::null_mut(),
                sid.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if made == 0 {
            return false;
        }
        let mut member = 0;
        // SAFETY: an open token and the SID written above.
        let checked = unsafe {
            CheckTokenMembership(token.as_raw_handle(), sid.as_mut_ptr().cast(), &mut member)
        };
        checked != 0 && member != 0
    }

    impl Drop for Connection {
        fn drop(&mut self) {
            // Fails only if the client is gone already, which is the goal.
            let _ = self.0.disconnect();
        }
    }

    impl AsyncRead for Connection {
        fn poll_read(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            buf: &mut ReadBuf<'_>,
        ) -> Poll<io::Result<()>> {
            Pin::new(&mut self.0).poll_read(cx, buf)
        }
    }

    impl AsyncWrite for Connection {
        fn poll_write(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            buf: &[u8],
        ) -> Poll<io::Result<usize>> {
            Pin::new(&mut self.0).poll_write(cx, buf)
        }

        fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Ready(Ok(()))
        }

        fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Ready(Ok(()))
        }
    }

    /// The daemon's side of the pipe.
    pub struct Listener {
        endpoint: String,
        /// The instance the next client connects to. `None` after creating
        /// one failed; the next [`Listener::accept`] tries again.
        pending: Mutex<Option<NamedPipeServer>>,
    }

    impl Listener {
        /// Listen on the default pipe, [`crate::PIPE_NAME`].
        pub fn bind() -> io::Result<Self> {
            Self::bind_at(crate::PIPE_NAME)
        }

        /// Listen on `endpoint` (a `\\.\pipe\...` path) with the restricted
        /// DACL, refusing remote clients. Fails with
        /// [`io::ErrorKind::PermissionDenied`] if the pipe already exists,
        /// so a second daemon cannot share it. A squatter that made the
        /// pipe first keeps it, but clients refuse to talk to it (see
        /// [`server_is_trusted`]).
        ///
        /// Must be called inside a Tokio runtime.
        pub fn bind_at(endpoint: &str) -> io::Result<Self> {
            let first = create_instance(endpoint, true)?;
            Ok(Self {
                endpoint: endpoint.to_owned(),
                pending: Mutex::new(Some(first)),
            })
        }

        /// Wait for the next client.
        ///
        /// Cancel-safe: a cancelled wait keeps its instance for the next.
        pub async fn accept(&self) -> io::Result<Connection> {
            let mut pending = self.pending.lock().await;
            if pending.is_none() {
                *pending = Some(create_instance(&self.endpoint, false)?);
            }
            let connected = pending.as_ref().expect("set above").connect().await;
            let server = pending.take().expect("set above");
            // Have the next instance ready before serving this client, so
            // the pipe never looks absent. If that fails, the next accept
            // retries (an unelevated test process can only make the first).
            *pending = create_instance(&self.endpoint, false).ok();
            connected?;
            Ok(Connection(server))
        }
    }

    /// Create one server instance of the pipe at `endpoint`: the first
    /// (failing if the pipe exists) or one more.
    fn create_instance(endpoint: &str, first: bool) -> io::Result<NamedPipeServer> {
        let mut options = ServerOptions::new();
        options
            .first_pipe_instance(first)
            .reject_remote_clients(true)
            .pipe_mode(PipeMode::Byte);
        let owned = format!("{PIPE_OWNER_SDDL}{PIPE_SDDL}");
        match create_with_sddl(&options, endpoint, &owned) {
            // Only an administrator or SYSTEM may give Administrators the
            // pipe. Anyone else (an unelevated test) keeps the default
            // owner, and clients will refuse the pipe.
            Err(e) if e.raw_os_error() == Some(ERROR_INVALID_OWNER as i32) => {
                create_with_sddl(&options, endpoint, PIPE_SDDL)
            }
            other => other,
        }
    }

    fn create_with_sddl(
        options: &ServerOptions,
        endpoint: &str,
        sddl: &str,
    ) -> io::Result<NamedPipeServer> {
        let descriptor = LocalDescriptor::from_sddl(sddl)?;
        let mut attrs = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: 0,
        };
        // SAFETY: `attrs` is a valid `SECURITY_ATTRIBUTES` whose descriptor
        // (owned by `descriptor`) outlives the call.
        unsafe { options.create_with_security_attributes_raw(endpoint, (&raw mut attrs).cast()) }
    }

    /// A security descriptor allocated by the system, freed on drop.
    struct LocalDescriptor(PSECURITY_DESCRIPTOR);

    impl LocalDescriptor {
        /// Thin wrapper over `ConvertStringSecurityDescriptorToSecurityDescriptorW`.
        fn from_sddl(sddl: &str) -> io::Result<Self> {
            let wide: Vec<u16> = sddl.encode_utf16().chain([0]).collect();
            let mut descriptor = ptr::null_mut();
            // SAFETY: `wide` is NUL-terminated and outlives the call; on
            // success `descriptor` receives a LocalAlloc'd descriptor we own.
            let ok = unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    wide.as_ptr(),
                    SDDL_REVISION_1,
                    &mut descriptor,
                    ptr::null_mut(),
                )
            };
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Self(descriptor))
        }
    }

    impl Drop for LocalDescriptor {
        fn drop(&mut self) {
            // SAFETY: the system allocated this with LocalAlloc, and nothing
            // uses it after this.
            unsafe { LocalFree(self.0) };
        }
    }

    /// Whether the pipe behind `conn` belongs to Administrators or SYSTEM,
    /// as the daemon's does. Any user can create the pipe while `sluiced`
    /// is down; such a pipe is owned by that user, and a client must not
    /// trust what it serves.
    pub fn server_is_trusted(conn: &ClientConnection) -> io::Result<bool> {
        let mut owner = ptr::null_mut();
        let mut descriptor = ptr::null_mut();
        // SAFETY: `conn` is an open pipe handle with READ_CONTROL (part of
        // FILE_GENERIC_READ); only the owner is requested, and the system
        // allocates the descriptor that `owner` points into.
        let status = unsafe {
            GetSecurityInfo(
                conn.as_raw_handle(),
                SE_KERNEL_OBJECT,
                OWNER_SECURITY_INFORMATION,
                &mut owner,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                &mut descriptor,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        let descriptor = LocalDescriptor(descriptor);
        // A descriptor without an owner is not the daemon's.
        // SAFETY: `owner` is non-null (checked first) and points into
        // `descriptor`, which is still alive.
        let trusted = !owner.is_null()
            && unsafe {
                IsWellKnownSid(owner, WinBuiltinAdministratorsSid) != 0
                    || IsWellKnownSid(owner, WinLocalSystemSid) != 0
            };
        drop(descriptor);
        Ok(trusted)
    }

    /// While every instance is busy, retry this often...
    const BUSY_RETRY: Duration = Duration::from_millis(20);
    /// ...this many times, before giving up.
    const BUSY_ATTEMPTS: u32 = 50;

    /// Connect to the pipe at `endpoint`.
    ///
    /// Fails with [`io::ErrorKind::NotFound`] if no daemon is listening.
    pub async fn connect_at(endpoint: &str) -> io::Result<ClientConnection> {
        let path: Vec<u16> = OsStr::new(endpoint).encode_wide().chain([0]).collect();
        let mut attempt = 1;
        let handle = loop {
            match open_pipe(&path) {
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
}

#[cfg(unix)]
mod unix {
    use std::fs::{self, File, OpenOptions, Permissions, TryLockError};
    use std::io;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};

    use tokio::net::UnixListener;

    use super::ClientConnection;

    const ROOT: u32 = 0;

    /// The daemon's end of one client connection.
    pub type Connection = tokio::net::UnixStream;

    impl super::Caller for Connection {
        /// Whether the client ran as root when it connected.
        fn is_admin(&self) -> bool {
            self.peer_cred().is_ok_and(|peer| peer.uid() == ROOT)
        }
    }

    /// The daemon's side of the socket.
    #[derive(Debug)]
    pub struct Listener {
        inner: UnixListener,
        path: PathBuf,
        /// Locked for as long as this daemon runs, however it ends.
        _lock: File,
    }

    impl Listener {
        /// Listen on the default socket, [`crate::SOCKET_PATH`].
        pub fn bind() -> io::Result<Self> {
            Self::bind_at(crate::SOCKET_PATH)
        }

        /// Listen on the socket at `endpoint`, which every local user may
        /// connect to. Creates its directory, and replaces a socket left by a
        /// daemon that is gone. Fails with [`io::ErrorKind::AddrInUse`] while
        /// another one runs.
        ///
        /// Must be called inside a Tokio runtime.
        pub fn bind_at(endpoint: &str) -> io::Result<Self> {
            let path = Path::new(endpoint);
            if let Some(dir) = path.parent().filter(|dir| !dir.is_dir()) {
                fs::create_dir_all(dir)?;
                // Whatever the umask: clients have to get to the socket.
                fs::set_permissions(dir, Permissions::from_mode(0o755))?;
            }
            // A socket file says nothing about whether its daemon still runs,
            // so that is what the lock is for.
            let lock = OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(path.with_extension("lock"))?;
            lock.try_lock().map_err(|e| match e {
                TryLockError::WouldBlock => io::ErrorKind::AddrInUse.into(),
                TryLockError::Error(e) => e,
            })?;
            match fs::remove_file(path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
            let inner = UnixListener::bind(path)?;
            fs::set_permissions(path, Permissions::from_mode(0o666))?;
            Ok(Self {
                inner,
                path: path.to_owned(),
                _lock: lock,
            })
        }

        /// Wait for the next client.
        pub async fn accept(&self) -> io::Result<Connection> {
            let (stream, _addr) = self.inner.accept().await?;
            Ok(stream)
        }
    }

    impl Drop for Listener {
        fn drop(&mut self) {
            // Still locked here, so it is not another daemon's.
            let _ = fs::remove_file(&self.path);
        }
    }

    /// Whether the daemon behind `conn` is trusted: it runs as root, or as
    /// the user who asks, who has nothing to fear from their own programs.
    pub fn server_is_trusted(conn: &ClientConnection) -> io::Result<bool> {
        let server = conn.peer_cred()?.uid();
        // Our own end of a new pair belongs to this process.
        let own = std::os::unix::net::UnixStream::pair()
            .and_then(|(a, _b)| {
                a.set_nonblocking(true)?;
                ClientConnection::from_std(a)
            })?
            .peer_cred()?
            .uid();
        Ok(server == ROOT || server == own)
    }

    /// Connect to the socket at `endpoint`.
    pub async fn connect_at(endpoint: &str) -> io::Result<ClientConnection> {
        ClientConnection::connect(endpoint).await
    }
}
