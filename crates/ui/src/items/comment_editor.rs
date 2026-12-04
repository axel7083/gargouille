//! Where the user writes a comment on an item: Markdown, people mentioned after `@`, items
//! after `#` or `!`, each picked from a list hanging from what was typed.

use gargouille_model::{ItemKey, ItemType};
use gpui_kit::StyleRefinement;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::input::{
    Enter, Escape, InlineToken, InlineTokenContext, InputEvent, MoveDown, MoveUp, TextareaState,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, Div, ElementId, Entity, EventEmitter, FocusHandle, FontWeight, Pixels, Point, Role, SharedString,
    Subscription, TestSupportExt as _, Window, div,
};
use gpui_kit::{Focusable as _, KeyDownEvent};

use super::ItemMark;
use super::composer::{token, token_chip};
use crate::forms::typeahead::{Trigger, Typeahead};
use crate::live;
use crate::theme::ActiveSurfaces as _;
use crate::tokens::{ControlSize, Radius, Space, Typography};
use crate::{Avatar, Button, ButtonVariant, Label, Popover, PopoverSide, Suggestion, SuggestionList, Textarea};

/// The most choices the list offers.
const MAX_SUGGESTIONS: usize = 6;

/// The lines the field shows at first, and grows to before it scrolls.
const LINES: (usize, usize) = (3, 12);

/// The triggers: people, then issues and pull requests, then merge requests.
const TRIGGERS: [Trigger; 3] = [Trigger::word('@'), Trigger::word('#'), Trigger::word('!')];

/// The prefix of a person's token id: what follows is their handle.
const PERSON: &str = "person:";

/// Someone who can be mentioned: their handle (`ada`), their name, their picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    /// What follows the `@`.
    pub handle: SharedString,
    /// Their name.
    pub name: SharedString,
    /// Their picture's URL.
    pub avatar: Option<SharedString>,
}

impl Person {
    /// `handle`, called `name`.
    pub fn new(handle: impl Into<SharedString>, name: impl Into<SharedString>) -> Self {
        Self {
            handle: handle.into(),
            name: name.into(),
            avatar: None,
        }
    }
}

/// What a comment editor asks of its owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommentEditorEvent {
    /// Post this comment: its Markdown, people as `@handle`, items as their reference.
    Submit(String),
}

/// What the list offers.
#[derive(Debug, Clone)]
enum Choices {
    /// People, for an `@`.
    People(Vec<Person>),
    /// Items, for a `#` or a `!`.
    Items(Vec<ItemKey>),
}

impl Choices {
    fn len(&self) -> usize {
        match self {
            Self::People(people) => people.len(),
            Self::Items(items) => items.len(),
        }
    }
}

/// A comment editor's state: its text, the people who can be mentioned, the list open. Its
/// owner subscribes to [`CommentEditorEvent`]s.
pub struct CommentEditorState {
    input: Entity<TextareaState>,
    home: Option<ItemKey>,
    people: Vec<Person>,
    open: Option<(Typeahead, Choices)>,
    _input: Subscription,
}

impl EventEmitter<CommentEditorEvent> for CommentEditorState {}

