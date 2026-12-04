//! Where the user writes to an agent: several lines, items mentioned inline, what is attached,
//! the agent, send or stop.

use std::ops::Range;
use std::rc::Rc;

use gargouille_model::ItemKey;
use gargouille_model::agent::{Command, ConfigChoice, ConfigChoices, ConfigKind, ConfigOption, ConfigValue};
use gpui_kit::Focusable as _;
use gpui_kit::assets::IconName;
use gpui_kit::base::input::Position;
use gpui_kit::component::input::{
    Enter, Escape, InlineToken, InlineTokenContext, InputEvent, MoveDown, MoveUp, Textarea as KitTextarea,
    TextareaState,
};
use gpui_kit::component::{ActiveTheme as _, Icon};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Div, ElementId, Entity, EventEmitter, FocusHandle, Hsla, Pixels, Point, Role,
    SharedString, Subscription, TestSupportExt as _, Window, div,
};

use super::{ItemMark, ItemRef};
use crate::forms::typeahead::{Trigger, Typeahead};
use crate::live;
use crate::theme::ActiveSurfaces as _;
use crate::tokens::{ControlSize, Radius, Space, Typography, TypographyExt as _};
use crate::{
    Button, ButtonVariant, DropdownMenu, Label, Menu, MenuItem, Popover, PopoverSide, Progress, Suggestion,
    SuggestionList, Toggle,
};

/// The most lines the composer grows to before it scrolls.
const MAX_LINES: usize = 12;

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

/// What a composer asks of its owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComposerEvent {
    /// Send this.
    Send(Prompt),
    /// Stop the running turn.
    Stop,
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
        let (text, tokens) = {
            let input = self.input.read(cx);
            let tokens = input.tokens().iter().map(|span| span.range()).collect::<Vec<_>>();
            (input.value(), tokens)
        };
        let found = live::find_references(&text, self.home.as_ref(), cx);
        // From the end, so the ranges before stay where they are.
        for (range, key) in finished(&text, found, &tokens).into_iter().rev() {
            let token = token(&key, &text[range.clone()]);
            self.input.update(cx, |input, cx| {
                let _ = input.replace_range_with_token(range, token, window, cx);
            });
        }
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
                    let end = u32::try_from(written.len()).unwrap_or_default();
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

/// The token of `key`, written `text`.
fn token(key: &ItemKey, text: &str) -> InlineToken {
    InlineToken::new(key.to_string(), text.to_owned())
}

/// The references of `found` the user has finished typing (a space follows) and that are not
/// already items.
fn finished(text: &str, found: Vec<(Range<usize>, ItemKey)>, tokens: &[Range<usize>]) -> Vec<(Range<usize>, ItemKey)> {
    found
        .into_iter()
        .filter(|(range, _)| text[range.end..].starts_with(char::is_whitespace))
        .filter(|(range, _)| {
            tokens
                .iter()
                .all(|token| token.end <= range.start || range.end <= token.start)
        })
        .collect()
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
    id: ElementId,
    state: Entity<ComposerState>,
    label: SharedString,
    send: SharedString,
    stop: SharedString,
    status: ComposerStatus,
    attachments: Vec<AnyElement>,
    agent: Option<AnyElement>,
    settings: Vec<AnyElement>,
    usage: Option<AnyElement>,
    hint: Option<SharedString>,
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
            id: id.into(),
            state: state.clone(),
            label: label.into(),
            send: send.into(),
            stop: stop.into(),
            status: ComposerStatus::Ready,
            attachments: Vec::new(),
            agent: None,
            settings: Vec::new(),
            usage: None,
            hint: None,
        }
    }

    /// Where the session stands.
    #[must_use]
    pub fn status(mut self, status: ComposerStatus) -> Self {
        self.status = status;
        self
    }

    /// Adds what is attached: a [`ContextChip`](crate::ContextChip) with a remove button (an
    /// image, a file).
    #[must_use]
    pub fn attachment(mut self, attachment: impl IntoElement) -> Self {
        self.attachments.push(attachment.into_any_element());
        self
    }

    /// The agent: a [`DropdownMenu`] of the configured ones.
    #[must_use]
    pub fn agent(mut self, agent: impl IntoElement) -> Self {
        self.agent = Some(agent.into_any_element());
        self
    }

    /// Adds a setting of the session after the agent: a [`ConfigPicker`], in the agent's order.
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

    /// How full the context is, before send: a [`ContextUsage`].
    #[must_use]
    pub fn usage(mut self, usage: impl IntoElement) -> Self {
        self.usage = Some(usage.into_any_element());
        self
    }
}

