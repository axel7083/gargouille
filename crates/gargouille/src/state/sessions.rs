//! Sessions with coding agents, as the views read them: the list of sessions (plain rows) and
//! each open session (one shared entity), kept current by the bridge.
//!
//! An open session holds a window of its transcript: its last entries first, earlier ones as the
//! user scrolls up ([`SessionModel::load_before`]), and, on each change the engine publishes, the
//! entries from the first one that changed on ([`SessionModel::apply_from`]): never the whole
//! transcript again.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use gargouille_engine::Engine;
use gargouille_model::ItemKey;
use gargouille_model::agent::{
    ConfiguredAgent, SessionAbout, SessionKey, SessionState, SessionStatus, SessionSummary, Transcript,
    TranscriptEntry, Window,
};
use gpui_kit::{Context, SharedString, Task};

/// How many entries an open transcript reads at first, and each time the user scrolls to its top.
pub const TRANSCRIPT_PAGE: usize = 50;

/// How many reads an open session remembers ([`SessionModel::windows_read`]).
const READS_KEPT: usize = 64;

/// One session in a list, ready to draw: strings converted once, here, not in `render`.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionRow {
    /// The session.
    pub key: SessionKey,
    /// Its title: the user's, the agent's, or what it is about.
    pub title: SharedString,
    /// Its agent's name.
    pub agent: SharedString,
    /// Its agent's id.
    pub agent_id: String,
    /// The last part of its folder.
    pub folder: SharedString,
    /// The item it is about.
    pub about: Option<ItemKey>,
    /// Open, detached or closed.
    pub status: SessionStatus,
    /// What the agent is doing, as it last said; `None` until it says (and for a session not open).
    pub state: Option<SessionState>,
    /// The agent's last turn was not seen.
    pub unread: bool,
    /// Marked done.
    pub done: bool,
}

impl SessionRow {
    fn new(summary: &SessionSummary, agents: &HashMap<String, String>, state: Option<&SessionState>) -> Self {
        let about = summary.about.as_ref().map(|SessionAbout::Item(key)| key.clone());
        Self {
            key: summary.key,
            title: title(summary).into(),
            agent: agents
                .get(&summary.agent)
                .cloned()
                .unwrap_or_else(|| summary.agent.clone())
                .into(),
            agent_id: summary.agent.clone(),
            folder: folder_name(&summary.folder).into(),
            about,
            status: summary.status,
            state: (summary.status == SessionStatus::Open)
                .then(|| state.cloned())
                .flatten(),
            unread: summary.unread,
            done: summary.done_at.is_some(),
        }
    }
}

/// What a session is called: the user's title, the agent's, what it is about, or its number.
#[must_use]
pub fn title(summary: &SessionSummary) -> String {
    if let Some(title) = summary.shown_title().filter(|title| !title.trim().is_empty()) {
        return title.to_owned();
    }
    match &summary.about {
        Some(SessionAbout::Item(key)) => {
            rust_i18n::t!("session.title.about", item = super::reference(key)).into_owned()
        }
        None => rust_i18n::t!("session.title.untitled", number = summary.key.0).into_owned(),
    }
}

