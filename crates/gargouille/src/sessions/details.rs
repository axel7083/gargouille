//! What the details panel says of an open session: where it runs (in git: its worktree, its
//! branch, the clone, its snapshots), how full its context is and what it cost, its sub-agents,
//! and what it runs in the background. Drawn from the session's
//! shared [`SessionModel`]; every action goes through the engine.
//!
//! A terminal's output is read only when the user opens it (`engine.terminal_output`), again when
//! more arrives while it is open (a first read that failed says why, and is read again when the
//! user asks), and shown as text: its control sequences are dropped, never
//! interpreted, and only its last [`OUTPUT_SHOWN`] bytes are drawn.

use std::collections::HashMap;
use std::sync::Arc;

use gargouille_engine::Engine;
use gargouille_model::agent::{
    BackgroundWork, Entry, ExitStatus, SessionAbout, SessionKey, SessionState, SessionStatus, SessionSummary, Terminal,
    ToolCall, ToolStatus, TranscriptEntry, Usage, Worktree,
};
use gargouille_ui::{
    AgentStatus, Alert, AlertVariant, Button, ButtonVariant, Collapsible, DescriptionList, IconName, Item, ItemSize,
    Label, Markdown, Tag, TagVariant,
    tokens::{ControlSize, Space},
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, ElementId, Entity, EventEmitter, Role, SharedString, Subscription, Task, TestSupportExt as _,
    Window, div,
};

use super::{OpenSession, agent_state, explain};
use crate::state::{SessionModel, session_title};
use crate::text;

/// The most of a terminal's output drawn, in bytes of text: its end.
pub(crate) const OUTPUT_SHOWN: usize = 16 * 1024;

/// A terminal whose output the user opened.
struct Output {
    /// What it was read at: the terminal's bytes kept and dropped then.
    read_at: Option<(u64, u64)>,
    /// The output as shown; `None` until read.
    text: Option<SharedString>,
    /// Why it could not be read, before it ever was; read again only when the user asks.
    failed: Option<SharedString>,
    /// The read on its way.
    reading: Option<Task<()>>,
}

/// What an opened terminal's output shows.
#[derive(Debug, PartialEq)]
enum OutputShown<'a> {
    /// Its first read is on its way.
    Reading,
    /// Its first read failed: why.
    Failed(&'a SharedString),
    /// Its text, as last read.
    Text(&'a SharedString),
}

impl Output {
    /// An output opened, not read yet.
    fn new() -> Self {
        Self {
            read_at: None,
            text: None,
            failed: None,
            reading: None,
        }
    }

    /// Takes what a read at `at` (the terminal's bytes kept and dropped then) brought; what the
    /// panel says of it: a read that failed after one that worked (its text stays). A first read
    /// that failed is said under the terminal, until the user reads it again.
    fn read(&mut self, at: (u64, u64), read: gargouille_engine::Result<Option<Vec<u8>>>) -> Option<SharedString> {
        self.reading = None;
        self.read_at = Some(at);
        match read {
            Ok(bytes) => {
                let (shown, cut) = shown_output(&bytes.unwrap_or_default(), OUTPUT_SHOWN);
                self.text = Some(code_block(&shown, cut || at.1 > 0).into());
                self.failed = None;
                None
            }
            Err(error) if self.text.is_none() => {
                self.failed = Some(explain(&error));
                None
            }
            Err(error) => Some(explain(&error)),
        }
    }

    /// What it shows.
    fn shown(&self) -> OutputShown<'_> {
        match (&self.text, &self.failed) {
            (Some(text), _) => OutputShown::Text(text),
            (None, Some(failed)) if self.reading.is_none() => OutputShown::Failed(failed),
            (None, _) => OutputShown::Reading,
        }
    }
}

/// The details of one open session.
pub struct SessionDetails {
    engine: Arc<Engine>,
    model: Entity<SessionModel>,
    /// The terminals whose output is open, by entry.
    outputs: HashMap<i64, Output>,
    /// The cancels on their way, by what they cancel.
    cancelling: HashMap<String, Task<()>>,
    error: Option<SharedString>,
    _model: Subscription,
}

impl std::fmt::Debug for SessionDetails {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionDetails")
            .field("outputs", &self.outputs.len())
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}

impl EventEmitter<OpenSession> for SessionDetails {}

