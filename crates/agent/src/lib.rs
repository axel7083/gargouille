//! Coding agents over the [Agent Client Protocol](https://agentclientprotocol.com) (ACP).
//!
//! A [`Connection`] is one agent: a process spawned from an [`AgentCommand`] (or any byte stream,
//! in tests), initialised with protocol v1. It opens sessions in a folder, sends them prompts,
//! cancels their turns, and hands every update the agent streams to a callback as an
//! [`Event`](gargouille_model::agent::Event).
//!
//! The updates are `gargouille_model::agent`'s, shaped like ACP v2 (messages with ids, tool calls
//! as upserts, plans with ids, a session state). The v1 adapter (`v1`) maps the wire onto them
//! and infers the session state from the prompts and their answers; a v2 adapter can sit next to
//! it. Only this crate depends on the ACP SDK, and none of its types leaves the adapter.
//!
//! - `process`: the agent in its own process group (Unix) or job object (Windows), so that
//!   stopping it ends every process it started;
//! - `connection`: the agent, its capabilities, sessions and turns;
//! - `v1`: the ACP v1 adapter;
//! - `recording` (features `test-support`, `recorder`): a recorded session, JSONL;
//! - `replay` (feature `test-support`): the agent side of a recording, played to a client
//!   (`fake-agent --replay`);
//! - `recorder` (feature `recorder`): records a session with a real agent
//!   (`cargo xtask record-agent`). The app enables neither feature.
//!
//! The app never answers a permission request for the user: until they can be asked, every
//! request is answered "cancelled". The client advertises plans only: no file system, no
//! terminal: a sign-in method run in a terminal is reported, never run (`auth.terminal` is not
//! advertised).
//!
//! What goes wrong is an [`AgentFailure`]: the program not installed, a sign-in required
//! (`-32000`), an unknown session (`-32002`), another protocol version, the process crashed (with
//! the end of its standard error), or anything else with the agent's code and message.

mod connection;
mod process;
#[cfg(feature = "recorder")]
pub mod recorder;
#[cfg(any(feature = "test-support", feature = "recorder"))]
pub mod recording;
#[cfg(feature = "test-support")]
pub mod replay;
mod v1;

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

pub use connection::Connection;
use gargouille_model::agent::AgentFailure;

/// How to start an agent: a program speaking ACP on its standard input and output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentCommand {
    /// The program, a path or a name looked up on `PATH`.
    pub program: PathBuf,
    /// Its arguments.
    pub args: Vec<String>,
    /// Environment variables added to the app's.
    pub env: Vec<(String, String)>,
}

/// What can go wrong.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The agent failed, as the user is told: not installed, signed out, crashed…
    #[error(transparent)]
    Failure(#[from] AgentFailure),
    /// The agent's processes could not be ended.
    #[error("cannot stop the agent: {0}")]
    Kill(#[source] std::io::Error),
    /// The agent was stopped.
    #[error("the agent stopped")]
    Stopped,
}

impl Error {
    /// `Other`, without a code: something went wrong on this side.
    pub(crate) fn other(message: impl std::fmt::Display) -> Self {
        Self::Failure(AgentFailure::Other {
            code: None,
            message: message.to_string(),
        })
    }
}

/// An agent result.
pub type Result<T> = std::result::Result<T, Error>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
