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
    BackgroundWork, Command, ConfigOption, ConfiguredAgent, SessionAbout, SessionKey, SessionState, SessionStatus,
    SessionSummary, StopReason, SubagentState, SubagentStop, Transcript, TranscriptEntry, TurnError, Usage, Window,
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
    /// Its config options, in the agent's order, as it last told.
    config_options: Vec<ConfigOption>,
    /// The slash commands its agent last offered.
    commands: Vec<Command>,
    /// How full its context is and what it cost, when the agent said.
    usage: Option<Usage>,
    /// Its sub-agents, in the order it announced them; `None` until read.
    subagents: Option<Vec<SessionSummary>>,
    /// The tool calls and terminals its background list names, as last read.
    background: Vec<TranscriptEntry>,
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
            config_options: Vec::new(),
            commands: Vec::new(),
            usage: None,
            subagents: None,
            background: Vec::new(),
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
    /// A sub-agent's is what its parent last said about it, when it said.
    #[must_use]
    pub fn state(&self) -> Option<SessionState> {
        let summary = self.summary.as_ref();
        if summary.is_some_and(|summary| summary.status != SessionStatus::Open) {
            return None;
        }
        summary
            .and_then(|summary| summary.subagent.as_ref())
            .and_then(|subagent| subagent.state.as_ref())
            .map(subagent_state)
            .or_else(|| self.state.clone())
    }

    /// Whether it is a sub-agent's session: it takes no prompt, and is not closed or resumed
    /// on its own.
    #[must_use]
    pub fn is_subagent(&self) -> bool {
        self.summary.as_ref().is_some_and(|summary| summary.parent.is_some())
    }

    /// Its config options, in the agent's order, as the agent last told.
    #[must_use]
    pub fn config_options(&self) -> &[ConfigOption] {
        &self.config_options
    }

    /// The slash commands its agent last offered (a sub-agent's are for display only).
    #[must_use]
    pub fn commands(&self) -> &[Command] {
        &self.commands
    }

    /// How full its context is and what it cost so far, when the agent said.
    #[must_use]
    pub fn usage(&self) -> Option<&Usage> {
        self.usage.as_ref()
    }

    /// Its sub-agents, in the order it announced them; `None` until read.
    #[must_use]
    pub fn subagents(&self) -> Option<&[SessionSummary]> {
        self.subagents.as_deref()
    }

    /// What it runs in the background, as its agent last listed it (ACP v2): `None` when the
    /// agent does not report it, which never says that nothing runs.
    #[must_use]
    pub fn background(&self) -> Option<&[BackgroundWork]> {
        self.summary.as_ref()?.background.as_deref()
    }

    /// The entries of the tool calls and terminals its background list names, as last read.
    #[must_use]
    pub fn background_entries(&self) -> &[TranscriptEntry] {
        &self.background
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
            Ok(Some(mut transcript)) => {
                self.more_before = transcript.entries.len() >= TRANSCRIPT_PAGE;
                self.entries = std::mem::take(&mut transcript.entries);
                self.head(transcript);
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
            Ok(Some(mut transcript)) => {
                let keep = self.entries.partition_point(|entry| entry.seq < from);
                self.entries.truncate(keep);
                self.entries.append(&mut transcript.entries);
                self.head(transcript);
                self.error = None;
            }
            Ok(None) => self.deleted = true,
            Err(error) => self.error = Some(error.to_string().into()),
        }
        cx.notify();
    }

    /// What the session's row says, read after a change of it alone (its config options,
    /// commands, usage, background list): its entries stay.
    pub(super) fn apply_head(&mut self, read: gargouille_engine::Result<Option<Transcript>>, cx: &mut Context<Self>) {
        match read {
            Ok(Some(transcript)) => {
                self.head(transcript);
                self.error = None;
            }
            Ok(None) => self.deleted = true,
            Err(error) => self.error = Some(error.to_string().into()),
        }
        cx.notify();
    }

    /// The session's row from a read of its transcript.
    fn head(&mut self, transcript: Transcript) {
        self.summary = Some(transcript.summary);
        self.config_options = transcript.config_options;
        self.commands = transcript.commands;
        self.usage = transcript.usage;
    }

    /// Its sub-agents, as read.
    pub(super) fn set_subagents(&mut self, subagents: Vec<SessionSummary>, cx: &mut Context<Self>) {
        if self.subagents.as_ref() != Some(&subagents) {
            self.subagents = Some(subagents);
            cx.notify();
        }
    }

    /// The entries its background list names, as read.
    pub(super) fn set_background(&mut self, entries: Vec<TranscriptEntry>, cx: &mut Context<Self>) {
        if self.background != entries {
            self.background = entries;
            cx.notify();
        }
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

/// What a sub-agent's parent says it is doing, as a session's state.
#[must_use]
pub fn subagent_state(state: &SubagentState) -> SessionState {
    match state {
        SubagentState::Running => SessionState::Running,
        SubagentState::RequiresAction => SessionState::RequiresAction,
        SubagentState::Idle { stop_reason } => match stop_reason {
            Some(SubagentStop::Reason(reason)) => SessionState::Idle {
                stop_reason: *reason,
                error: None,
            },
            Some(SubagentStop::Error { code, message }) => SessionState::Idle {
                stop_reason: StopReason::Error,
                error: Some(TurnError {
                    code: code.unwrap_or_default(),
                    message: message.clone().unwrap_or_default(),
                }),
            },
            Some(SubagentStop::Other { .. }) => SessionState::Idle {
                stop_reason: StopReason::Other,
                error: None,
            },
            None => SessionState::Idle {
                stop_reason: StopReason::EndTurn,
                error: None,
            },
        },
        SubagentState::Unknown | SubagentState::Other { .. } => SessionState::Unknown,
    }
}

/// Whether `listed` names a tool call or a terminal, whose entries are read with it.
#[must_use]
pub(super) fn names_entries(listed: Option<&[BackgroundWork]>) -> bool {
    listed.is_some_and(|listed| {
        listed
            .iter()
            .any(|work| matches!(work, BackgroundWork::ToolCall(_) | BackgroundWork::Terminal(_)))
    })
}