impl SessionDetails {
    /// The details of `model`'s session.
    pub fn new(engine: Arc<Engine>, model: Entity<SessionModel>, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&model, |details, _, cx| details.model_changed(cx));
        Self {
            engine,
            model,
            outputs: HashMap::new(),
            cancelling: HashMap::new(),
            error: None,
            _model: observe,
        }
    }

    /// The session changed: open outputs that grew are read again.
    fn model_changed(&mut self, cx: &mut Context<Self>) {
        let open: Vec<i64> = self.outputs.keys().copied().collect();
        for seq in open {
            let Some(terminal) = self.terminal(seq, cx) else {
                // No longer listed: nothing more to show.
                self.outputs.remove(&seq);
                continue;
            };
            let now = (terminal.output_bytes, terminal.output_dropped);
            let output = self.outputs.get(&seq);
            if output.is_some_and(|output| output.read_at != Some(now) && output.reading.is_none()) {
                self.read_output(seq, now, cx);
            }
        }
        cx.notify();
    }

    /// The terminal at entry `seq`, as last read.
    fn terminal(&self, seq: i64, cx: &Context<Self>) -> Option<Terminal> {
        let model = self.model.read(cx);
        model
            .background_entries()
            .iter()
            .chain(model.entries())
            .find(|entry| entry.seq == seq)
            .and_then(|entry| match &entry.entry {
                Entry::Terminal(terminal) => Some(terminal.clone()),
                _ => None,
            })
    }

    /// Shows the output of the terminal at entry `seq`, or hides it.
    pub fn toggle_output(&mut self, seq: i64, cx: &mut Context<Self>) {
        if self.outputs.remove(&seq).is_some() {
            cx.notify();
            return;
        }
        let Some(terminal) = self.terminal(seq, cx) else {
            return;
        };
        self.outputs.insert(seq, Output::new());
        self.read_output(seq, (terminal.output_bytes, terminal.output_dropped), cx);
        cx.notify();
    }

    /// Reads again the output of the terminal at entry `seq`, whose first read failed.
    pub fn retry_output(&mut self, seq: i64, cx: &mut Context<Self>) {
        let Some(terminal) = self.terminal(seq, cx) else {
            return;
        };
        if self.outputs.get(&seq).is_some_and(|output| output.reading.is_none()) {
            self.read_output(seq, (terminal.output_bytes, terminal.output_dropped), cx);
            cx.notify();
        }
    }

    /// Reads the output of the terminal at entry `seq`, which had `at` bytes kept and dropped.
    fn read_output(&mut self, seq: i64, at: (u64, u64), cx: &mut Context<Self>) {
        let key = self.model.read(cx).key();
        let read = self.engine.terminal_output(key, seq);
        let task = cx.spawn(async move |details, cx| {
            let read = read.await;
            let _ = details.update(cx, |details, cx| {
                let Some(output) = details.outputs.get_mut(&seq) else {
                    return;
                };
                if let Some(error) = output.read(at, read) {
                    details.error = Some(error);
                }
                // More may have arrived meanwhile.
                details.model_changed(cx);
            });
        });
        if let Some(output) = self.outputs.get_mut(&seq) {
            output.reading = Some(task);
        }
    }

    /// Cancels background work `what` of `session` with `call`; what refused it is said.
    fn cancelling(&mut self, what: String, call: gargouille_engine::Handle<()>, cx: &mut Context<Self>) {
        self.error = None;
        let key = what.clone();
        let task = cx.spawn(async move |details, cx| {
            let outcome = call.await;
            let _ = details.update(cx, |details, cx| {
                details.cancelling.remove(&key);
                if let Err(error) = outcome {
                    details.error = Some(explain(&error));
                }
                cx.notify();
            });
        });
        self.cancelling.insert(what, task);
        cx.notify();
    }

    /// Cancels tool call `id` of the session on its own.
    pub fn cancel_tool_call(&mut self, id: &str, cx: &mut Context<Self>) {
        let key = self.model.read(cx).key();
        let call = self.engine.cancel_tool_call(key, id.to_owned());
        self.cancelling(format!("tool:{id}"), call, cx);
    }

    /// Stops terminal `id` of the session.
    pub fn cancel_terminal(&mut self, id: &str, cx: &mut Context<Self>) {
        let key = self.model.read(cx).key();
        let call = self.engine.cancel_terminal(key, id.to_owned());
        self.cancelling(format!("terminal:{id}"), call, cx);
    }

    /// Cancels the work of sub-agent `child`.
    pub fn cancel_subagent(&mut self, child: SessionKey, cx: &mut Context<Self>) {
        let call = self.engine.cancel_subagent(child);
        self.cancelling(format!("subagent:{}", child.0), call, cx);
    }

    fn render_summary(
        engine: &Engine,
        summary: &SessionSummary,
        usage: Option<&Usage>,
        git: Option<(&Worktree, usize)>,
    ) -> DescriptionList {
        let status = text(match summary.status {
            SessionStatus::Open => "session.status.open",
            SessionStatus::Detached => "session.status.detached",
            SessionStatus::Closed => "session.status.closed",
        });
        let mut list = DescriptionList::new("session-details", text("session.details"))
            .vertical(true)
            .item(text("session.details.folder"), summary.folder.display().to_string())
            .item(text("session.details.status"), status);
        if let Some(SessionAbout::Item(key)) = &summary.about {
            list = list.item(text("session.details.about"), engine.reference(key));
        }
        if let Some((worktree, snapshots)) = git {
            list = list
                .item(
                    text("session.details.repository"),
                    format!("{} · {}", worktree.repository, worktree.connection),
                )
                .item(
                    text("session.details.branch"),
                    worktree
                        .branch
                        .clone()
                        .map_or_else(|| text("session.details.in_clone"), SharedString::from),
                );
            if worktree.created {
                list = list.item(text("session.details.clone"), worktree.clone.display().to_string());
            }
            list = list.item(text("session.details.snapshots"), snapshots.to_string());
        }
        if let Some(usage) = usage {
            list = list.item(text("session.details.context"), context_said(usage));
            if let Some(cost) = &usage.cost {
                list = list.item(text("session.details.cost"), cost_said(cost.amount, &cost.currency));
            }
        }
        list
    }

    fn render_subagents(&self, children: &[SessionSummary], cx: &mut Context<Self>) -> Collapsible {
        let rows = children.iter().map(|child| {
            let id = format!("subagent-{}", child.key.0);
            let state = child
                .subagent
                .as_ref()
                .and_then(|subagent| subagent.state.as_ref())
                .map(crate::state::subagent_state);
            let (dot, label) = agent_state(child.status, state.as_ref(), child.unread);
            let title: SharedString = session_title(&self.engine, child).into();
            let key = child.key;
            let cancel = subagent_cancellable(child);
            let mut item = Item::new(ElementId::Name(id.clone().into()))
                .size(ItemSize::Sm)
                .title(title.clone())
                .label(rust_i18n::t!("session.subagent.label", title = title, state = label).into_owned())
                .link(true)
                .action(AgentStatus::new(
                    (ElementId::Name(id.clone().into()), "state"),
                    dot,
                    label,
                ))
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(OpenSession(key))));
            if let Some(description) = child
                .subagent
                .as_ref()
                .and_then(|subagent| subagent.description.clone())
            {
                item = item.description(description);
            }
            if cancel {
                let what = format!("subagent:{}", key.0);
                item = item.action(
                    Button::icon(
                        (ElementId::Name(id.into()), "cancel"),
                        IconName::CircleX,
                        rust_i18n::t!("session.subagent.cancel", title = title).into_owned(),
                    )
                    .variant(ButtonVariant::Ghost)
                    .size(ControlSize::Sm)
                    .loading(self.cancelling.contains_key(&what))
                    .on_click(cx.listener(move |details, _, _, cx| details.cancel_subagent(key, cx))),
                );
            }
            item
        });
        Collapsible::new("session-subagents", text("session.subagents"))
            .count(children.len())
            .open(true)
            .content(div().flex().flex_col().gap(Space::Xxs).children(rows))
    }

    fn render_background(&self, listed: &[BackgroundWork], window: &Window, cx: &mut Context<Self>) -> Collapsible {
        let content = if listed.is_empty() {
            div().child(
                Label::secondary(text("session.background.none"))
                    .id("session-background-none")
                    .px(Space::Xs),
            )
        } else {
            let rows: Vec<AnyElement> = listed
                .iter()
                .enumerate()
                .map(|(index, work)| self.render_work(index, work, window, cx))
                .collect();
            div().flex().flex_col().gap(Space::Xxs).children(rows)
        };
        Collapsible::new("session-background", text("session.background"))
            .count(listed.len())
            .open(true)
            .content(content)
    }

    /// One piece of background work: what it is, where it stands, and what may be done to it.
    fn render_work(&self, index: usize, work: &BackgroundWork, _window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let model = self.model.read(cx);
        let entry = |is: &dyn Fn(&Entry) -> bool| -> Option<TranscriptEntry> {
            model
                .background_entries()
                .iter()
                .find(|entry| is(&entry.entry))
                .cloned()
        };
        match work {
            BackgroundWork::ToolCall(id) => {
                let call = entry(&|entry| matches!(entry, Entry::ToolCall(call) if &call.id == id))
                    .and_then(|entry| match entry.entry {
                        Entry::ToolCall(call) => Some(call),
                        _ => None,
                    })
                    .unwrap_or_else(|| ToolCall {
                        id: id.clone(),
                        ..ToolCall::default()
                    });
                self.render_tool_call(&call, cx).into_any_element()
            }
            BackgroundWork::Terminal(id) => {
                let found = entry(&|entry| matches!(entry, Entry::Terminal(terminal) if &terminal.id == id));
                match found {
                    Some(TranscriptEntry {
                        seq,
                        entry: Entry::Terminal(terminal),
                        ..
                    }) => self.render_terminal(seq, &terminal, cx),
                    _ => Item::new(ElementId::Name(format!("background-terminal-{id}").into()))
                        .size(ItemSize::Sm)
                        .title(id.clone())
                        .action(status_tag(
                            &format!("background-terminal-{id}"),
                            text("session.background.running"),
                            TagVariant::Info,
                        ))
                        .into_any_element(),
                }
            }
            BackgroundWork::Subagent(session) => {
                let child = model
                    .subagents()
                    .and_then(|children| children.iter().find(|child| child.agent_session == *session));
                let id = format!("background-subagent-{}", session.0);
                let title: SharedString = child
                    .map_or_else(|| session.0.clone(), |child| session_title(&self.engine, child))
                    .into();
                let mut item = Item::new(ElementId::Name(id.clone().into()))
                    .size(ItemSize::Sm)
                    .title(title)
                    .description(text("session.background.subagent"));
                if let Some(child) = child {
                    let state = child
                        .subagent
                        .as_ref()
                        .and_then(|subagent| subagent.state.as_ref())
                        .map(crate::state::subagent_state);
                    let (dot, label) = agent_state(child.status, state.as_ref(), false);
                    let key = child.key;
                    item = item
                        .link(true)
                        .action(AgentStatus::new((ElementId::Name(id.into()), "state"), dot, label))
                        .on_click(cx.listener(move |_, _, _, cx| cx.emit(OpenSession(key))));
                }
                item.into_any_element()
            }
            BackgroundWork::Other { kind, .. } => Item::new(("background-other", index))
                .size(ItemSize::Sm)
                .title(rust_i18n::t!("session.background.other", kind = kind).into_owned())
                .description(text("session.background.other_detail"))
                .into_any_element(),
        }
    }

    fn render_tool_call(&self, call: &ToolCall, cx: &mut Context<Self>) -> Item {
        let id = format!("background-tool-{}", call.id);
        let title: SharedString = call.title.clone().unwrap_or_else(|| call.id.clone()).into();
        let (said, variant) = match call.status {
            Some(ToolStatus::Pending) => ("session.background.pending", TagVariant::Secondary),
            Some(ToolStatus::Paused) => ("session.background.paused", TagVariant::Warning),
            Some(ToolStatus::Completed) => ("session.background.completed", TagVariant::Success),
            Some(ToolStatus::Failed) => ("session.background.failed", TagVariant::Destructive),
            Some(ToolStatus::Cancelled) => ("session.background.cancelled", TagVariant::Outline),
            Some(ToolStatus::InProgress) | None => ("session.background.running", TagVariant::Info),
        };
        let ended = call.status.is_some_and(ToolStatus::is_final);
        let cancel = !ended && call.capabilities.is_some_and(|capabilities| capabilities.cancel);
        let mut item = Item::new(ElementId::Name(id.clone().into()))
            .size(ItemSize::Sm)
            .title(title.clone())
            .label(rust_i18n::t!("session.background.label", title = title, state = text(said)).into_owned())
            .action(status_tag(&id, text(said), variant));
        if cancel {
            let (what, call_id) = (format!("tool:{}", call.id), call.id.clone());
            item = item.action(
                Button::icon(
                    (ElementId::Name(id.into()), "cancel"),
                    IconName::CircleX,
                    rust_i18n::t!("session.background.cancel", title = title).into_owned(),
                )
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Sm)
                .loading(self.cancelling.contains_key(&what))
                .on_click(cx.listener(move |details, _, _, cx| details.cancel_tool_call(&call_id, cx))),
            );
        }
        item
    }

    fn render_terminal(&self, seq: i64, terminal: &Terminal, cx: &mut Context<Self>) -> AnyElement {
        let id = format!("background-terminal-{}", terminal.id);
        let element = |part: &'static str| ElementId::from((ElementId::Name(id.clone().into()), part));
        let title: SharedString = terminal.command.clone().unwrap_or_else(|| terminal.id.clone()).into();
        let (said, variant): (SharedString, TagVariant) = match &terminal.exit {
            Some(exit) => (exit_said(exit), TagVariant::Outline),
            None => (text("session.background.running"), TagVariant::Info),
        };
        let open = self.outputs.get(&seq);
        let cancel = terminal.exit.is_none() && terminal.capabilities.cancel;
        let mut item = Item::new(ElementId::Name(id.clone().into()))
            .size(ItemSize::Sm)
            .title(title.clone())
            .label(rust_i18n::t!("session.background.label", title = title, state = said).into_owned())
            .action(status_tag(&id, said, variant))
            .action(
                Button::icon(
                    element("output"),
                    IconName::SquareTerminal,
                    rust_i18n::t!(
                        if open.is_some() {
                            "session.background.hide_output"
                        } else {
                            "session.background.show_output"
                        },
                        title = title
                    )
                    .into_owned(),
                )
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Sm)
                .selected(open.is_some())
                .on_click(cx.listener(move |details, _, _, cx| details.toggle_output(seq, cx))),
            );
        if let Some(cwd) = &terminal.cwd {
            item = item.description(cwd.display().to_string());
        }
        if cancel {
            let (what, terminal_id) = (format!("terminal:{}", terminal.id), terminal.id.clone());
            item = item.action(
                Button::icon(
                    element("cancel"),
                    IconName::CircleX,
                    rust_i18n::t!("session.background.stop", title = title).into_owned(),
                )
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Sm)
                .loading(self.cancelling.contains_key(&what))
                .on_click(cx.listener(move |details, _, _, cx| details.cancel_terminal(&terminal_id, cx))),
            );
        }
        let output = open.map(|output| match output.shown() {
            OutputShown::Text(shown) => div()
                .id(element("text"))
                .test_support()
                .role(Role::Log)
                .aria_label(rust_i18n::t!("session.background.output", title = title).into_owned())
                .px(Space::Xs)
                .child(Markdown::new(element("markdown"), shown.clone()))
                .into_any_element(),
            OutputShown::Failed(failed) => div()
                .flex()
                .flex_col()
                .items_start()
                .gap(Space::Xxs)
                .px(Space::Xs)
                .child(
                    // Found by its id and named by its words: the design system's alert is neither.
                    div()
                        .id(element("failed"))
                        .test_support()
                        .role(Role::Alert)
                        .aria_label(failed.clone())
                        .w_full()
                        .child(Alert::new(element("alert"), AlertVariant::Destructive, failed.clone())),
                )
                .child(
                    Button::new(element("retry"), text("session.background.read_again"))
                        .variant(ButtonVariant::Outline)
                        .size(ControlSize::Sm)
                        .on_click(cx.listener(move |details, _, _, cx| details.retry_output(seq, cx))),
                )
                .into_any_element(),
            OutputShown::Reading => Label::secondary(text("session.background.reading"))
                .id(element("reading"))
                .px(Space::Xs)
                .into_any_element(),
        });
        div().flex().flex_col().child(item).children(output).into_any_element()
    }
}