/// The last part of `folder`, as a list shows it.
fn folder_name(folder: &Path) -> String {
    folder.file_name().map_or_else(
        || folder.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// The sessions with agents (sub-agents' apart), most recently changed first, and the configured
/// agents. Views observe it.
#[derive(Debug, Default)]
pub struct SessionList {
    rows: Vec<SessionRow>,
    summaries: Vec<SessionSummary>,
    agents: Vec<ConfiguredAgent>,
    loaded: bool,
}

impl SessionList {
    /// Its rows, in order.
    #[must_use]
    pub fn rows(&self) -> &[SessionRow] {
        &self.rows
    }

    /// The session `key`, as stored.
    #[must_use]
    pub fn summary(&self, key: SessionKey) -> Option<&SessionSummary> {
        self.summaries.iter().find(|summary| summary.key == key)
    }

    /// The configured agents: Gargouille's own and the user's.
    #[must_use]
    pub fn agents(&self) -> &[ConfiguredAgent] {
        &self.agents
    }

    /// The folder of the session changed last: where a new one starts by default.
    #[must_use]
    pub fn last_folder(&self) -> Option<&Path> {
        self.summaries.first().map(|summary| summary.folder.as_path())
    }

    /// Whether it was read once (before that, it is loading, not empty).
    #[must_use]
    pub fn loaded(&self) -> bool {
        self.loaded
    }

    fn names(&self) -> HashMap<String, String> {
        self.agents
            .iter()
            .map(|agent| (agent.id.clone(), agent.name.clone()))
            .collect()
    }

    pub(super) fn set_agents(
        &mut self,
        agents: Vec<ConfiguredAgent>,
        states: &HashMap<SessionKey, SessionState>,
        cx: &mut Context<Self>,
    ) {
        if self.agents != agents {
            self.agents = agents;
            self.rebuild(states);
            cx.notify();
        }
    }

    pub(super) fn set(
        &mut self,
        summaries: Vec<SessionSummary>,
        states: &HashMap<SessionKey, SessionState>,
        cx: &mut Context<Self>,
    ) {
        let first = !self.loaded;
        self.loaded = true;
        self.summaries = summaries;
        if self.rebuild(states) || first {
            cx.notify();
        }
    }

    /// The agents' states changed: the rows say so.
    pub(super) fn states_changed(&mut self, states: &HashMap<SessionKey, SessionState>, cx: &mut Context<Self>) {
        if self.rebuild(states) {
            cx.notify();
        }
    }

    /// Rows from the summaries; whether they changed.
    fn rebuild(&mut self, states: &HashMap<SessionKey, SessionState>) -> bool {
        let names = self.names();
        let rows: Vec<SessionRow> = self
            .summaries
            .iter()
            .map(|summary| SessionRow::new(summary, &names, states.get(&summary.key)))
            .collect();
        if rows == self.rows {
            return false;
        }
        self.rows = rows;
        true
    }
}

/// A session open in a tab: shared by every view showing it, kept current by the bridge.
pub struct SessionModel {
    key: SessionKey,
    engine: Arc<Engine>,
    summary: Option<SessionSummary>,
    entries: Vec<TranscriptEntry>,
    /// Whether entries older than the first ones read may exist.
    more_before: bool,
    loaded: bool,
    deleted: bool,
    state: Option<SessionState>,
    error: Option<SharedString>,
    reads: Vec<Window>,
    paging: Option<Task<()>>,
}

impl std::fmt::Debug for SessionModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionModel")
            .field("key", &self.key)
            .field("entries", &self.entries.len())
            .field("more_before", &self.more_before)
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

impl SessionModel {
    pub(super) fn new(key: SessionKey, engine: Arc<Engine>, summary: Option<SessionSummary>) -> Self {
        Self {
            key,
            engine,
            summary,
            entries: Vec::new(),
            more_before: false,
            loaded: false,
            deleted: false,
            state: None,
            error: None,
            reads: Vec::new(),
            paging: None,
        }
    }

    /// The session.
    #[must_use]
    pub fn key(&self) -> SessionKey {
        self.key
    }

    /// The session as stored; `None` until read.
    #[must_use]
    pub fn summary(&self) -> Option<&SessionSummary> {
        self.summary.as_ref()
    }

    /// The entries read, in order: the last ones, and earlier ones as the user scrolled up.
    #[must_use]
    pub fn entries(&self) -> &[TranscriptEntry] {
        &self.entries
    }

    /// Whether entries before the first ones read may exist.
    #[must_use]
    pub fn more_before(&self) -> bool {
        self.more_before
    }

    /// Whether its transcript was read once.
    #[must_use]
    pub fn loaded(&self) -> bool {
        self.loaded
    }

    /// Whether earlier entries are being read.
    #[must_use]
    pub fn paging(&self) -> bool {
        self.paging.is_some()
    }

    /// Whether the session was deleted (or is not stored).
    #[must_use]
    pub fn deleted(&self) -> bool {
        self.deleted
    }

    /// What its agent is doing, as it last said; `None` until it says, and while it is not open.
    #[must_use]
    pub fn state(&self) -> Option<&SessionState> {
        self.state.as_ref().filter(|_| {
            self.summary
                .as_ref()
                .is_none_or(|summary| summary.status == SessionStatus::Open)
        })
    }

    /// Why its transcript could not be read.
    #[must_use]
    pub fn error(&self) -> Option<&SharedString> {
        self.error.as_ref()
    }

    /// The windows of its transcript it read, oldest first (the last few): its first read, the
    /// pages before it, the entries from a change on. Never the whole transcript.
    #[must_use]
    pub fn windows_read(&self) -> &[Window] {
        &self.reads
    }

    /// Reads the entries before the first ones it holds, when there may be some and it is not
    /// reading them already; whether it reads them now.
    pub fn load_before(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.more_before || self.paging.is_some() || !self.loaded {
            return false;
        }
        let Some(first) = self.entries.first().map(|entry| entry.seq) else {
            return false;
        };
        let window = Window::Before {
            seq: first,
            count: TRANSCRIPT_PAGE,
        };
        self.read(window);
        let read = self.engine.session_window(self.key, window);
        self.paging = Some(cx.spawn(async move |model, cx| {
            let read = read.await;
            let _ = model.update(cx, |model, cx| {
                model.paging = None;
                match read {
                    Ok(Some(transcript)) => model.prepend(transcript.entries),
                    Ok(None) => model.deleted = true,
                    Err(error) => model.error = Some(error.to_string().into()),
                }
                cx.notify();
            });
        }));
        cx.notify();
        true
    }

    /// Notes a read, for [`SessionModel::windows_read`].
    pub(super) fn read(&mut self, window: Window) {
        if self.reads.len() == READS_KEPT {
            self.reads.remove(0);
        }
        self.reads.push(window);
    }

    /// The first ones held, for a read after missed changes.
    pub(super) fn first_seq(&self) -> Option<i64> {
        self.entries.first().map(|entry| entry.seq)
    }

    /// The first read: its last entries.
    pub(super) fn apply_last(&mut self, read: gargouille_engine::Result<Option<Transcript>>, cx: &mut Context<Self>) {
        match read {
            Ok(Some(transcript)) => {
                self.more_before = transcript.entries.len() >= TRANSCRIPT_PAGE;
                self.entries = transcript.entries;
                self.summary = Some(transcript.summary);
                self.loaded = true;
                self.error = None;
            }
            Ok(None) => {
                self.loaded = true;
                self.deleted = true;
            }
            Err(error) => self.error = Some(error.to_string().into()),
        }
        cx.notify();
    }

    /// The entries from `from` on, read after a change: they replace those it holds from there
    /// (an entry removed is gone).
    pub(super) fn apply_from(
        &mut self,
        from: i64,
        read: gargouille_engine::Result<Option<Transcript>>,
        cx: &mut Context<Self>,
    ) {
        match read {
            Ok(Some(transcript)) => {
                let keep = self.entries.partition_point(|entry| entry.seq < from);
                self.entries.truncate(keep);
                self.entries.extend(transcript.entries);
                self.summary = Some(transcript.summary);
                self.error = None;
            }
            Ok(None) => self.deleted = true,
            Err(error) => self.error = Some(error.to_string().into()),
        }
        cx.notify();
    }

    fn prepend(&mut self, mut earlier: Vec<TranscriptEntry>) {
        self.more_before = earlier.len() >= TRANSCRIPT_PAGE;
        // Only what is before the first held: a change applied meanwhile kept its own.
        let first = self.entries.first().map_or(i64::MAX, |entry| entry.seq);
        earlier.retain(|entry| entry.seq < first);
        earlier.append(&mut self.entries);
        self.entries = earlier;
    }

    /// The stored session, as the list read it.
    pub(super) fn set_summary(&mut self, summary: Option<&SessionSummary>, cx: &mut Context<Self>) {
        match summary {
            Some(summary) if self.summary.as_ref() != Some(summary) => {
                self.summary = Some(summary.clone());
                cx.notify();
            }
            // Gone from the list once read: deleted.
            None if self.loaded && !self.deleted => {
                self.deleted = true;
                cx.notify();
            }
            _ => {}
        }
    }

    pub(super) fn set_state(&mut self, state: Option<SessionState>, cx: &mut Context<Self>) {
        if self.state != state {
            self.state = state;
            cx.notify();
        }
    }
}
