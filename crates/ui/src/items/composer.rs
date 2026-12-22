//! Where the user writes to an agent: several lines, items mentioned inline, what is attached,
//! the agent, send or stop.

use std::path::PathBuf;
use std::sync::Arc;

use gargouille_model::agent::Command;
use gargouille_model::{Container, ItemKey};
use gpui_kit::Focusable as _;
use gpui_kit::StyleRefinement;
use gpui_kit::assets::IconName;
use gpui_kit::base::TestTextExt as _;
use gpui_kit::base::input::Position;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::input::{
    Enter, Escape, InlineTokenContext, InputContent, InputEvent, MoveDown, MoveUp, RopeExt as _, TextareaState,
};
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::component::{ActiveTheme as _, Icon};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClipboardEntry, ClipboardItem, Context, Div, ElementId, Entity, EventEmitter, ExternalPaths,
    FocusHandle, Hsla, Image, Pixels, Role, SharedString, Subscription, TestSupportExt as _, Window, div,
};

use super::ItemChip;
use super::composer_chip::{ComposerChip, remove_focus};
use super::field_suggestions::{
    Hang, anchored_list, item_suggestion, measure, room, token, tokenize_references, trigger_at,
};
use super::fold::ChipFoldLabels;
use crate::forms::typeahead::{Trigger, Typeahead};
use crate::live;
use crate::overlays::{Escape as TipEscape, Tip};
use crate::theme::ActiveSurfaces as _;
use crate::tokens::{ControlSize, Radius, Space, Typography};
use crate::{Button, ButtonVariant, Label, Spinner, Suggestion, SuggestionList, Textarea};

/// The most lines the composer grows to before it scrolls.
const MAX_LINES: usize = 12;

/// How many messages sent Up can write again: the last one today, more later.
const HISTORY: usize = 50;

/// The most items the `@` list offers.
const MAX_SUGGESTIONS: usize = 6;

/// What the user sends: the text, items written inline as their reference, and the items it
/// mentions. It also keeps the field's content as it was (the mentions as items), so that
/// [`ComposerState::restore`] can put it back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompt {
    /// The text.
    pub text: String,
    /// The items mentioned, in order.
    pub items: Vec<ItemKey>,
    /// The field's content: the text and its mentions where they were.
    content: InputContent,
}

impl Prompt {
    /// A message of `text` alone, mentioning nothing: one not written in a composer (a
    /// suggestion the user picked).
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            content: InputContent::new(text.clone()),
            text,
            items: Vec::new(),
        }
    }
}

/// Something the user gave the composer to attach: its owner decides what it takes, and shows it
/// as an [`AttachmentChip`](crate::AttachmentChip).
#[derive(Clone, PartialEq, Eq)]
pub enum Attached {
    /// An image pasted from the clipboard.
    Image(Arc<Image>),
    /// A file dropped on the composer, or copied and pasted.
    File(PathBuf),
}

impl std::fmt::Debug for Attached {
    /// An image as its format and size, never its bytes.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Image(image) => f
                .debug_struct("Image")
                .field("format", &image.format)
                .field("bytes", &image.bytes.len())
                .finish(),
            Self::File(path) => f.debug_tuple("File").field(path).finish(),
        }
    }
}

/// What a composer asks of its owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComposerEvent {
    /// Send this. The field keeps it until its owner takes it with [`ComposerState::accept`]:
    /// an owner that refuses it (an attachment that can't go, a turn running) does nothing, and
    /// the text, its mentions and what is attached stay as they were.
    Send(Prompt),
    /// Stop the running turn, or what its owner does when it can be stopped
    /// ([`ComposerStatus::stoppable`]).
    Stop,
    /// Attach these: pasted or dropped, in order.
    Attach(Vec<Attached>),
}

/// What the list above the field offers.
#[derive(Debug, Clone)]
enum Suggestions {
    /// Items, for an `@`.
    Items(Vec<ItemKey>),
    /// The agent's commands, for a `/` starting the message.
    Commands(Vec<Command>),
}