/// Whether sub-agent `child` may be cancelled: its parent says it may be, and it works (as its
/// tab says: only while an agent runs for it, never on a state stored before a detach or close).
fn subagent_cancellable(child: &SessionSummary) -> bool {
    if child.status != SessionStatus::Open {
        return false;
    }
    let state = child
        .subagent
        .as_ref()
        .and_then(|subagent| subagent.state.as_ref())
        .map(crate::state::subagent_state);
    let live = matches!(state, Some(SessionState::Running | SessionState::RequiresAction));
    child
        .subagent
        .as_ref()
        .is_some_and(|subagent| subagent.capabilities.cancel)
        && live
}

/// A status as a tag at the end of a row.
fn status_tag(id: &str, said: SharedString, variant: TagVariant) -> Tag {
    Tag::new((ElementId::Name(id.to_owned().into()), "status"), said)
        .variant(variant)
        .size(ControlSize::Sm)
}

/// How a terminal's process ended, in words.
pub(crate) fn exit_said(exit: &ExitStatus) -> SharedString {
    match (&exit.signal, exit.code) {
        (Some(signal), _) => rust_i18n::t!("session.background.signalled", signal = signal),
        (None, Some(code)) => rust_i18n::t!("session.background.exited", code = code),
        (None, None) => text("session.background.ended").to_string().into(),
    }
    .into_owned()
    .into()
}

