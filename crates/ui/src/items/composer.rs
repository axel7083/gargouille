//! Where the user writes to an agent: several lines, items mentioned inline, what is attached,
//! the agent, send or stop.

use std::path::PathBuf;
use std::sync::Arc;

use gargouille_model::ItemKey;
use gargouille_model::agent::Command;
use gpui_kit::Focusable as _;
use gpui_kit::StyleRefinement;
use gpui_kit::assets::IconName;
use gpui_kit::base::input::Position;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::input::{Enter, Escape, InlineTokenContext, InputEvent, MoveDown, MoveUp, TextareaState};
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
use crate::theme::ActiveSurfaces as _;
use crate::tokens::{ControlSize, Radius, Space, Typography};
use crate::{Button, ButtonVariant, Label, Suggestion, SuggestionList, Textarea};

/// The most lines the composer grows to before it scrolls.
const MAX_LINES: usize = 12;

/// How many messages sent Up can write again: the last one today, more later.
const HISTORY: usize = 50;

/// The most items the `@` list offers.
const MAX_SUGGESTIONS: usize = 6;

/// What the user sends: the text, items written inline as their reference, and the items it
/// mentions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompt {
    /// The text.
    pub text: String,
    /// The items mentioned, in order.
    pub items: Vec<ItemKey>,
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
    /// Send this.
    Send(Prompt),
    /// Stop the running turn.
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
    home: Option<ItemKey>,
    mention: Option<Mention>,
    commands: Vec<Command>,
    sent: Vec<SharedString>,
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
            _input: subscription,
        }
    }

    /// The item the conversation is about, which bare references (`#12`) are read against.
    #[must_use]
    pub fn home(mut self, home: ItemKey) -> Self {
        self.home = Some(home);
        self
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

    /// Sends what is written, if anything, and empties the field.
    pub fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (text, items) = {
            let input = self.input.read(cx);
            let items = input
                .tokens()
                .iter()
                .filter_map(|span| span.token().id().parse().ok())
                .collect::<Vec<ItemKey>>();
            (input.value(), items)
        };
        if text.trim().is_empty() {
            return;
        }
        self.sent.push(text.clone());
        if self.sent.len() > HISTORY {
            self.sent.remove(0);
        }
        self.mention = None;
        self.input.update(cx, |input, cx| input.set_value("", window, cx));
        cx.emit(ComposerEvent::Send(Prompt {
            text: text.to_string(),
            items,
        }));
        cx.notify();
    }

    /// Asks to stop the running turn.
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
        match event {
            InputEvent::Change => self.changed(window, cx),
            InputEvent::PressEnter { shift: false, .. } => {
                if self.mention.is_some() {
                    self.pick(None, window, cx);
                } else {
                    self.send(window, cx);
                }
            }
            _ => {}
        }
    }

    /// After an edit: references typed in full become items, and an `@` opens the list.
    pub(crate) fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        tokenize_references(&self.input, self.home.as_ref(), window, cx);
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
        self.input.update(cx, |input, cx| input.set_value(last, window, cx));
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

/// Where the agent's session stands, as the composer shows it.
pub enum ComposerStatus {
    /// Waiting for a message.
    Ready,
    /// A turn runs: send becomes stop.
    Working,
    /// The agent waits for an answer in the conversation (a confirmation, a question): this
    /// says so, and nothing is sent before it is answered.
    Waiting(SharedString),
    /// The agent cannot be written to: why, and what fixes it (sign in, open settings).
    Unavailable {
        /// Why.
        reason: SharedString,
        /// What fixes it: a [`Button`].
        action: Option<AnyElement>,
    },
}

impl std::fmt::Debug for ComposerStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ready => f.write_str("Ready"),
            Self::Working => f.write_str("Working"),
            Self::Waiting(text) => f.debug_tuple("Waiting").field(text).finish(),
            Self::Unavailable { reason, .. } => f
                .debug_struct("Unavailable")
                .field("reason", reason)
                .finish_non_exhaustive(),
        }
    }
}

/// Where the user writes to the agent: several lines that grow (Enter sends, Shift+Enter starts a
/// line), items mentioned inline (`@` lists them; a reference typed in full becomes one), what is
/// attached, the agent, and send, or stop while the agent works. Up writes the last message
/// again; Escape closes the list, or stops the turn.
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
    unfolded: bool,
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
            unfolded: false,
        }
    }

    /// Shows all it has attached, as its "+N more" does: for a story.
    #[must_use]
    #[cfg(feature = "stories")]
    pub(crate) fn unfolded(mut self) -> Self {
        self.unfolded = true;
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
        let waiting = matches!(self.status, ComposerStatus::Waiting(_));
        let working = matches!(self.status, ComposerStatus::Working);

        let focus = input.read(cx).focus_handle(cx);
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
            .token(move |token, _, _| token_chip(token, font, line));
        let field = if self.takes_attachments {
            field.on_paste(paste(&self.state))
        } else {
            field
        };
        let takes_drops = self.takes_attachments && !unavailable;

        let button = action_button(
            &id,
            &self.state,
            working,
            empty || waiting || unavailable,
            self.send,
            self.stop,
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
            .map(|composer| keyboard(composer, &self.state, working))
            .when(takes_drops, |composer| file_drop(composer, &self.state, cx))
            .children(attached)
            .map(|composer| match self.status {
                ComposerStatus::Unavailable { reason, action } => {
                    composer.child(unavailable_line(&id, reason, action, warning))
                }
                status => composer
                    .when_some(
                        match status {
                            ComposerStatus::Waiting(text) => Some(text),
                            _ => None,
                        },
                        |composer, text| composer.child(waiting_line(&id, text, warning)),
                    )
                    .child(field_area(field, list, self.min_lines, &focus))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(Space::Xs)
                            .children(self.attach)
                            .children(self.agent)
                            .children(self.settings)
                            .child(div().flex_1())
                            .children(self.usage)
                            .child(button),
                    ),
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

/// Why the agent cannot be written to, and what fixes it.
fn unavailable_line(id: &ElementId, reason: SharedString, action: Option<AnyElement>, color: Hsla) -> Div {
    div()
        .flex()
        .items_center()
        .gap(Space::Sm)
        .px(Space::Xs)
        .min_h(ControlSize::Lg.height())
        .child(Icon::new(IconName::CircleAlert).text_color(color))
        .child(Label::new(reason).id((id.clone(), "reason")).flex_1())
        .children(action)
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

/// Send, or stop while the agent works.
fn action_button(
    id: &ElementId,
    state: &Entity<ComposerState>,
    working: bool,
    disabled: bool,
    send: SharedString,
    stop: SharedString,
) -> Button {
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
            .disabled(disabled)
            .on_click(move |_, window, cx| state.update(cx, |state, cx| state.send(window, cx)))
    }
}

/// The keys the composer takes before its field: Enter once the field has sent, the arrows for
/// the list and the history, Escape for the list or the running turn.
fn keyboard<E: InteractiveElement>(composer: E, state: &Entity<ComposerState>, working: bool) -> E {
    let (up, down, escape) = (state.clone(), state.clone(), state.clone());
    composer
        // The field sends on Enter and passes the key on: taken here, it types no line break.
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
        .capture_action(move |_: &Escape, _, cx| {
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
        let unfolded = self.unfolded;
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