impl CommentEditorState {
    /// An empty editor, showing `placeholder` ("Leave a comment").
    pub fn new(placeholder: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let placeholder = placeholder.into();
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(LINES.0, LINES.1)
                .autocorrect(true)
                .placeholder(placeholder)
        });
        let subscription = cx.subscribe_in(&input, window, Self::on_input);
        Self {
            input,
            home: None,
            people: Vec::new(),
            open: None,
            _input: subscription,
        }
    }

    /// The item commented on, which bare references (`#12`) are read against.
    #[must_use]
    pub fn home(mut self, home: ItemKey) -> Self {
        self.home = Some(home);
        self
    }

    /// The people `@` offers: the item's participants first.
    #[must_use]
    pub fn people(mut self, people: Vec<Person>) -> Self {
        self.people = people;
        self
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

    /// Whether a list of choices is open.
    #[must_use]
    pub fn is_choosing(&self) -> bool {
        self.open.is_some()
    }

    /// Posts what is written, if anything, and empties the field.
    pub fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value();
        if text.trim().is_empty() {
            return;
        }
        self.open = None;
        self.input.update(cx, |input, cx| input.set_value("", window, cx));
        cx.emit(CommentEditorEvent::Submit(text.to_string()));
        cx.notify();
    }

    fn on_input(
        &mut self,
        _input: &Entity<TextareaState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(event, InputEvent::Change) {
            self.changed(window, cx);
        }
    }

    /// After an edit: references typed in full become items, and a trigger opens the list.
    pub(crate) fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (text, tokens) = {
            let input = self.input.read(cx);
            let tokens = input.tokens().iter().map(|span| span.range()).collect::<Vec<_>>();
            (input.value(), tokens)
        };
        let found = live::find_references(&text, self.home.as_ref(), cx);
        let finished = found
            .into_iter()
            .filter(|(range, _)| text[range.end..].starts_with(char::is_whitespace))
            .filter(|(range, _)| {
                tokens
                    .iter()
                    .all(|token| token.end <= range.start || range.end <= token.start)
            })
            .collect::<Vec<_>>();
        for (range, key) in finished.into_iter().rev() {
            let token = token(&key, &text[range.clone()]);
            self.input.update(cx, |input, cx| {
                let _ = input.replace_range_with_token(range, token, window, cx);
            });
        }
        let (text, cursor) = {
            let input = self.input.read(cx);
            (input.value(), input.cursor())
        };
        self.open = Typeahead::find(&text, cursor, &TRIGGERS).and_then(|(typeahead, query)| {
            let choices = match typeahead.trigger.character {
                '@' => {
                    let query = query.to_lowercase();
                    Choices::People(
                        self.people
                            .iter()
                            .filter(|person| {
                                person.handle.to_lowercase().starts_with(&query)
                                    || person.name.to_lowercase().contains(&query)
                            })
                            .take(MAX_SUGGESTIONS)
                            .cloned()
                            .collect(),
                    )
                }
                trigger => {
                    // `#` names issues and pull requests, `!` merge requests, as the forges do.
                    let kinds: &[ItemType] = if trigger == '!' {
                        &[ItemType::MergeRequest]
                    } else {
                        &[ItemType::Issue, ItemType::PullRequest]
                    };
                    let items = live::suggest(query, cx)
                        .into_iter()
                        .filter(|key| live::snapshot(key, cx).is_some_and(|item| kinds.contains(&item.item_type)))
                        .take(MAX_SUGGESTIONS)
                        .collect();
                    Choices::Items(items)
                }
            };
            (choices.len() > 0).then(|| (typeahead.offering(choices.len()), choices))
        });
        cx.notify();
    }

    /// Puts the chosen choice (`index`, or the selected one) where its trigger is: a person as
    /// `@handle`, an item as itself.
    pub(crate) fn pick(&mut self, index: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((typeahead, choices)) = self.open.take() else {
            return;
        };
        let Some(index) = index.or(typeahead.selected()) else {
            return;
        };
        let range = typeahead.range.clone();
        let token = match &choices {
            Choices::People(people) => people
                .get(index)
                .map(|person| InlineToken::new(format!("{PERSON}{}", person.handle), format!("@{}", person.handle))),
            Choices::Items(items) => items.get(index).map(|key| {
                let reference = live::snapshot(key, cx).map_or_else(|| key.to_string().into(), |item| item.reference);
                token(key, &reference)
            }),
        };
        if let Some(token) = token {
            self.input.update(cx, |input, cx| {
                if input.replace_range_with_token(range, token, window, cx).is_ok() {
                    input.insert(" ", window, cx);
                }
            });
        }
        self.open = None;
        cx.notify();
    }

    /// Moves the list's selection; `false` when no list is open.
    fn select(&mut self, delta: isize, cx: &mut Context<Self>) -> bool {
        let moved = self.open.as_mut().is_some_and(|(typeahead, _)| typeahead.select(delta));
        cx.notify();
        moved
    }

    /// Closes the list; `false` when none was open.
    fn close(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.open.take().is_some();
        cx.notify();
        open
    }
}