/// How full the context is, in words: its share and its tokens.
pub(crate) fn context_said(usage: &Usage) -> String {
    rust_i18n::t!(
        "session.usage.context",
        share = share(usage.used, usage.size),
        used = thousands(usage.used),
        size = thousands(usage.size)
    )
    .into_owned()
}

/// The share of `size` that `used` is, in percent, between 0 and 100.
pub(crate) fn share(used: u64, size: u64) -> u64 {
    if size == 0 {
        return 0;
    }
    used.min(size) * 100 / size
}

/// `number` with its thousands apart: `200,000`.
fn thousands(number: u64) -> String {
    let digits = number.to_string();
    let mut said = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            said.push(',');
        }
        said.push(digit);
    }
    said
}

/// What a session cost, written for the user: dollars as `$1.20`, other units after the amount.
pub(crate) fn cost_said(amount: f64, currency: &str) -> String {
    let (prefix, suffix) = if currency == "USD" {
        ("$".to_owned(), String::new())
    } else {
        (String::new(), format!(" {currency}"))
    };
    if amount > 0.0 && amount < 0.01 {
        return format!("< {prefix}0.01{suffix}");
    }
    format!("{prefix}{amount:.2}{suffix}")
}

/// A terminal's output as text: decoded (bytes that are not UTF-8 replaced), its control
/// sequences dropped (colours, cursor moves, titles: never interpreted), a carriage return
/// starting a line, other control characters but tabs dropped; then only its last `limit` bytes,
/// from a line's start (the end of its last line when that line alone is longer). Whether its
/// start was cut.
pub(crate) fn shown_output(bytes: &[u8], limit: usize) -> (String, bool) {
    let decoded = String::from_utf8_lossy(bytes);
    let mut shown = String::with_capacity(decoded.len().min(limit * 2));
    let mut chars = decoded.chars().peekable();
    while let Some(char) = chars.next() {
        match char {
            '\u{1b}' => skip_escape(&mut chars),
            // C1's control sequence introducer.
            '\u{9b}' => skip_parameters(&mut chars),
            '\r' => {
                if chars.peek() != Some(&'\n') {
                    shown.push('\n');
                }
            }
            '\n' | '\t' => shown.push(char),
            char if char.is_control() => {}
            char => shown.push(char),
        }
    }
    if shown.len() <= limit {
        return (shown, false);
    }
    let mut start = shown.len() - limit;
    while !shown.is_char_boundary(start) {
        start += 1;
    }
    // From the next line's start, when there is one with something on it: else the end of a
    // line longer than the limit.
    if let Some(line) = shown[start..].find('\n')
        && !shown[start + line + 1..].trim_end_matches('\n').is_empty()
    {
        start += line + 1;
    }
    (shown[start..].to_owned(), true)
}