impl Suggestions {
    fn len(&self) -> usize {
        match self {
            Self::Items(items) => items.len(),
            Self::Commands(commands) => commands.len(),
        }
    }

    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The triggers of the composer: the agent's commands, then items.
const TRIGGERS: [Trigger; 2] = [Trigger::start('/'), Trigger::word('@')];

/// An `@` or a `/` being typed, and what it may mean.
#[derive(Debug)]
struct Mention {
    typeahead: Typeahead,
    suggestions: Suggestions,
}

/// A composer's state: its text, the `@` list, what was sent before. Its owner subscribes to
/// [`ComposerEvent`]s.
pub struct ComposerState {
    input: Entity<TextareaState>,
    home: Option<Container>,
    mention: Option<Mention>,
    commands: Vec<Command>,
    /// The messages accepted, their mentions as items, for Up.
    sent: Vec<InputContent>,
    /// Enter was pressed while Send is blocked: why shows over Send while the field has the
    /// focus, and is said, until the text changes or Escape hides it.
    explaining: bool,
    _input: Subscription,
}

impl EventEmitter<ComposerEvent> for ComposerState {}

impl ComposerState {
    /// An empty composer, showing `placeholder` ("Ask Claude about acme/infra!88").
    pub fn new(placeholder: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let placeholder = placeholder.into();
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, MAX_LINES)
                .submit_on_enter(true)
                .autocorrect(true)
                .placeholder(placeholder)
        });
        let subscription = cx.subscribe_in(&input, window, Self::on_input);
        Self {
            input,
            home: None,
            mention: None,
            commands: Vec::new(),
            sent: Vec::new(),
            explaining: false,
            _input: subscription,
        }
    }

    /// Where bare references (`#12`) are read: the conversation's repository, or that of the item
    /// it is about (its key says it).
    #[must_use]
    pub fn home(mut self, home: impl Into<Container>) -> Self {
        self.home = Some(home.into());
        self
    }

    /// Reads bare references in `home` from now on, in place of the one before; `None` reads none
    /// (no repository, or no telling which). What is already an item stays one.
    pub fn set_home(&mut self, home: Option<Container>) {
        self.home = home;
    }

    /// The agent's slash commands, offered when a message starts with `/`; they replace the ones
    /// before.
    pub fn set_commands(&mut self, commands: Vec<Command>, cx: &mut Context<Self>) {
        self.commands = commands;
        cx.notify();
    }

    /// Shows `placeholder` while nothing is written, in place of the one before ("Ask Claude",
    /// once the session's agent is known).
    pub fn set_placeholder(
        &mut self,
        placeholder: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let placeholder = placeholder.into();
        self.input
            .update(cx, |input, cx| input.set_placeholder(placeholder, window, cx));
    }

    /// Asks its owner to attach what was pasted or dropped; nothing when there is nothing.
    fn attach(attached: Vec<Attached>, cx: &mut Context<Self>) {
        if !attached.is_empty() {
            cx.emit(ComposerEvent::Attach(attached));
        }
    }

    /// Its text field.
    #[must_use]
    pub fn input(&self) -> &Entity<TextareaState> {
        &self.input
    }

    /// Whether nothing is written.
    #[must_use]
    pub fn is_empty(&self, cx: &App) -> bool {
        self.input.read(cx).value().trim().is_empty()
    }

    /// Asks its owner to send what is written, if anything ([`ComposerEvent::Send`]). The field
    /// keeps it: the owner takes it out with [`ComposerState::accept`] once it takes the message.
    /// A reference typed in full at its end is an item too. Blank text is never sent from here,
    /// whatever is attached: Send and Enter send what is attached alone.
    pub fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.submit(false, window, cx);
    }

    /// [`ComposerState::send`]; with blank text too when its owner has something `attached`.
    fn submit(&mut self, attached: bool, window: &mut Window, cx: &mut Context<Self>) {
        tokenize_references(&self.input, self.home.as_ref(), true, window, cx);
        let content = self.input.read(cx).content();
        if content.text().trim().is_empty() && !attached {
            return;
        }
        let items = content
            .tokens()
            .iter()
            .filter_map(|span| span.token().id().parse().ok())
            .collect::<Vec<ItemKey>>();
        cx.emit(ComposerEvent::Send(Prompt {
            text: content.text().to_string(),
            items,
            content,
        }));
    }

    /// Takes `prompt`, which [`ComposerEvent::Send`] gave, out of the field, and Up writes it
    /// again. Its owner calls it once it accepted the message: at once, or later (a session
    /// starting first). What the user wrote after the message meanwhile stays, mentions as
    /// items; a message the user changed meanwhile stays as they left it.
    /// It is taken out in place, as an edit: the caret stays where the user is typing, and
    /// undo keeps working.
    pub fn accept(&mut self, prompt: &Prompt, window: &mut Window, cx: &mut Context<Self>) {
        // What was attached alone leaves nothing to write again.
        if !prompt.content.text().trim().is_empty() {
            self.sent.push(prompt.content.clone());
            if self.sent.len() > HISTORY {
                self.sent.remove(0);
            }
        }
        self.explaining = false;
        let written = self.input.read(cx).content();
        if let Some(end) = taken(&written, &prompt.content) {
            self.mention = None;
            self.input.update(cx, |input, cx| {
                let selection = input.selected_range();
                input.set_selected_range(0..end, cx);
                input.replace("", window, cx);
                let shifted = |at: usize| at.saturating_sub(end);
                input.set_selected_range(shifted(selection.start)..shifted(selection.end), cx);
            });
            if !self.is_empty(cx) {
                self.changed(window, cx);
            }
        }
        cx.notify();
    }

    /// Puts `prompt` back in the field as it was sent, its mentions as items: a message accepted
    /// but then refused before anything went (the engine refused it), or one not written here (a
    /// suggestion picked). What was written since stays after it, a line apart. What was
    /// attached is its owner's to give back: a [`Prompt`] holds the text alone.
    pub fn restore(&mut self, prompt: &Prompt, window: &mut Window, cx: &mut Context<Self>) {
        let since = self.input.read(cx).content();
        let content = if since.text().trim().is_empty() {
            prompt.content.clone()
        } else {
            joined(&prompt.content, &since)
        };
        let end = content.text().len();
        self.input.update(cx, |input, cx| {
            input.set_value(content, window, cx);
            let end = input.text().offset_to_position(end);
            input.set_cursor_position(end, window, cx);
        });
        self.changed(window, cx);
    }

    /// Asks to stop the running turn, or the owner's stoppable progress.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        cx.emit(ComposerEvent::Stop);
    }

    fn on_input(
        &mut self,
        _input: &Entity<TextareaState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Enter is the composer's keys' (`keyboard`): the field only tells its changes.
        if let InputEvent::Change = event {
            self.changed(window, cx);
        }
    }

    /// After an edit: references typed in full become items, and an `@` opens the list.
    pub(crate) fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.explaining = false;
        tokenize_references(&self.input, self.home.as_ref(), false, window, cx);
        let (text, cursor) = {
            let input = self.input.read(cx);
            (input.value(), input.cursor())
        };
        self.mention = Typeahead::find(&text, cursor, &TRIGGERS).and_then(|(typeahead, query)| {
            let suggestions = if typeahead.trigger.at_start {
                let query = query.to_lowercase();
                Suggestions::Commands(
                    self.commands
                        .iter()
                        .filter(|command| command.name.to_lowercase().starts_with(&query))
                        .cloned()
                        .collect(),
                )
            } else {
                let mut items = live::suggest(query, cx);
                items.truncate(MAX_SUGGESTIONS);
                Suggestions::Items(items)
            };
            (!suggestions.is_empty()).then(|| Mention {
                typeahead: typeahead.offering(suggestions.len()),
                suggestions,
            })
        });
        cx.notify();
    }

    /// Puts the chosen suggestion (`index`, or the selected one) where the `@` or `/` is: an item
    /// as itself, a command as its name.
    pub(crate) fn pick(&mut self, index: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mention) = self.mention.take() else { return };
        let Some(index) = index.or(mention.typeahead.selected()) else {
            return;
        };
        let range = mention.typeahead.range.clone();
        let key = match &mention.suggestions {
            Suggestions::Items(items) => items.get(index).cloned(),
            Suggestions::Commands(commands) => {
                if let Some(command) = commands.get(index) {
                    let rest = self.input.read(cx).value()[range.end..].to_string();
                    let written = format!("/{} ", command.name);
                    // The field counts a line's characters in UTF-16 units.
                    let end = u32::try_from(written.encode_utf16().count()).unwrap_or_default();
                    self.input.update(cx, |input, cx| {
                        input.set_value(format!("{written}{}", rest.trim_start()), window, cx);
                        input.set_cursor_position(Position::new(0, end), window, cx);
                    });
                }
                None
            }
        };
        let Some(key) = key else {
            cx.notify();
            return;
        };
        let reference = live::snapshot(&key, cx).map_or_else(|| key.to_string().into(), |item| item.reference);
        self.input.update(cx, |input, cx| {
            if input
                .replace_range_with_token(range, token(&key, &reference), window, cx)
                .is_ok()
            {
                input.insert(" ", window, cx);
            }
        });
        self.mention = None;
        cx.notify();
    }

    /// Moves the selection of the list; `false` when no list is open.
    fn select(&mut self, delta: isize, cx: &mut Context<Self>) -> bool {
        let moved = self
            .mention
            .as_mut()
            .is_some_and(|mention| mention.typeahead.select(delta));
        cx.notify();
        moved
    }

    /// Closes the `@` list; `false` when none was open.
    fn close(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.mention.take().is_some();
        cx.notify();
        open
    }

    /// Writes the last message sent again, to change it; `false` when there is none or the field
    /// is not empty.
    fn recall(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.is_empty(cx) {
            return false;
        }
        let Some(last) = self.sent.last().cloned() else {
            return false;
        };
        let end = last.text().len();
        self.input.update(cx, |input, cx| {
            input.set_value(last, window, cx);
            input.set_selected_range(end..end, cx);
        });
        true
    }
}

