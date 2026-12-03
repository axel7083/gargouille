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
//! terminal.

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

pub use connection::{AgentCapabilities, Connection};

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
    /// The agent's process could not start.
    #[error("cannot start {program}: {source}")]
    Spawn {
        /// The program.
        program: String,
        /// Why.
        source: std::io::Error,
    },
    /// The agent's processes could not be ended.
    #[error("cannot stop the agent: {0}")]
    Kill(#[source] std::io::Error),
    /// The agent does not speak ACP version 1, the only one supported yet.
    #[error("the agent does not speak ACP version 1: {0}")]
    Version(String),
    /// The agent answered with an error, or broke the protocol.
    #[error("the agent: {0}")]
    Agent(String),
    /// The agent stopped, or was stopped.
    #[error("the agent stopped")]
    Stopped,
}

/// An agent result.
pub type Result<T> = std::result::Result<T, Error>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