/// Skips an escape sequence after its ESC: a CSI's parameters and final byte, an OSC, DCS, SOS,
/// PM or APC string up to its terminator, or the one character of a two-character sequence.
fn skip_escape(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    match chars.next() {
        Some('[') => skip_parameters(chars),
        Some(']' | 'P' | 'X' | '^' | '_') => {
            // Up to BEL or ST (ESC \).
            while let Some(char) = chars.next() {
                if char == '\u{7}' || char == '\u{9c}' {
                    break;
                }
                if char == '\u{1b}' && chars.peek() == Some(&'\\') {
                    chars.next();
                    break;
                }
            }
        }
        // Intermediate bytes, then the final one: `ESC ( B`.
        Some(' '..='/') => {
            for char in chars.by_ref() {
                if !(' '..='/').contains(&char) {
                    break;
                }
            }
        }
        _ => {}
    }
}

/// Skips a control sequence's parameters and intermediate bytes, and its final byte.
fn skip_parameters(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    for char in chars.by_ref() {
        if ('@'..='~').contains(&char) {
            break;
        }
        // Not a sequence after all: stop at what cannot be in one.
        if !(' '..='?').contains(&char) {
            break;
        }
    }
}

/// `shown` as a Markdown code block that nothing in it can end; `cut` says earlier output is
/// not shown.
fn code_block(shown: &str, cut: bool) -> String {
    let longest = shown.split(|char| char != '`').map(str::len).max().unwrap_or_default();
    let fence = "`".repeat(longest.max(2) + 1);
    let mut block = String::new();
    if cut {
        block.push('_');
        block.push_str(&text("session.background.earlier"));
        block.push_str("_\n\n");
    }
    block.push_str(&fence);
    block.push('\n');
    block.push_str(shown.trim_end_matches('\n'));
    block.push('\n');
    block.push_str(&fence);
    block
}