impl std::fmt::Debug for ComposerState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ComposerState")
            .field("home", &self.home)
            .field("mention", &self.mention)
            .finish_non_exhaustive()
    }
}

/// Where `sent` ends in `written`, with the line break or spaces after it, when `written` starts
/// with it as it was sent: the same text and mentions, ending there (what follows is a space,
/// a mention, or nothing). None when the user changed it (`Fix the test` made `Fix the tests`).
fn taken(written: &InputContent, sent: &InputContent) -> Option<usize> {
    let end = sent.text().len();
    if !written.text().starts_with(sent.text().as_ref()) {
        return None;
    }
    let (before, rest): (Vec<_>, Vec<_>) = written.tokens().iter().partition(|span| span.range().start < end);
    if before.iter().any(|span| span.range().end > end) || !before.iter().copied().eq(sent.tokens().iter()) {
        return None;
    }
    let tail = &written.text()[end..];
    let mention = rest.iter().map(|span| span.range().start).min();
    if !(tail.is_empty() || tail.starts_with(char::is_whitespace) || mention == Some(end)) {
        return None;
    }
    // The line break or spaces after it go with it, up to a mention.
    let skipped = tail.len() - tail.trim_start().len();
    Some(mention.map_or(end + skipped, |mention| mention.min(end + skipped)))
}

/// `first`, then `then` a line apart, each keeping its mentions where they were.
fn joined(first: &InputContent, then: &InputContent) -> InputContent {
    let offset = first.text().len() + 1;
    let joined = InputContent::new(format!("{}\n{}", first.text(), then.text()));
    let shifted = then.tokens().iter().map(|span| {
        let range = span.range();
        (range.start + offset..range.end + offset, span.token())
    });
    first
        .tokens()
        .iter()
        .map(|span| (span.range(), span.token()))
        .chain(shifted)
        // Each range holds its token's text in the joined text, so none is refused.
        .fold(joined, |content, (range, token)| {
            content.clone().with_token(range, token.clone()).unwrap_or(content)
        })
}

/// Where the agent's session stands, as the composer shows it.
pub enum ComposerStatus {
    /// Waiting for a message.
    Ready,
    /// A turn runs: send becomes stop, and Enter sends nothing.
    Working,
    /// The agent waits for an answer in the conversation (a confirmation, a question): this
    /// says so, and nothing is sent before it is answered (Send and Enter do nothing).
    Waiting(SharedString),
    /// Something its owner does before a message can go ("Starting the session…"): said with a
    /// spinner, quietly; Send and Enter do nothing. With `stop` ("Stop cloning"), it can be
    /// stopped: Stop, named so, takes Send's place, and a click, Enter or Space on it, or
    /// Escape, tells the owner ([`ComposerEvent::Stop`]), as for a turn. Built with
    /// [`progress`](Self::progress) or [`stoppable`](Self::stoppable).
    Progress {
        /// What the owner does.
        text: SharedString,
        /// Stop's name, when it can be stopped.
        stop: Option<SharedString>,
    },
    /// The agent cannot be written to: why, and what fixes it (sign in, open settings).
    Unavailable {
        /// Why.
        reason: SharedString,
        /// What fixes it: a [`Button`].
        action: Option<AnyElement>,
    },
}

