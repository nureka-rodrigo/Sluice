//! The local endpoint between `sluiced` and its clients: a named pipe on
//! Windows, a Unix socket elsewhere. Never a TCP port.

use std::io;

/// One client connection, on either side.
#[cfg(windows)]
pub type Connection = interprocess::os::windows::named_pipe::tokio::DuplexPipeStream<
    interprocess::os::windows::named_pipe::pipe_mode::Bytes,
>;

/// One client connection, on either side.
#[cfg(unix)]
pub type Connection = tokio::net::UnixStream;

/// Connect to the daemon's default endpoint.
pub async fn connect() -> io::Result<Connection> {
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
pub use windows::{connect_at, Listener};

#[cfg(unix)]
pub use unix::{connect_at, Listener};

#[cfg(windows)]
mod windows {
    use std::ffi::OsStr;
    use std::io;

    use interprocess::os::windows::named_pipe::pipe_mode::Bytes;
    use interprocess::os::windows::named_pipe::tokio::PipeListener;
    use interprocess::os::windows::named_pipe::{PipeListenerOptions, PipeMode};
    use interprocess::os::windows::security_descriptor::SecurityDescriptor;
    use interprocess::os::windows::ToWtf16;

    use super::Connection;

    /// Protected DACL: deny network logons; full access for SYSTEM and
    /// Administrators; read/write for authenticated users (the unelevated
    /// GUI and CLI). Nobody else can open the pipe.
    const PIPE_SDDL: &str = "D:P(D;;GA;;;NU)(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;AU)";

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

    /// Connect to the pipe at `endpoint`.
    pub async fn connect_at(endpoint: &str) -> io::Result<Connection> {
        let path = OsStr::new(endpoint).to_wtf_16().map_err(invalid_input)?;
        Connection::connect_by_path(&*path).await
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

    use super::Connection;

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
    pub async fn connect_at(endpoint: &str) -> io::Result<Connection> {
        Connection::connect(endpoint).await
    }
}
