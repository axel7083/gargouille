//! The contract between `gargouille-cli serve` and its clients (the CLI's commands, the desktop):
//! what can be asked, what is answered, what is streamed, and how both sides tell they can talk.
//!
//! The service listens on a socket private to the user (a unix socket; a named pipe on Windows),
//! never on TCP. Queries and commands are **REST** ([`Endpoint`]); what happens is streamed as
//! **server-sent events** on `GET /events` ([`Event`], [`sse`]). `docs/api.md` describes it.

pub mod sse;

use gargouille_engine::{InboxRow, Notification, Status};
use gargouille_model::{Action, Care, Revision};
use gargouille_store::Change;
use serde::{Deserialize, Serialize};

pub use gargouille_engine::InboxQuery;
pub use gargouille_source::{Account, Receipt};

/// The version of this contract. Additive changes (a new endpoint, a new optional field, a new
/// event) keep it; anything a client written for it would misread bumps it.
pub const API_VERSION: u32 = 1;

/// `GET /version`: what a client checks first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    /// The contract's version: [`API_VERSION`] on the service's side.
    pub api: u32,
    /// The service's release (`0.2.0`).
    pub release: String,
}

impl Version {
    /// This build's version.
    #[must_use]
    pub fn current(release: &str) -> Self {
        Self {
            api: API_VERSION,
            release: release.to_owned(),
        }
    }

    /// Whether a client of this build can talk to a service of `service`.
    #[must_use]
    pub fn can_talk_to(&self, service: &Self) -> bool {
        self.api == service.api
    }
}

/// An HTTP method.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Method {
    /// Read.
    Get,
    /// Do.
    Post,
}

/// Everything the service answers. Paths with `{key}` take an item key's text form,
/// percent-encoded (`github%3Agithub.com%2Facme%2Fwidget%2112`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Endpoint {
    /// `GET /version` → [`Version`].
    Version,
    /// `GET /status` → [`Status`].
    Status,
    /// `GET /inbox?include_done=&care=` → `Vec<InboxRow>`.
    Inbox,
    /// `GET /items/{key}` → `Option<ItemView>` (`gargouille_engine::ItemView`).
    Item,
    /// `POST /items/{key}/details` (read again from the source) → nothing; the new details
    /// arrive as an event.
    RefreshDetails,
    /// `POST /items/{key}/done` with a [`DoneRequest`] → nothing.
    Done,
    /// `POST /items/{key}/reopen` → nothing.
    Reopen,
    /// `POST /items/{key}/care` with a [`CareRequest`] → nothing.
    Care,
    /// `POST /items/{key}/actions` with a [`PerformRequest`] → [`Receipt`].
    Perform,
    /// `POST /sync` (read every feed now) → nothing.
    Sync,
    /// `GET /connections/{id}/account` → [`Account`].
    Account,
    /// `GET /events` (with `Last-Event-ID: <revision>` to resume) → a stream of [`Event`]s.
    Events,
}

impl Endpoint {
    /// Every endpoint, for the service's router to match one for one.
    pub const ALL: [Self; 12] = [
        Self::Version,
        Self::Status,
        Self::Inbox,
        Self::Item,
        Self::RefreshDetails,
        Self::Done,
        Self::Reopen,
        Self::Care,
        Self::Perform,
        Self::Sync,
        Self::Account,
        Self::Events,
    ];

    /// Its method and path pattern.
    #[must_use]
    pub fn route(self) -> (Method, &'static str) {
        match self {
            Self::Version => (Method::Get, "/version"),
            Self::Status => (Method::Get, "/status"),
            Self::Inbox => (Method::Get, "/inbox"),
            Self::Item => (Method::Get, "/items/{key}"),
            Self::RefreshDetails => (Method::Post, "/items/{key}/details"),
            Self::Done => (Method::Post, "/items/{key}/done"),
            Self::Reopen => (Method::Post, "/items/{key}/reopen"),
            Self::Care => (Method::Post, "/items/{key}/care"),
            Self::Perform => (Method::Post, "/items/{key}/actions"),
            Self::Sync => (Method::Post, "/sync"),
            Self::Account => (Method::Get, "/connections/{id}/account"),
            Self::Events => (Method::Get, "/events"),
        }
    }
}

/// `POST /items/{key}/done`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoneRequest {
    /// Where the request came from, for the write log: `click`, `cli`.
    pub origin: Origin,
}

/// Where a write came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    /// A click in the desktop app.
    Click,
    /// A CLI command.
    Cli,
}

/// `POST /items/{key}/actions`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PerformRequest {
    /// Where the request came from, for the write log.
    pub origin: Origin,
    /// What to do.
    pub action: Action,
}

/// `POST /items/{key}/care`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CareRequest {
    /// The user's own verdict; `None` gives the item back to the rules.
    pub care: Option<Care>,
}

/// An error, with a status: `400` a bad request, `404` unknown, `502` the source failed, `503`
/// not connected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    /// What went wrong, to show.
    pub message: String,
}

/// What `GET /events` streams. Each event is one SSE frame: its kind is the frame's `event`, its
/// JSON the `data`; a [`Event::Changes`] frame's `id` is its revision.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// A store commit: what it touched, and the inbox rows of the items it touched as they are
    /// now (an item it touched without a row left the inbox).
    Changes {
        /// The commit's revision.
        revision: Revision,
        /// What it touched.
        changes: Vec<Change>,
        /// The touched items' rows. A client re-reads the touched items it shows in full
        /// (`GET /items/{key}`).
        rows: Vec<InboxRow>,
    },
    /// Something needs the user now.
    Notification(Notification),
    /// Where syncing stands, whenever it changes.
    Status(Status),
    /// The client asked to resume from a revision older than the service keeps: it must read
    /// everything again (`GET /inbox`) and resume from `revision`.
    Reset {
        /// The revision to resume from.
        revision: Revision,
    },
}

impl Event {
    /// The SSE `event` name.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Changes { .. } => "changes",
            Self::Notification(_) => "notification",
            Self::Status(_) => "status",
            Self::Reset { .. } => "reset",
        }
    }
}

#[cfg(test)]
mod tests;