impl ComposerStatus {
    /// Its owner does `text` before a message can go, nothing to stop.
    pub fn progress(text: impl Into<SharedString>) -> Self {
        Self::Progress {
            text: text.into(),
            stop: None,
        }
    }

    /// Its owner does `text` before a message can go, and it can be stopped with Stop, named
    /// `stop` ("Stop cloning").
    pub fn stoppable(text: impl Into<SharedString>, stop: impl Into<SharedString>) -> Self {
        Self::Progress {
            text: text.into(),
            stop: Some(stop.into()),
        }
    }
}

impl std::fmt::Debug for ComposerStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ready => f.write_str("Ready"),
            Self::Working => f.write_str("Working"),
            Self::Waiting(text) => f.debug_tuple("Waiting").field(text).finish(),
            Self::Progress { text, stop } => f
                .debug_struct("Progress")
                .field("text", text)
                .field("stop", stop)
                .finish(),
            Self::Unavailable { reason, .. } => f
                .debug_struct("Unavailable")
                .field("reason", reason)
                .finish_non_exhaustive(),
        }
    }
}

/// Where the user writes to the agent: several lines that grow (Enter sends, Shift+Enter starts a
/// line), items mentioned inline (`@` lists them; a reference typed in full becomes one), what is
/// attached, the agent, and send, or stop while the agent works or its owner's progress can be
/// stopped. Up writes the last message again; Escape closes the list, or stops the turn or that
/// progress.
///
/// Follows the prompt input of [shadcn-svelte's AI elements](https://www.shadcn-svelte.com/docs/components).
#[derive(IntoElement)]
pub struct Composer {
    style: StyleRefinement,
    id: ElementId,
    state: Entity<ComposerState>,
    label: SharedString,
    send: SharedString,
    stop: SharedString,
    status: ComposerStatus,
    attachments: Vec<ComposerChip>,
    fold_labels: Option<ChipFoldLabels>,
    attach: Option<AnyElement>,
    takes_attachments: bool,
    agent: Option<AnyElement>,
    settings: Vec<AnyElement>,
    usage: Option<AnyElement>,
    hint: Option<SharedString>,
    min_lines: Option<u16>,
    send_blocked: Option<SharedString>,
    shown: Shown,
}

/// What a story shows that a user opens: all that is attached, why Send is blocked.
#[derive(Default, Clone, Copy)]
struct Shown {
    unfolded: bool,
    blocked: bool,
}

impl Composer {
    /// The composer of `state`; `label` names it ("Message to Claude"), `send` and `stop` its
    /// button.
    pub fn new(
        id: impl Into<ElementId>,
        state: &Entity<ComposerState>,
        label: impl Into<SharedString>,
        send: impl Into<SharedString>,
        stop: impl Into<SharedString>,
    ) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            state: state.clone(),
            label: label.into(),
            send: send.into(),
            stop: stop.into(),
            status: ComposerStatus::Ready,
            attachments: Vec::new(),
            fold_labels: None,
            attach: None,
            takes_attachments: false,
            agent: None,
            settings: Vec::new(),
            usage: None,
            hint: None,
            min_lines: None,
            send_blocked: None,
            shown: Shown::default(),
        }
    }

    /// Shows why Send is blocked, as Enter in the field does: for a story.
    #[must_use]
    #[cfg(feature = "stories")]
    pub(crate) fn show_blocked(mut self) -> Self {
        self.shown.blocked = true;
        self
    }

    /// Shows all it has attached, as its "+N more" does: for a story.
    #[must_use]
    #[cfg(feature = "stories")]
    pub(crate) fn unfolded(mut self) -> Self {
        self.shown.unfolded = true;
        self
    }

    /// The lines its field takes at least, empty: a taller box where a conversation starts.
    /// A click anywhere in them writes in the field.
    #[must_use]
    pub fn min_lines(mut self, lines: u16) -> Self {
        self.min_lines = Some(lines);
        self
    }

    /// [`Composer::min_lines`] unless its owner set them.
    pub(crate) fn min_lines_or(mut self, lines: u16) -> Self {
        self.min_lines.get_or_insert(lines);
        self
    }

    /// Where the session stands.
    #[must_use]
    pub fn status(mut self, status: ComposerStatus) -> Self {
        self.status = status;
        self
    }

    /// Nothing can be sent, and `reason` says why ("A file can't be sent: this agent doesn't take
    /// images"): Send is disabled, with the reason as its tooltip and its accessible description,
    /// and Enter sends nothing but shows the reason over Send. For what its owner knows won't go
    /// before the user changes it.
    #[must_use]
    pub fn send_blocked(mut self, reason: impl Into<SharedString>) -> Self {
        self.send_blocked = Some(reason.into());
        self
    }

    /// Adds what is attached to the message, above the text: each an
    /// [`AttachmentChip`](crate::AttachmentChip) (an image, a file) or a
    /// [`ContextChip`](crate::ContextChip) (an item), with its remove button, in the order given,
    /// across calls. On two lines at most, the rest folded behind a button that says `labels` (the
    /// last given). The composer keeps the keyboard's place: when a chip goes with the focus on
    /// its ×, the focus goes to the previous chip's ×, else the next one's, else the field. Each
    /// chip's id is its own and stays with it while it is attached: the focus follows the ids.
    #[must_use]
    pub fn attachments<C: Into<ComposerChip>>(
        mut self,
        labels: ChipFoldLabels,
        chips: impl IntoIterator<Item = C>,
    ) -> Self {
        self.fold_labels = Some(labels);
        self.attachments.extend(chips.into_iter().map(Into::into));
        self
    }

    /// Whether its owner takes attachments: a pasted image or copied files, and files dropped on
    /// it (its edge shows where while they are dragged over it), go to the owner as
    /// [`ComposerEvent::Attach`]. Off by default: a paste is written as text and nothing can be
    /// dropped, so nothing is taken that would then be lost.
    #[must_use]
    pub fn takes_attachments(mut self, takes: bool) -> Self {
        self.takes_attachments = takes;
        self
    }

    /// The button that attaches files, first under the text: a ghost icon [`Button`] opening the
    /// system's file picker. What it picks goes back through [`Composer::attachments`], as what is
    /// pasted or dropped does through [`ComposerEvent::Attach`]
    /// ([`Composer::takes_attachments`]).
    #[must_use]
    pub fn attach_button(mut self, button: impl IntoElement) -> Self {
        self.attach = Some(button.into_any_element());
        self
    }

    /// The agent: a [`DropdownMenu`](crate::DropdownMenu) of the configured ones, in the toolbar
    /// of a conversation's composer. Not on a [`ConversationStart`](crate::ConversationStart):
    /// there the agent is its first [`SessionSetting`](crate::SessionSetting), under the composer,
    /// and comes back here once the first message is sent.
    #[must_use]
    pub fn agent(mut self, agent: impl IntoElement) -> Self {
        self.agent = Some(agent.into_any_element());
        self
    }

    /// Adds a setting of the session after the agent: a [`ConfigPicker`](crate::ConfigPicker), in the agent's order.
    #[must_use]
    pub fn setting(mut self, setting: impl IntoElement) -> Self {
        self.settings.push(setting.into_any_element());
        self
    }

    /// How to use the `@` and `/` list, under it ("Enter to insert · Esc to close").
    #[must_use]
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// How full the context is, before send: a [`ContextUsage`](crate::ContextUsage).
    #[must_use]
    pub fn usage(mut self, usage: impl IntoElement) -> Self {
        self.usage = Some(usage.into_any_element());
        self
    }
}

