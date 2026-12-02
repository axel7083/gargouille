//! Where the service listens: a unix socket only the user can reach, or a named pipe on Windows.

use std::path::{Path, PathBuf};

use gargouille_platform::Paths;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;

use crate::{ServeError, Service, routes};

/// The service's address for the user of `paths`: `<runtime>/service.sock`, or on Windows the
/// named pipe `\\.\pipe\gargouille-<that directory's hash>`.
#[must_use]
pub fn socket_path(paths: &Paths) -> PathBuf {
    let socket = paths.runtime().join("service.sock");
    #[cfg(windows)]
    {
        use std::hash::{Hash as _, Hasher as _};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        socket.hash(&mut hasher);
        PathBuf::from(format!(r"\\.\pipe\gargouille-{:016x}", hasher.finish()))
    }
    #[cfg(not(windows))]
    socket
}

/// A bound socket, ready to serve. On unix, its file is removed when it is dropped.
#[derive(Debug)]
pub struct Socket {
    path: PathBuf,
    #[cfg(unix)]
    listener: tokio::net::UnixListener,
    #[cfg(windows)]
    first: tokio::net::windows::named_pipe::NamedPipeServer,
}

impl Socket {
    /// Binds `path`, private to the user. Call it within the Tokio runtime that will serve it.
    ///
    /// # Errors
    ///
    /// When a service already answers there, or the socket cannot be made.
    #[cfg(unix)]
    pub fn bind(path: &Path) -> Result<Self, ServeError> {
        use std::os::unix::fs::{DirBuilderExt as _, PermissionsExt as _};

        let listen = |error| ServeError::Listen {
            where_: path.display().to_string(),
            error,
        };
        if let Some(parent) = path.parent() {
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(parent)
                .map_err(listen)?;
        }
        if path.exists() {
            if std::os::unix::net::UnixStream::connect(path).is_ok() {
                return Err(ServeError::AlreadyRunning(path.display().to_string()));
            }
            // Left by a service that crashed: nobody answers on it.
            std::fs::remove_file(path).map_err(listen)?;
        }
        let listener = tokio::net::UnixListener::bind(path).map_err(listen)?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).map_err(listen)?;
        Ok(Self {
            path: path.to_owned(),
            listener,
        })
    }

    /// Creates the named pipe `path`, refusing clients from other machines. Call it within the
    /// Tokio runtime that will serve it.
    ///
    /// # Errors
    ///
    /// When a service already answers there, or the pipe cannot be made.
    #[cfg(windows)]
    pub fn bind(path: &Path) -> Result<Self, ServeError> {
        let first = tokio::net::windows::named_pipe::ServerOptions::new()
            .first_pipe_instance(true)
            .reject_remote_clients(true)
            .create(path)
            .map_err(|error| {
                if error.kind() == std::io::ErrorKind::PermissionDenied {
                    ServeError::AlreadyRunning(path.display().to_string())
                } else {
                    ServeError::Listen {
                        where_: path.display().to_string(),
                        error,
                    }
                }
            })?;
        Ok(Self {
            path: path.to_owned(),
            first,
        })
    }

    /// Where it listens.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Answers every connection, each in its own task, until the socket fails.
    #[cfg(unix)]
    pub(crate) async fn serve(self, service: Service) {
        loop {
            match self.listener.accept().await {
                Ok((stream, _)) => connection(TokioIo::new(stream), service.clone()),
                Err(error) => {
                    tracing::error!("the service's socket failed: {error}");
                    return;
                }
            }
        }
    }

    /// Answers every connection, each on its own pipe instance, until the pipe fails.
    #[cfg(windows)]
    pub(crate) async fn serve(self, service: Service) {
        use tokio::net::windows::named_pipe::ServerOptions;
        // The first instance is the one `bind` made; the next one is made as soon as a client
        // takes the current one, so a later client always finds one waiting.
        let mut server = self.first;
        loop {
            if let Err(error) = server.connect().await {
                tracing::error!("the service's pipe failed: {error}");
                return;
            }
            let next = match ServerOptions::new().reject_remote_clients(true).create(&self.path) {
                Ok(next) => next,
                Err(error) => {
                    tracing::error!("the service's pipe failed: {error}");
                    return;
                }
            };
            connection(TokioIo::new(server), service.clone());
            server = next;
        }
    }
}

#[cfg(unix)]
impl Drop for Socket {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Serves one client's requests on `io`, in its own task.
fn connection<Io>(io: TokioIo<Io>, service: Service)
where
    Io: tokio::io::AsyncRead + tokio::io::AsyncWrite + Send + Unpin + 'static,
{
    tokio::spawn(async move {
        let handler = service_fn(move |request| routes::handle(service.clone(), request));
        if let Err(error) = hyper::server::conn::http1::Builder::new()
            .serve_connection(io, handler)
            .await
        {
            tracing::debug!("a client left: {error}");
        }
    });
}