impl Render for SessionDetails {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (summary, usage, children, listed, git) = {
            let model = self.model.read(cx);
            (
                model.summary().cloned(),
                model.usage().cloned(),
                model.subagents().map(<[SessionSummary]>::to_vec),
                model.background().map(<[BackgroundWork]>::to_vec),
                model
                    .worktree()
                    .cloned()
                    .map(|worktree| (worktree, model.snapshots().len())),
            )
        };
        div()
            .id("session-details-panel")
            .flex()
            .flex_col()
            .gap(Space::Md)
            .children(summary.map(|summary| {
                Self::render_summary(
                    &self.engine,
                    &summary,
                    usage.as_ref(),
                    git.as_ref().map(|(worktree, snapshots)| (worktree, *snapshots)),
                )
            }))
            .children(
                children
                    .filter(|children| !children.is_empty())
                    .map(|children| self.render_subagents(&children, cx)),
            )
            // Not reported: nothing is said, never that nothing runs.
            .children(listed.map(|listed| self.render_background(&listed, window, cx)))
            .children(
                self.error
                    .clone()
                    .map(|error| Alert::new("session-details-problem", AlertVariant::Destructive, error)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_sequences_are_dropped_never_interpreted() {
        let output = "\u{1b}[1;31mred\u{1b}[0m plain\r\nnext\u{1b}]0;title\u{7}line\rover\u{1b}(Bend\u{8}\u{7}\ttab";
        let (shown, cut) = shown_output(output.as_bytes(), 1024);
        assert_eq!(shown, "red plain\nnextline\noverend\ttab");
        assert!(!cut);
        // A sequence split at the end, and bytes that are not UTF-8.
        let (shown, _) = shown_output(b"ok\x1b[3", 1024);
        assert_eq!(shown, "ok");
        let (shown, _) = shown_output(b"ok\xff!", 1024);
        assert_eq!(shown, "ok\u{fffd}!");
        // An OSC ended by ST.
        let (shown, _) = shown_output(b"a\x1b]8;;http://x\x1b\\link\x1b]8;;\x1b\\b", 1024);
        assert_eq!(shown, "alinkb");
    }

    #[test]
    fn only_the_end_of_a_long_output_is_shown_from_a_lines_start() {
        let output = (0..100)
            .map(|line| format!("line {line}"))
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        let (shown, cut) = shown_output(output.as_bytes(), 40);
        assert!(cut);
        assert!(shown.len() <= 40);
        assert!(shown.starts_with("line "));
        assert!(shown.ends_with("line 99\n"));
    }

    #[test]
    fn a_last_line_longer_than_the_limit_shows_its_end() {
        let line = "x".repeat(100);
        for (output, end) in [
            (format!("{line}\n"), format!("{}\n", "x".repeat(39))),
            (line.clone(), "x".repeat(40)),
            (format!("before\n{line}\n"), format!("{}\n", "x".repeat(39))),
            (format!("before\n{line}\n\n"), format!("{}\n\n", "x".repeat(38))),
        ] {
            let (shown, cut) = shown_output(output.as_bytes(), 40);
            assert!(cut, "{output:?}");
            assert_eq!(shown, end, "its end, not nothing: {output:?}");
        }
        // A line that fits after the cut: from its start.
        let (shown, cut) = shown_output(format!("{line}\nlast line\n").as_bytes(), 40);
        assert!(cut);
        assert_eq!(shown, "last line\n");
    }

    #[test]
    fn a_first_read_that_failed_says_why_until_read_again() {
        let mut output = Output::new();
        assert_eq!(output.shown(), OutputShown::Reading);
        let said = output.read((5, 0), Err(gargouille_engine::Error::Stopped));
        assert_eq!(said, None, "said under the terminal, not again in the panel");
        assert_ne!(
            output.shown(),
            OutputShown::Reading,
            "not read: never \"Reading\" forever"
        );
        assert_eq!(output.shown(), OutputShown::Failed(&"the engine stopped".into()));
        assert_eq!(
            output.read_at,
            Some((5, 0)),
            "the same bytes are not read again on their own"
        );
        assert!(output.reading.is_none());
        // Read again, it works: its text.
        let said = output.read((5, 0), Ok(Some(b"ready\n".to_vec())));
        assert_eq!(said, None);
        assert!(matches!(output.shown(), OutputShown::Text(text) if text.contains("ready")));
        // A later read that fails keeps the text, and the panel says why.
        let said = output.read((9, 0), Err(gargouille_engine::Error::Stopped));
        assert_eq!(said.as_deref(), Some("the engine stopped"));
        assert!(matches!(output.shown(), OutputShown::Text(text) if text.contains("ready")));
    }

    #[test]
    fn a_sub_agent_is_cancelled_only_while_open_and_working() {
        let child = |status, state, cancel| SessionSummary {
            key: SessionKey(2),
            agent: "fake".into(),
            agent_session: gargouille_model::agent::SessionId("s-child".into()),
            folder: "/tmp".into(),
            additional_directories: Vec::new(),
            about: None,
            title: None,
            agent_title: None,
            created_at: gargouille_model::Timestamp(0),
            updated_at: gargouille_model::Timestamp(0),
            last_message_at: None,
            done_at: None,
            unread: false,
            system_prompt_sent: None,
            status,
            parent: Some(SessionKey(1)),
            subagent: Some(gargouille_model::agent::Subagent {
                title: None,
                description: None,
                capabilities: gargouille_model::agent::SubagentCapabilities { cancel },
                state: Some(state),
            }),
            background: None,
        };
        let running = gargouille_model::agent::SubagentState::Running;
        let waits = gargouille_model::agent::SubagentState::RequiresAction;
        let idle = gargouille_model::agent::SubagentState::Idle { stop_reason: None };
        assert!(subagent_cancellable(&child(SessionStatus::Open, running.clone(), true)));
        assert!(subagent_cancellable(&child(SessionStatus::Open, waits, true)));
        assert!(!subagent_cancellable(&child(
            SessionStatus::Open,
            running.clone(),
            false
        )));
        assert!(!subagent_cancellable(&child(SessionStatus::Open, idle, true)));
        // Its stored state was running, but no agent runs for it any more.
        assert!(!subagent_cancellable(&child(
            SessionStatus::Detached,
            running.clone(),
            true
        )));
        assert!(!subagent_cancellable(&child(SessionStatus::Closed, running, true)));
    }

    #[test]
    fn output_cannot_end_its_code_block() {
        let block = code_block("a ``` b", false);
        assert!(block.starts_with("````\n"));
        assert!(block.ends_with("\n````"));
    }

    #[test]
    fn usage_and_cost_are_written_for_the_user() {
        let usage = Usage {
            used: 54_000,
            size: 200_000,
            cost: None,
        };
        assert_eq!(context_said(&usage), "27% · 54,000 of 200,000 tokens");
        assert_eq!(share(1, 0), 0);
        assert_eq!(cost_said(1.2, "USD"), "$1.20");
        assert_eq!(cost_said(0.001, "USD"), "< $0.01");
        assert_eq!(cost_said(3.0, "credits"), "3.00 credits");
    }
}