impl RenderOnce for Composer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let (border, muted, warning, foreground) =
            (theme.input, theme.muted_foreground, theme.warning, theme.foreground);
        let surface = cx.surfaces().inline;
        let radius = Radius::Lg.get(cx);
        let id = self.id.clone();
        let state = self.state.clone();
        let (input, empty, suggestions) = {
            let composer = self.state.read(cx);
            let suggestions = composer.mention.as_ref().map(|mention| {
                // Where the trigger is drawn in the field: the list hangs from it.
                let trigger = mention.typeahead.range.start;
                let input = composer.input.read(cx);
                let at = input
                    .range_to_bounds(&(trigger..trigger + 1))
                    .zip(input.text_bounds())
                    .map(|(trigger, field)| trigger.origin - field.origin);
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
        // Not laid out yet (the text was just set): place the list on the next frame.
        if suggestions.as_ref().is_some_and(|(_, _, at)| at.is_none()) {
            window.refresh();
        }
        let list = suggestions.map(|(suggestions, selected, at)| {
            suggestion_popover(&id, &state, suggestions, selected, at, self.hint.clone(), &focus)
        });

        let field = KitTextarea::new(&input)
            .appearance(false)
            .disabled(unavailable)
            .aria_label(self.label.clone())
            .typography(Typography::Md)
            .token(move |token, _, _| token_chip(token, font, line));

        let button = action_button(
            &id,
            &self.state,
            working,
            empty || waiting || unavailable,
            self.send,
            self.stop,
        );

        div()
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
            .when(!self.attachments.is_empty(), |composer| {
                composer.child(div().flex().flex_wrap().gap(Space::Xs).children(self.attachments))
            })
            .map(|composer| match self.status {
                ComposerStatus::Unavailable { reason, action } => composer.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(Space::Sm)
                        .px(Space::Xs)
                        .min_h(ControlSize::Lg.height())
                        .child(Icon::new(IconName::CircleAlert).text_color(warning))
                        .child(Label::new(reason).id((id.clone(), "reason")).flex_1())
                        .children(action),
                ),
                status => composer
                    .when_some(
                        match status {
                            ComposerStatus::Waiting(text) => Some(text),
                            _ => None,
                        },
                        |composer, text| composer.child(waiting_line(&id, text, warning)),
                    )
                    .child(div().relative().child(field).children(list))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(Space::Xs)
                            .children(self.agent)
                            .children(self.settings)
                            .child(div().flex_1())
                            .children(self.usage)
                            .child(button),
                    ),
            })
            .text_color(if unavailable { muted } else { foreground })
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

/// The `@` or `/` list in a [`Popover`] anchored at its trigger in the field: it opens above it,
/// over the conversation, and the field keeps the focus.
fn suggestion_popover(
    id: &ElementId,
    state: &Entity<ComposerState>,
    suggestions: Suggestions,
    selected: Option<usize>,
    at: Option<Point<Pixels>>,
    hint: Option<SharedString>,
    focus: &FocusHandle,
) -> Div {
    let (state, dismiss, list_id) = (state.clone(), state.clone(), id.clone());
    // A mark of no size at the trigger: the list opens above it, over the conversation.
    let at = at.unwrap_or_default();
    div().absolute().left(at.x).top(at.y).w_0().child(
        Popover::anchored((id.clone(), "suggestions"), move |_, cx| {
            suggestion_list(&list_id, &state, &suggestions, selected, hint.clone(), cx).into_any_element()
        })
        .open(true)
        .side(PopoverSide::Above)
        .keep_focus(focus)
        .on_dismiss(move |_, cx| {
            dismiss.update(cx, |state, cx| {
                state.close(cx);
            });
        }),
    )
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
fn token_chip(token: &InlineTokenContext, font: Pixels, line: Pixels) -> AnyElement {
    let text = token.token().text().clone();
    match token.token().id().parse::<ItemKey>() {
        Ok(key) => ItemRef::new(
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
            .filter_map(|key| live::snapshot(key, cx))
            .fold(list, |list, item| {
                list.suggestion(
                    Suggestion::new(item.reference.clone())
                        .detail(item.title.clone())
                        .label(item.summary())
                        .leading(ItemMark::new(item.item_type, item.state, item.source)),
                )
            }),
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

type ConfigHandler = Rc<dyn Fn(&ConfigValue, &mut Window, &mut App)>;

/// One of a session's config options (model, mode, effort…), in the composer's toolbar: a menu
/// of the agent's values showing the current one, or a toggle for one that is on or off.
#[derive(IntoElement)]
pub struct ConfigPicker {
    id: ElementId,
    option: ConfigOption,
    on_set: ConfigHandler,
}

impl ConfigPicker {
    /// `option`, as the agent offers it; `on_set` sets a value.
    pub fn new(
        id: impl Into<ElementId>,
        option: ConfigOption,
        on_set: impl Fn(&ConfigValue, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            option,
            on_set: Rc::new(on_set),
        }
    }
}

impl RenderOnce for ConfigPicker {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let on_set = self.on_set;
        match self.option.kind {
            ConfigKind::Boolean { current } => Toggle::new(self.id, self.option.name)
                .checked(current)
                .size(ControlSize::Sm)
                .on_click(move |checked, window, cx| on_set(&ConfigValue::Boolean(*checked), window, cx))
                .into_any_element(),
            ConfigKind::Select { current, options } => {
                let all: Vec<&ConfigChoice> = match &options {
                    ConfigChoices::Flat(choices) => choices.iter().collect(),
                    ConfigChoices::Grouped(groups) => groups.iter().flat_map(|group| &group.options).collect(),
                };
                let label = all
                    .iter()
                    .find(|choice| choice.value == current)
                    .map_or_else(|| self.option.name.clone(), |choice| choice.name.clone());
                DropdownMenu::new(
                    Button::new(self.id, label)
                        .variant(ButtonVariant::Ghost)
                        .size(ControlSize::Sm),
                    move |_, _| {
                        let item = |choice: &ConfigChoice| {
                            let on_set = on_set.clone();
                            let value = ConfigValue::Id(choice.value.clone());
                            MenuItem::new(choice.name.clone())
                                .checked(choice.value == current)
                                .on_click(move |_, window, cx| on_set(&value, window, cx))
                        };
                        match &options {
                            ConfigChoices::Flat(choices) => {
                                choices.iter().fold(Menu::new(), |menu, choice| menu.item(item(choice)))
                            }
                            ConfigChoices::Grouped(groups) => groups.iter().fold(Menu::new(), |menu, group| {
                                group
                                    .options
                                    .iter()
                                    .fold(menu.header(group.name.clone()), |menu, choice| menu.item(item(choice)))
                            }),
                        }
                    },
                )
                .into_any_element()
            }
        }
    }
}

impl std::fmt::Debug for ConfigPicker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConfigPicker")
            .field("id", &self.id)
            .field("option", &self.option.id)
            .finish_non_exhaustive()
    }
}

/// How full a session's context is: a small bar and its share, and what the session cost.
#[derive(Debug, IntoElement)]
pub struct ContextUsage {
    id: ElementId,
    used: u64,
    size: u64,
    label: SharedString,
    cost: Option<SharedString>,
    warn_at: u8,
}

impl ContextUsage {
    /// `used` tokens of `size`; `label` says it in words ("62% of the context used").
    pub fn new(id: impl Into<ElementId>, used: u64, size: u64, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            used,
            size,
            label: label.into(),
            cost: None,
            warn_at: WARN_AT,
        }
    }

    /// From which share of the context, in percent, it shows in the warning colour; 80 by
    /// default, 101 never.
    #[must_use]
    pub fn warn_at(mut self, percent: u8) -> Self {
        self.warn_at = percent;
        self
    }

    /// What the session cost so far, written for the user ("$0.42").
    #[must_use]
    pub fn cost(mut self, cost: impl Into<SharedString>) -> Self {
        self.cost = Some(cost.into());
        self
    }
}

/// From which share of the context, in percent, a [`ContextUsage`] warns by default: an agent
/// compacts or stops near the end.
const WARN_AT: u8 = 80;

/// The share of `size` that `used` is, in percent, kept between 0 and 100.
fn share(used: u64, size: u64) -> u8 {
    if size == 0 {
        return 0;
    }
    u8::try_from((used.min(size) * 100) / size).unwrap_or(100)
}

impl RenderOnce for ContextUsage {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let share = share(self.used, self.size);
        let warning = share >= self.warn_at;
        let warning_color = cx.theme().warning;
        let text = match &self.cost {
            Some(cost) => format!("{share}% · {cost}"),
            None => format!("{share}%"),
        };
        div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Status)
            .aria_label(self.label.clone())
            .flex()
            .items_center()
            .gap(Space::Xs)
            .child(
                div().w(Space::Xl).child(
                    Progress::new((self.id.clone(), "bar"), self.label)
                        .value(f32::from(share))
                        .warning(warning),
                ),
            )
            .child(
                Label::secondary(text)
                    .id((self.id, "text"))
                    .when(warning, |text| text.text_color(warning_color)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_share_of_the_context_stays_in_bounds() {
        assert_eq!(share(62, 100), 62);
        assert_eq!(share(150, 100), 100);
        assert_eq!(share(1, 0), 0);
    }

    #[test]
    fn a_reference_is_finished_once_a_space_follows_and_not_an_item_yet() {
        let key: ItemKey = "github:github.com/acme/widget#7".parse().unwrap();
        let text = "see #7 and #7";
        let found = vec![(4..6, key.clone()), (11..13, key.clone())];
        assert_eq!(finished(text, found.clone(), &[]), vec![(4..6, key.clone())]);
        let typed = [4..6, 11..11];
        assert_eq!(finished(text, found, &typed), vec![]);
    }
}
