//! `gargouille-cli serve`: the engine as a local service. It answers the contract of
//! `gargouille-api` (REST, and server-sent events on `GET /events`) on a socket only the user can
//! reach: a unix socket in the runtime directory, a named pipe on Windows. Never TCP.

mod events;
mod routes;
mod socket;
#[cfg(test)]
mod tests;

use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use gargouille_api::Event;
use gargouille_engine::Engine;
use http_body_util::combinators::BoxBody;
use hyper::body::Bytes;
use tokio::sync::broadcast;

pub use socket::{Socket, socket_path};

/// The body of every answer: whole JSON, or the event stream.
pub(crate) type Body = BoxBody<Bytes, Infallible>;

/// How many revisions of changes are kept for clients to resume from.
const KEPT_REVISIONS: i64 = 10_000;
/// How often old changes are pruned.
const PRUNE_EVERY: Duration = Duration::from_mins(10);

/// What can stop the service from starting.
#[derive(Debug, thiserror::Error)]
pub enum ServeError {
    /// Another service answers on the socket already.
    #[error("a Gargouille service is already running ({0})")]
    AlreadyRunning(String),
    /// The socket could not be made.
    #[error("cannot listen on {where_}: {error}")]
    Listen {
        /// Where.
        where_: String,
        /// Why.
        error: std::io::Error,
    },
}

/// The service: the engine, and the events it streams to every client.
#[derive(Clone)]
pub struct Service {
    engine: Arc<Engine>,
    release: String,
    events: broadcast::Sender<Arc<Event>>,
}

impl std::fmt::Debug for Service {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Service")
            .field("release", &self.release)
            .finish_non_exhaustive()
    }
}

impl Service {
    /// A service over `engine`, which says it is release `release`. It listens to the engine
    /// at once: start the engine's background sync after this. Call it within the Tokio runtime
    /// that will serve it.
    #[must_use]
    pub fn new(engine: Arc<Engine>, release: &str) -> Self {
        let service = Self {
            events: broadcast::channel(1024).0,
            engine,
            release: release.to_owned(),
        };
        events::follow(&service);
        service
    }

    /// Answers every client of `socket` until `shutdown` resolves. Old changes are pruned
    /// meanwhile: a client that resumes from a pruned revision reads everything again.
    pub async fn run(self, socket: Socket, shutdown: impl Future<Output = ()>) {
        let prune = {
            let engine = Arc::clone(&self.engine);
            tokio::spawn(async move {
                loop {
                    tokio::time::sleep(PRUNE_EVERY).await;
                    if let Err(error) = engine.prune_history(KEPT_REVISIONS).await {
                        tracing::warn!("cannot prune old changes: {error}");
                    }
                }
            })
        };
        tokio::select! {
            () = socket.serve(self) => {}
            () = shutdown => {}
        }
        prune.abort();
    }
}