impl RenderOnce for Composer {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let theme = cx.theme();
        let (border, muted, warning, foreground) =
            (theme.input, theme.muted_foreground, theme.warning, theme.foreground);
        let surface = cx.surfaces().inline;
        let radius = Radius::Lg.get(cx);
        let id = self.id.clone();
        let state = self.state.clone();
        let room = room(&id, window, cx);
        let (input, empty, suggestions) = {
            let composer = self.state.read(cx);
            let suggestions = composer.mention.as_ref().map(|mention| {
                let at = trigger_at(composer.input.read(cx), &mention.typeahead, &room, window);
                (mention.suggestions.clone(), mention.typeahead.selected(), at)
            });
            (composer.input.clone(), composer.is_empty(cx), suggestions)
        };
        let font = Typography::Md.size().to_pixels(window.rem_size());
        let line = Typography::Md.line_height().to_pixels(window.rem_size());
        let unavailable = matches!(self.status, ComposerStatus::Unavailable { .. });
        let turn = Turn::of(&self.status);
        let working = turn == Turn::Working;
        // What Stop is named: what the owner does, when it is what stops.
        let stop = match &self.status {
            ComposerStatus::Progress { stop: Some(stop), .. } => stop.clone(),
            _ => self.stop.clone(),
        };

        let focus = input.read(cx).focus_handle(cx);
        // An attachment goes with the message, blank text or not; an item it is about doesn't.
        let has_attachments = self.attachments.iter().any(ComposerChip::is_attachment);
        let attached = self.attached(&focus, window, cx);
        // The field never laid out yet (its text was just set): place the list on the next frame.
        // Once laid out, a trigger out of view leaves the list at the field's start: no loop.
        if !unavailable
            && input.read(cx).text_bounds().is_none()
            && suggestions.as_ref().is_some_and(|(_, _, at)| at.is_none())
        {
            window.refresh();
        }
        let list = suggestions.map(|(suggestions, selected, at)| {
            suggestion_popover(&id, &state, suggestions, selected, at, self.hint.clone(), &focus)
        });

        let field = Textarea::new((id.clone(), "field"), &input, self.label.clone())
            .bare(true)
            .size(ControlSize::Md)
            .disabled(unavailable)
            .token(move |token, _, _| token_chip(token, font, line))
            .when(self.takes_attachments, |field| field.on_paste(paste(&self.state)));
        let takes_drops = self.takes_attachments && !unavailable;

        let explaining = self.shown.blocked || (self.state.read(cx).explaining && focus.is_focused(window));
        let (button, mut gate) = send_or_stop(
            &id,
            &self.state,
            Sendable {
                turn,
                written: !empty,
                attached: has_attachments,
                blocked: self.send_blocked.clone(),
                explaining,
            },
            self.send,
            stop,
            window,
            cx,
        );

        (div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Form)
            .aria_label(self.label)
            .relative()
            .flex()
            .flex_col()
            .gap(Space::Xs)
            .p(Space::Sm)
            .rounded(radius)
            .bg(surface)
            .border_1()
            .border_color(border)
            .map(|composer| {
                gate.field = Some(focus.clone());
                keyboard(composer, &self.state, working, gate)
            })
            .when(takes_drops, |composer| file_drop(composer, &self.state, cx))
            .children(attached)
            .map(|composer| match self.status {
                ComposerStatus::Unavailable { reason, action } => {
                    composer.child(unavailable_line(&id, reason, action, warning))
                }
                status => composer
                    .children(status_line(&id, status, (warning, muted)))
                    .child(field_area(field, list, self.min_lines, &focus))
                    .child(toolbar(self.attach, self.agent, self.settings, self.usage, button)),
            })
            .child(measure(room))
            .text_color(if unavailable { muted } else { foreground }))
        .refine_style(&style)
    }
}