impl std::fmt::Debug for CommentEditorState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommentEditorState")
            .field("home", &self.home)
            .field("people", &self.people.len())
            .finish_non_exhaustive()
    }
}

/// Where the user writes a comment: a field that grows with the text, then a hint and the
/// buttons. `@` lists people, `#` issues and pull requests, `!` merge requests, from where they
/// were typed (as the composer's `@`); Enter or a click picks one, Escape closes the list.
/// Ctrl+Enter posts.
///
/// shadcn-svelte's [textarea](https://www.shadcn-svelte.com/docs/components/textarea) with the
/// composer's building blocks: [`Typeahead`], a [`SuggestionList`] in an anchored [`Popover`].
#[derive(IntoElement)]
pub struct CommentEditor {
    style: StyleRefinement,
    id: ElementId,
    state: Entity<CommentEditorState>,
    label: SharedString,
    submit: SharedString,
    hint: Option<SharedString>,
    actions: Vec<gpui_kit::AnyElement>,
}

impl CommentEditor {
    /// The editor of `state`, named `label` ("Comment"), its button saying `submit`.
    pub fn new(
        id: impl Into<ElementId>,
        state: &Entity<CommentEditorState>,
        label: impl Into<SharedString>,
        submit: impl Into<SharedString>,
    ) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            state: state.clone(),
            label: label.into(),
            submit: submit.into(),
            hint: None,
            actions: Vec::new(),
        }
    }

    /// How to use it, under the field: "Markdown · @ people · # items · Ctrl+Enter to post".
    #[must_use]
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// Adds a button before the submit one: ask the agent for a draft, close with a comment;
    /// repeat for several.
    #[must_use]
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
}

impl RenderOnce for CommentEditor {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let id = self.id.clone();
        let (input, empty, open) = {
            let editor = self.state.read(cx);
            let open = editor.open.as_ref().map(|(typeahead, choices)| {
                let trigger = typeahead.range.start;
                let input = editor.input.read(cx);
                let at = input
                    .range_to_bounds(&(trigger..trigger + 1))
                    .zip(input.text_bounds())
                    .map(|(trigger, field)| trigger.origin - field.origin);
                (choices.clone(), typeahead.selected(), at)
            });
            (editor.input.clone(), editor.is_empty(cx), open)
        };
        let font = Typography::Md.size().to_pixels(window.rem_size());
        let line = Typography::Md.line_height().to_pixels(window.rem_size());
        let focus = input.read(cx).focus_handle(cx);
        if input.read(cx).text_bounds().is_none() && open.as_ref().is_some_and(|(_, _, at)| at.is_none()) {
            window.refresh();
        }
        let list = open.map(|(choices, selected, at)| popover(&id, &self.state, choices, selected, at, &focus));
        let surface = cx.surfaces().inline;
        let field = Textarea::new((id.clone(), "field"), &input, self.label.clone())
            .size(ControlSize::Md)
            .token(move |token, _, cx| person_or_item(token, font, line, surface, cx));
        let submit = {
            let state = self.state.clone();
            Button::new((id.clone(), "submit"), self.submit)
                .variant(ButtonVariant::Primary)
                .size(ControlSize::Sm)
                .disabled(empty)
                .on_click(move |_, window, cx| state.update(cx, |state, cx| state.submit(window, cx)))
        };
        let (up, down, escape, enter, post) = (
            self.state.clone(),
            self.state.clone(),
            self.state.clone(),
            self.state.clone(),
            self.state.clone(),
        );
        (div()
            .id(id.clone())
            .test_support()
            .role(Role::Form)
            .aria_label(self.label)
            .flex()
            .flex_col()
            .gap(Space::Sm)
            // The list takes the arrows, Enter and Escape before the field.
            .capture_action(move |_: &MoveUp, _, cx| {
                if up.update(cx, |state, cx| state.select(-1, cx)) {
                    cx.stop_propagation();
                }
            })
            .capture_action(move |_: &MoveDown, _, cx| {
                if down.update(cx, |state, cx| state.select(1, cx)) {
                    cx.stop_propagation();
                }
            })
            .capture_action(move |_: &Escape, _, cx| {
                if escape.update(cx, |state, cx| state.close(cx)) {
                    cx.stop_propagation();
                }
            })
            .capture_key_down(move |event: &KeyDownEvent, window, cx| {
                let keystroke = &event.keystroke;
                if keystroke.key != "enter" {
                    return;
                }
                if keystroke.modifiers.secondary(cx) {
                    cx.stop_propagation();
                    post.update(cx, |state, cx| state.submit(window, cx));
                }
            })
            // Enter picks the selected choice while the list is open, and starts a line otherwise.
            .capture_action(move |_: &Enter, window, cx| {
                if enter.read(cx).is_choosing() {
                    cx.stop_propagation();
                    enter.update(cx, |state, cx| state.pick(None, window, cx));
                }
            })
            .child(div().relative().child(field).children(list))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(Space::Sm)
                    .children(
                        self.hint
                            .map(|hint| Label::secondary(hint).id((id.clone(), "hint")).truncate()),
                    )
                    .child(div().flex_1())
                    .children(self.actions)
                    .child(submit),
            ))
        .refine_style(&style)
    }
}