impl Styled for Composer {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for Composer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Composer")
            .field("id", &self.id)
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

/// The `@` or `/` list in a [`Popover`](crate::Popover) anchored at its trigger in the field: it opens above it,
/// over the conversation, and the field keeps the focus.
fn suggestion_popover(
    id: &ElementId,
    state: &Entity<ComposerState>,
    suggestions: Suggestions,
    selected: Option<usize>,
    at: Option<Hang>,
    hint: Option<SharedString>,
    focus: &FocusHandle,
) -> Div {
    let (state, dismiss, list_id) = (state.clone(), state.clone(), id.clone());
    anchored_list(
        (id.clone(), "suggestions").into(),
        at,
        focus,
        move |_, cx| suggestion_list(&list_id, &state, &suggestions, selected, hint.clone(), cx).into_any_element(),
        move |_, cx| {
            dismiss.update(cx, |state, cx| {
                state.close(cx);
            });
        },
    )
}

/// The field, and the `@` list over it; with `min_lines`, at least that tall, a click anywhere
/// in it writing in the field.
fn field_area(field: Textarea, list: Option<Div>, min_lines: Option<u16>, focus: &FocusHandle) -> Div {
    let focus = focus.clone();
    div()
        .relative()
        .when_some(min_lines, move |area, lines| {
            area.min_h(Typography::Md.lines(lines)).cursor_text().on_mouse_down(
                gpui_kit::MouseButton::Left,
                move |_, window, cx| {
                    window.focus(&focus, cx);
                },
            )
        })
        .child(field)
        .children(list)
}

/// What a paste brings: copied files and images are attached, not written; text is written as
/// always.
fn paste(state: &Entity<ComposerState>) -> impl Fn(&ClipboardItem, &mut Window, &mut App) -> bool + 'static {
    let state = state.clone();
    move |clipboard, _, cx| {
        let attached = attachments_in(clipboard);
        let taken = !attached.is_empty();
        state.update(cx, |_, cx| ComposerState::attach(attached, cx));
        taken
    }
}

/// Files dropped on the composer are attached; while they are dragged over it, its edge shows
/// where they would go.
fn file_drop<E: InteractiveElement>(composer: E, state: &Entity<ComposerState>, cx: &App) -> E {
    let (state, ring) = (state.clone(), cx.theme().ring);
    composer
        .drag_over::<ExternalPaths>(move |style, _, _, _| style.border_color(ring))
        .on_drop(move |paths: &ExternalPaths, _, cx| {
            let files = paths.paths().iter().cloned().map(Attached::File).collect();
            state.update(cx, |_, cx| ComposerState::attach(files, cx));
        })
}

/// The images and files of a paste, in order; none for text.
///
/// Copied files win over their names written as text (macOS, Windows); text wins over a picture
/// of it (Windows puts both for cells or a paragraph copied from an office suite): what Linux and
/// macOS give alone.
fn attachments_in(clipboard: &ClipboardItem) -> Vec<Attached> {
    let entries = clipboard.entries();
    let files: Vec<Attached> = entries
        .iter()
        .filter_map(|entry| match entry {
            ClipboardEntry::ExternalPaths(paths) => Some(paths.paths().iter().cloned().map(Attached::File)),
            _ => None,
        })
        .flatten()
        .collect();
    if !files.is_empty() {
        return files;
    }
    if entries.iter().any(|entry| matches!(entry, ClipboardEntry::String(_))) {
        return Vec::new();
    }
    entries
        .iter()
        .filter_map(|entry| match entry {
            ClipboardEntry::Image(image) => Some(Attached::Image(Arc::new(image.clone()))),
            _ => None,
        })
        .collect()
}

/// Why the agent cannot be written to, and what fixes it: the reason takes the lines it needs in
/// the room the action leaves.
fn unavailable_line(id: &ElementId, reason: SharedString, action: Option<AnyElement>, color: Hsla) -> Div {
    div()
        .flex()
        .items_center()
        .gap(Space::Sm)
        .px(Space::Xs)
        .min_h(ControlSize::Lg.height())
        .child(Icon::new(IconName::CircleAlert).text_color(color).flex_shrink_0())
        .child(Label::new(reason).id((id.clone(), "reason")).flex_1().min_w_0())
        .children(action.map(|action| div().flex_shrink_0().child(action)))
}

/// Why nothing can be sent now: the agent waits for an answer in the conversation.
fn waiting_line(id: &ElementId, text: SharedString, color: Hsla) -> Div {
    div()
        .flex()
        .items_center()
        .gap(Space::Xs)
        .px(Space::Xs)
        .child(Icon::new(IconName::CircleAlert).text_color(color))
        .child(Label::secondary(text).id((id.clone(), "waiting")))
}

/// What the status says above the field: a question waiting, the owner's progress.
fn status_line(id: &ElementId, status: ComposerStatus, (warning, muted): (Hsla, Hsla)) -> Option<Div> {
    match status {
        ComposerStatus::Waiting(text) => Some(waiting_line(id, text, warning)),
        ComposerStatus::Progress { text, .. } => Some(progress_line(id, text, muted)),
        _ => None,
    }
}

/// Under the field: the attach button, the agent and its settings, then the context's usage and
/// send or stop at the end.
fn toolbar(
    attach: Option<AnyElement>,
    agent: Option<AnyElement>,
    settings: Vec<AnyElement>,
    usage: Option<AnyElement>,
    button: AnyElement,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(Space::Xs)
        .children(attach)
        .children(agent)
        .children(settings)
        .child(div().flex_1())
        .children(usage)
        .child(button)
}

/// What its owner does before a message can go: a spinner, and what it does, quietly.
fn progress_line(id: &ElementId, text: SharedString, muted: Hsla) -> Div {
    div()
        .text_color(muted)
        .flex()
        .items_center()
        .gap(Space::Xs)
        .px(Space::Xs)
        .child(Spinner::new((id.clone(), "progress-spinner"), text.clone()).size(ControlSize::Sm))
        .child(Label::secondary(text).id((id.clone(), "progress")))
}

/// An item mentioned in the field: its chip, without interaction (a click places the caret).
pub(super) fn token_chip(token: &InlineTokenContext, font: Pixels, line: Pixels) -> AnyElement {
    let text = token.token().text().clone();
    match token.token().id().parse::<ItemKey>() {
        Ok(key) => ItemChip::new(
            ElementId::Name(format!("token-{}-{}", token.token().id(), token.range().start).into()),
            key,
            text,
        )
        .plain()
        .line(font, line)
        .into_any_element(),
        Err(_) => div().child(text).into_any_element(),
    }
}

/// Where the turn stands, for Send and Enter.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Turn {
    /// A message can go.
    Ready,
    /// A turn runs: stop instead of send.
    Working,
    /// Nothing goes: a question waits, the owner is busy, the agent is unavailable.
    Busy,
}

impl Turn {
    fn of(status: &ComposerStatus) -> Self {
        match status {
            ComposerStatus::Ready => Self::Ready,
            // What the owner does can be stopped, as a turn.
            ComposerStatus::Working | ComposerStatus::Progress { stop: Some(_), .. } => Self::Working,
            _ => Self::Busy,
        }
    }
}

/// Whether Send may send: the turn is ready, something is `written` or `attached`, nothing is
/// blocked; and whether Enter was refused while it was blocked (`explaining`).
struct Sendable {
    turn: Turn,
    written: bool,
    attached: bool,
    blocked: Option<SharedString>,
    explaining: bool,
}

/// Send or stop, with why Send is blocked over it while the keyboard asked (Enter); and what
/// Enter may do.
fn send_or_stop(
    id: &ElementId,
    state: &Entity<ComposerState>,
    sendable: Sendable,
    send: SharedString,
    stop: SharedString,
    window: &mut Window,
    cx: &mut App,
) -> (AnyElement, Gate) {
    let Sendable {
        turn,
        written,
        attached,
        blocked,
        explaining,
    } = sendable;
    let (ready, working) = (turn == Turn::Ready, turn == Turn::Working);
    let blocked = blocked.filter(|_| !working);
    // Enter is the keyboard's Send: refused while blocked, it shows why over the button.
    let escape = window
        .use_keyed_state((id.clone(), "blocked-escape"), cx, |_, _| TipEscape::default())
        .read(cx)
        .clone();
    escape.frame();
    let button = action_button(
        id,
        state,
        working,
        SendButton {
            disabled: !(written || attached) || !ready,
            blocked: blocked.as_ref(),
            attached,
        },
        send,
        stop,
    );
    let button = match blocked.clone() {
        Some(reason) => {
            // Said too, as the Tip draws it: the field has the focus, Send is out of reach.
            let text = if explaining {
                reason.clone()
            } else {
                SharedString::default()
            };
            let said = div()
                .id((id.clone(), "blocked-said"))
                .test_support()
                .test_text(text.clone())
                .absolute()
                .size_0()
                .overflow_hidden()
                .child(LiveRegion::new((id.clone(), "blocked-live"), text));
            let trigger = div().id((id.clone(), "send-blocked")).child(button).child(said);
            Tip::new(ElementId::Name(format!("{id}-blocked").into()), reason, escape.clone())
                .pointer(false)
                .keyboard(explaining)
                .wrap(trigger, window, cx)
                .into_any_element()
        }
        None => button.into_any_element(),
    };
    let on_enter = if !ready {
        OnEnter::Nothing
    } else if blocked.is_some() {
        OnEnter::SayWhy
    } else {
        OnEnter::Send { attached }
    };
    let gate = Gate {
        on_enter,
        escape,
        field: None,
    };
    (button, gate)
}

/// How Send is: disabled, saying why while `blocked`; sending blank text too while something is
/// `attached`.
#[derive(Clone, Copy)]
struct SendButton<'a> {
    disabled: bool,
    blocked: Option<&'a SharedString>,
    attached: bool,
}

/// Send, as `button` says, or stop while the agent works.
fn action_button(
    id: &ElementId,
    state: &Entity<ComposerState>,
    working: bool,
    button: SendButton<'_>,
    send: SharedString,
    stop: SharedString,
) -> Button {
    let SendButton {
        disabled,
        blocked,
        attached,
    } = button;
    let state = state.clone();
    if working {
        Button::icon((id.clone(), "stop"), IconName::Square, stop)
            .variant(ButtonVariant::Secondary)
            .size(ControlSize::Sm)
            .on_click(move |_, _, cx| state.update(cx, |state, cx| state.stop(cx)))
    } else {
        Button::icon((id.clone(), "send"), IconName::ArrowUp, send)
            .variant(ButtonVariant::Primary)
            .size(ControlSize::Sm)
            .disabled(disabled || blocked.is_some())
            .when_some(blocked, |button, reason| button.tooltip(reason.clone()))
            .on_click(move |_, window, cx| state.update(cx, |state, cx| state.submit(attached, window, cx)))
    }
}