impl Styled for CommentEditor {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for CommentEditor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommentEditor")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// A token of the field: a person as `@handle` on the inline surface, an item as its chip.
fn person_or_item(
    token: &InlineTokenContext,
    font: Pixels,
    line: Pixels,
    surface: gpui_kit::Hsla,
    cx: &App,
) -> gpui_kit::AnyElement {
    if token.token().id().starts_with(PERSON) {
        div()
            .px(Space::Xxs)
            .rounded(Radius::Sm.get(cx))
            .bg(surface)
            .text_size(font)
            .line_height(line)
            .font_weight(FontWeight::MEDIUM)
            .child(token.token().text().clone())
            .into_any_element()
    } else {
        token_chip(token, font, line)
    }
}

/// The list of `choices` in a [`Popover`] anchored at the trigger in the field, the field keeping
/// the focus.
fn popover(
    id: &ElementId,
    state: &Entity<CommentEditorState>,
    choices: Choices,
    selected: Option<usize>,
    at: Option<Point<Pixels>>,
    focus: &FocusHandle,
) -> Div {
    let (pick, dismiss, list_id) = (state.clone(), state.clone(), id.clone());
    let at = at.unwrap_or_default();
    div().absolute().left(at.x).top(at.y).w_0().child(
        Popover::anchored((id.clone(), "choices"), move |_, cx| {
            let pick = pick.clone();
            let list = SuggestionList::new((list_id.clone(), "choice-list"))
                .selected(selected)
                .on_pick(move |index, window, cx| {
                    pick.update(cx, |state, cx| state.pick(Some(*index), window, cx));
                });
            match &choices {
                Choices::People(people) => people.iter().fold(list, |list, person| {
                    let avatar = Avatar::new(
                        (list_id.clone(), SharedString::from(format!("avatar-{}", person.handle))),
                        person.name.clone(),
                    )
                    .size(ControlSize::Sm);
                    let avatar = match &person.avatar {
                        Some(src) => avatar.src(src.clone()),
                        None => avatar,
                    };
                    list.suggestion(
                        Suggestion::new(format!("@{}", person.handle))
                            .detail(person.name.clone())
                            .leading(avatar),
                    )
                }),
                Choices::Items(items) => {
                    items
                        .iter()
                        .filter_map(|key| live::snapshot(key, cx))
                        .fold(list, |list, item| {
                            list.suggestion(
                                Suggestion::new(item.reference.clone())
                                    .detail(item.title.clone())
                                    .label(item.summary())
                                    .leading(ItemMark::new(item.item_type, item.state, item.source)),
                            )
                        })
                }
            }
            .into_any_element()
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