/// What Enter in the field does.
#[derive(Clone, Copy)]
enum OnEnter {
    /// Nothing: the status isn't ready.
    Nothing,
    /// Send is blocked: why shows over it.
    SayWhy,
    /// Sends; with blank text too while something is `attached`.
    Send { attached: bool },
}

/// What Enter may do, as the owner said (`on_enter`), and the tooltip saying why Send is
/// blocked, which Escape hides.
struct Gate {
    on_enter: OnEnter,
    escape: TipEscape,
    /// The field's focus: Enter elsewhere in the composer (on a button) is that control's.
    field: Option<FocusHandle>,
}

/// The keys the composer takes before its field: Enter in the field (the list's pick, Send, or
/// why Send is blocked, as `gate` says), the arrows for the list and the history, Escape for why
/// Send is blocked, the list or the running turn.
fn keyboard<E: InteractiveElement>(composer: E, state: &Entity<ComposerState>, working: bool, gate: Gate) -> E {
    let (enter, up, down, escape) = (state.clone(), state.clone(), state.clone(), state.clone());
    let Gate {
        on_enter,
        escape: tip,
        field,
    } = gate;
    let hides = tip.clone();
    composer
        // Enter picks from the list or sends (Shift+Enter starts a line), before the field: not
        // while nothing may be sent, and with blank text while something is attached.
        .capture_action(move |action: &Enter, window, cx| {
            let sends = action.secondary || !action.shift;
            let in_field = field.as_ref().is_some_and(|field| field.is_focused(window));
            if !sends || !in_field {
                return;
            }
            // The list open takes it: Enter picks, whatever the status. Picked here, not on the
            // field's event, so a key that follows sees the list as the pick left it.
            if enter.read(cx).mention.is_some() {
                cx.stop_propagation();
                enter.update(cx, |state, cx| state.pick(None, window, cx));
                return;
            }
            // Else the field has it after: a send gesture, it types no line break, and what is
            // typed next is undone apart from the message.
            match on_enter {
                OnEnter::Nothing => {}
                OnEnter::SayWhy => {
                    tip.reset();
                    enter.update(cx, |state, cx| {
                        state.explaining = true;
                        cx.notify();
                    });
                    window.refresh();
                }
                OnEnter::Send { attached } => enter.update(cx, |state, cx| state.submit(attached, window, cx)),
            }
        })
        // The field passes Enter on once it has it: taken here.
        .on_action(|_: &Enter, _, _| {})
        // The list and the history take the arrows and Escape before the field.
        .capture_action(move |_: &MoveUp, window, cx| {
            let handled = up.update(cx, |state, cx| state.select(-1, cx) || state.recall(window, cx));
            if handled {
                cx.stop_propagation();
            }
        })
        .capture_action(move |_: &MoveDown, _, cx| {
            if down.update(cx, |state, cx| state.select(1, cx)) {
                cx.stop_propagation();
            }
        })
        .capture_action(move |_: &Escape, window, cx| {
            if hides.hides() {
                escape.update(cx, |state, cx| {
                    state.explaining = false;
                    cx.notify();
                });
                cx.stop_propagation();
                window.refresh();
                return;
            }
            let handled = escape.update(cx, |state, cx| {
                state.close(cx)
                    || (working && {
                        state.stop(cx);
                        true
                    })
            });
            if handled {
                cx.stop_propagation();
            }
        })
}

/// The choices of `suggestions` as a [`SuggestionList`]: items with their mark and title,
/// commands with what they do.
fn suggestion_list(
    id: &ElementId,
    state: &Entity<ComposerState>,
    suggestions: &Suggestions,
    selected: Option<usize>,
    hint: Option<SharedString>,
    cx: &mut App,
) -> SuggestionList {
    let muted = cx.theme().muted_foreground;
    let state = state.clone();
    let list = SuggestionList::new((id.clone(), "suggestion-list"))
        .selected(selected)
        .when_some(hint, SuggestionList::hint)
        .on_pick(move |index, window, cx| {
            state.update(cx, |state, cx| state.pick(Some(*index), window, cx));
        });
    match suggestions {
        Suggestions::Items(items) => items
            .iter()
            .fold(list, |list, key| list.suggestion(item_suggestion(key, cx))),
        Suggestions::Commands(commands) => commands.iter().fold(list, |list, command| {
            let detail = match &command.input_hint {
                Some(hint) => format!("{} · {hint}", command.description),
                None => command.description.clone(),
            };
            list.suggestion(
                Suggestion::new(format!("/{}", command.name))
                    .detail(detail)
                    .leading(Icon::new(IconName::SquareSlash).text_color(muted)),
            )
        }),
    }
}

impl Composer {
    /// What is attached to it, on two lines at most, the rest behind "+N more"; none when
    /// nothing is. Its ×'s focus is kept even then, so the last chip removed gives the focus to
    /// the `field`.
    fn attached(&mut self, field: &FocusHandle, window: &mut Window, cx: &mut App) -> Option<impl IntoElement + use<>> {
        let row: ElementId = (self.id.clone(), "attachments").into();
        let chips = std::mem::take(&mut self.attachments);
        let ids: Vec<ElementId> = chips.iter().map(|chip| chip.id().clone()).collect();
        let focus = remove_focus(&row, &ids, field, window, cx);
        let unfolded = self.shown.unfolded;
        // Chips come with their labels: none without the other.
        self.fold_labels.take().filter(|_| !chips.is_empty()).map(|labels| {
            let chips = chips
                .into_iter()
                .zip(focus)
                .map(|(chip, focus)| chip.into_element(focus))
                .collect();
            super::fold::ChipFold::new(row, chips, labels).unfolded(unfolded)
        })
    }
}
