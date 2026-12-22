//! Where the user writes a comment on an item: Markdown, people mentioned after `@`, items
//! after `#` or `!`, each picked from a list hanging from what was typed.

use gargouille_model::{Container, ItemKey, ItemType};
use gpui_kit::StyleRefinement;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::input::{
    Enter, Escape, InlineToken, InlineTokenContext, InputEvent, MoveDown, MoveUp, TextareaState,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, Div, ElementId, Entity, EventEmitter, FocusHandle, FontWeight, Pixels, Role, SharedString,
    Subscription, TestSupportExt as _, Window, div,
};
use gpui_kit::{Focusable as _, KeyDownEvent};

use super::composer::token_chip;
use super::field_suggestions::{
    Hang, anchored_list, item_suggestion, measure, room, token, tokenize_references, trigger_at,
};
use crate::forms::typeahead::{Trigger, Typeahead};
use crate::live;
use crate::theme::ActiveSurfaces as _;
use crate::tokens::{ControlSize, Radius, Space, Typography};
use crate::{Avatar, Button, ButtonVariant, Label, Suggestion, SuggestionList, Textarea};

/// The most known people, or items, the list offers.
const MAX_SUGGESTIONS: usize = 6;

/// The most people the list offers, the known ones and those found together.
const MAX_PEOPLE: usize = 2 * MAX_SUGGESTIONS;

/// The lines the field shows at first, and grows to before it scrolls.
const LINES: (usize, usize) = (3, 12);

/// The triggers: people, then items (issues, pull requests, Jira tickets), then merge requests.
const TRIGGERS: [Trigger; 3] = [Trigger::word('@'), Trigger::word('#'), Trigger::word('!')];

/// The prefix of a person's token id: what follows is their mention.
const PERSON: &str = "person:";

/// Someone who can be mentioned: their name, their handle when they have one anyone reads, what
/// a comment writes to mention them, their picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    /// Their handle (`ada`), shown after an `@`; none when the source has only an id no one
    /// reads (an account id).
    pub handle: Option<SharedString>,
    /// Their name.
    pub name: SharedString,
    /// What a comment writes to mention them, as their source reads it once posted: `@ada`, or
    /// a mention by name or account id in the source's own markup (`[~ada]`). It tells people
    /// apart: two with the same mention are one.
    pub mention: SharedString,
    /// Their picture, a file on this computer: see [`Avatar::src`].
    pub avatar: Option<std::sync::Arc<std::path::Path>>,
}

impl Person {
    /// `handle`, called `name`, mentioned as `@handle`.
    pub fn new(handle: impl Into<SharedString>, name: impl Into<SharedString>) -> Self {
        let handle = handle.into();
        Self {
            mention: format!("@{handle}").into(),
            handle: Some(handle),
            name: name.into(),
            avatar: None,
        }
    }

    /// `name`, mentioned as `mention`, without a handle anyone reads: shown by their name.
    pub fn named(name: impl Into<SharedString>, mention: impl Into<SharedString>) -> Self {
        Self {
            handle: None,
            name: name.into(),
            mention: mention.into(),
            avatar: None,
        }
    }

    /// Mentioned as `mention` (`[~ada]`) rather than `@handle`.
    #[must_use]
    pub fn mention(mut self, mention: impl Into<SharedString>) -> Self {
        self.mention = mention.into();
        self
    }

    /// How a list or the field shows them: `@handle`, else their name.
    fn shown(&self) -> SharedString {
        self.handle
            .as_ref()
            .map_or_else(|| self.name.clone(), |handle| format!("@{handle}").into())
    }

    /// Whether `query` (lower case) finds them: their handle starts with it, or their name holds it.
    fn matches(&self, query: &str) -> bool {
        self.handle
            .as_ref()
            .is_some_and(|handle| handle.to_lowercase().starts_with(query))
            || self.name.to_lowercase().contains(query)
    }
}

/// What a comment editor tells its owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommentEditorEvent {
    /// Post this comment: its Markdown, people as their mention, items as their reference.
    Submit(String),
    /// What is typed after an `@`, each time it changes, on every key (empty right after the
    /// `@`): the owner can look for people. It says it looks at once, in its handler
    /// ([`CommentEditorState::searching`]), so the searching row never drops out between keys;
    /// it paces its own requests (a debounce), then gives what it found
    /// ([`CommentEditorState::found`]). `None` once there is no `@` to look for anymore: the `@`
    /// picked, its list closed (Escape, a click away), the field left, or the caret out of it.
    Mention(Option<String>),
}

/// What the list offers.
#[derive(Debug, Clone)]
enum Choices {
    /// People, for an `@`; while more are looked for, what the searching row says.
    People(Vec<Person>, Option<SharedString>),
    /// Items, for a `#` or a `!`.
    Items(Vec<ItemKey>),
}

impl Choices {
    fn len(&self) -> usize {
        match self {
            Self::People(people, _) => people.len(),
            Self::Items(items) => items.len(),
        }
    }

    /// Whether the list has something to show: a choice, or the searching row.
    fn shows(&self) -> bool {
        self.len() > 0 || matches!(self, Self::People(_, Some(_)))
    }
}

/// The `@` being typed, as told to the owner, and what the owner found for it.
#[derive(Debug, Clone, Default)]
struct Mention {
    /// Where the `@` is in the text.
    at: usize,
    /// What follows the `@`.
    query: String,
    /// What the searching row says, while the owner looks.
    searching: Option<SharedString>,
    /// The people the owner found, under the known ones.
    found: Vec<Person>,
}

/// A comment editor's state: its text, the people who can be mentioned, the list open. Its
/// owner subscribes to [`CommentEditorEvent`]s.
pub struct CommentEditorState {
    input: Entity<TextareaState>,
    home: Option<Container>,
    people: Vec<Person>,
    open: Option<(Typeahead, Choices)>,
    /// The `@` being typed, once told to the owner.
    mention: Option<Mention>,
    /// Where the caret was when the list was last offered: a move of it alone offers again.
    cursor: usize,
    /// Whether the user closed the list (Escape, a click away) since the last edit: new people
    /// do not open it again.
    dismissed: bool,
    _input: [Subscription; 3],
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
        let events = cx.subscribe_in(&input, window, Self::on_input);
        // The input tells no move of its caret but by redrawing: one that leaves the `@` (or comes
        // back to its end) offers again.
        let caret = cx.observe(&input, |editor, input, cx| {
            if input.read(cx).cursor() != editor.cursor && !editor.dismissed {
                editor.offer(cx);
            }
        });
        // Leaving the field ends the `@`, as a click away does.
        let focus = input.read(cx).focus_handle(cx);
        let left = cx.on_focus_out(&focus, window, |editor, _, _, cx| {
            editor.close(cx);
        });
        Self {
            input,
            home: None,
            people: Vec::new(),
            open: None,
            mention: None,
            cursor: 0,
            dismissed: false,
            _input: [events, caret, left],
        }
    }

    /// Where bare references (`#12`) are read: the repository of the item commented on (its key
    /// says it).
    #[must_use]
    pub fn home(mut self, home: impl Into<Container>) -> Self {
        self.home = Some(home.into());
        self
    }

    /// The people `@` offers at once, before any is looked for: the item's participants first.
    #[must_use]
    pub fn people(mut self, people: Vec<Person>) -> Self {
        self.people = people;
        self
    }

    /// Changes the people `@` offers at once (the item's participants arrive after the editor is
    /// made): what is written stays, and the `@` being typed offers the new people at once,
    /// unless the user closed its list. The person selected stays selected.
    pub fn set_people(&mut self, people: Vec<Person>, cx: &mut Context<Self>) {
        self.people = people;
        self.offer_again(cx);
    }

    /// The owner looks for people for `query`, what follows the `@` being typed: the list shows
    /// a row saying `text` ("Searching…") under the people it has, and opens for it if it had
    /// none. Ignored when `query` is no longer what follows the `@`. Called at once on each
    /// [`CommentEditorEvent::Mention`], before the owner paces its request.
    pub fn searching(&mut self, query: &str, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        if let Some(mention) = self.mention.as_mut().filter(|mention| mention.query == query) {
            mention.searching = Some(text.into());
            self.offer_again(cx);
        }
    }

    /// The people found for `query`: under the known people (those already there shown once),
    /// the searching row gone, the person selected still selected. Ignored when `query` is no
    /// longer what follows the `@`, so late results never replace those of what is typed now.
    pub fn found(&mut self, query: &str, people: Vec<Person>, cx: &mut Context<Self>) {
        if let Some(mention) = self.mention.as_mut().filter(|mention| mention.query == query) {
            mention.searching = None;
            mention.found = people;
            self.offer_again(cx);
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
        self.tell(None, cx);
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
        tokenize_references(&self.input, self.home.as_ref(), false, window, cx);
        self.dismissed = false;
        self.offer(cx);
    }

    /// Offers the `@` being typed again, with the people it has now, unless the user closed its
    /// list or items are offered.
    fn offer_again(&mut self, cx: &mut Context<Self>) {
        let items_open = matches!(self.open, Some((_, Choices::Items(_))));
        if !items_open && !self.dismissed {
            self.offer(cx);
        }
    }

    /// Tells the owner what follows the `@` at `at` now (`None`: no `@`), when it changed. While
    /// the text after the same `@` only grows, the people found for it that still match stay
    /// until the owner's answer for the new text; otherwise what was found is forgotten.
    fn tell(&mut self, mention: Option<(usize, &str)>, cx: &mut Context<Self>) {
        let was = self.mention.take();
        if let Some((at, query)) = mention
            && let Some(was) = was.as_ref().filter(|was| was.at == at && was.query == query)
        {
            self.mention = Some(was.clone());
            return;
        }
        if was.is_none() && mention.is_none() {
            return;
        }
        self.mention = mention.map(|(at, query)| {
            let lower = query.to_lowercase();
            let found = was
                .filter(|was| was.at == at && query.starts_with(&was.query))
                .map_or_else(Vec::new, |was| {
                    was.found.into_iter().filter(|person| person.matches(&lower)).collect()
                });
            Mention {
                at,
                query: query.to_owned(),
                searching: None,
                found,
            }
        });
        cx.emit(CommentEditorEvent::Mention(mention.map(|(_, query)| query.to_owned())));
    }

    /// Opens the list of the trigger before the cursor, if any, with what it offers now; closes
    /// it otherwise. A person selected stays selected while the `@` is the same.
    fn offer(&mut self, cx: &mut Context<Self>) {
        let (text, cursor) = {
            let input = self.input.read(cx);
            (input.value(), input.cursor())
        };
        self.cursor = cursor;
        let found = Typeahead::find(&text, cursor, &TRIGGERS);
        self.tell(
            found
                .as_ref()
                .filter(|(typeahead, _)| typeahead.trigger.character == '@')
                .map(|(typeahead, query)| (typeahead.range.start, *query)),
            cx,
        );
        // The person selected, while the same `@` stays open.
        let selected = match (&self.open, &found) {
            (Some((was, Choices::People(people, _))), Some((now, _))) if was.range.start == now.range.start => was
                .selected()
                .and_then(|index| people.get(index))
                .map(|person| person.mention.clone()),
            _ => None,
        };
        self.open = found.and_then(|(typeahead, query)| {
            let choices = match typeahead.trigger.character {
                '@' => self.people_for(query),
                trigger => {
                    // `!` names merge requests, as GitLab does; `#` every other item: issues, pull
                    // requests, Jira tickets.
                    let merge_request = trigger == '!';
                    let items = live::suggest(query, cx)
                        .into_iter()
                        .filter(|key| {
                            live::snapshot(key, cx)
                                .is_some_and(|item| (item.item_type == ItemType::MergeRequest) == merge_request)
                        })
                        .take(MAX_SUGGESTIONS)
                        .collect();
                    Choices::Items(items)
                }
            };
            let index = match (&choices, selected) {
                (Choices::People(people, _), Some(mention)) => {
                    people.iter().position(|person| person.mention == mention)
                }
                _ => None,
            };
            let typeahead = typeahead.offering(choices.len()).selecting(index.unwrap_or_default());
            choices.shows().then_some((typeahead, choices))
        });
        cx.notify();
    }

    /// The people an `@` followed by `query` offers: the known ones it finds, then those the
    /// owner found for it, each once; and the searching row while the owner looks.
    fn people_for(&self, query: &str) -> Choices {
        let lower = query.to_lowercase();
        let known = self
            .people
            .iter()
            .filter(|person| person.matches(&lower))
            .take(MAX_SUGGESTIONS);
        let (found, searching) = self
            .mention
            .as_ref()
            .filter(|mention| mention.query == query)
            .map_or((&[][..], None), |mention| {
                (&mention.found[..], mention.searching.clone())
            });
        let mut people: Vec<Person> = Vec::new();
        for person in known.chain(found) {
            if people.len() == MAX_PEOPLE {
                break;
            }
            if !people.iter().any(|offered| offered.mention == person.mention) {
                people.push(person.clone());
            }
        }
        Choices::People(people, searching)
    }

    /// Puts the chosen choice (`index`, or the selected one) where its trigger is: a person as
    /// their mention, an item as itself. Nothing without a choice.
    pub(crate) fn pick(&mut self, index: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((typeahead, choices)) = self.open.as_ref() else {
            return;
        };
        let Some(index) = index.or(typeahead.selected()) else {
            return;
        };
        let range = typeahead.range.clone();
        let token = match choices {
            Choices::People(people, _) => people.get(index).map(|person| {
                InlineToken::new(format!("{PERSON}{}", person.mention), person.mention.clone())
                    .with_label(format!("@{}", person.handle.as_ref().unwrap_or(&person.name)))
            }),
            Choices::Items(items) => items.get(index).map(|key| {
                let reference = live::snapshot(key, cx).map_or_else(|| key.to_string().into(), |item| item.reference);
                token(key, &reference)
            }),
        };
        self.open = None;
        if let Some(token) = token {
            self.input.update(cx, |input, cx| {
                if input.replace_range_with_token(range, token, window, cx).is_ok() {
                    input.insert(" ", window, cx);
                }
            });
        }
        cx.notify();
    }

    /// Moves the list's selection; `false` when no list is open.
    fn select(&mut self, delta: isize, cx: &mut Context<Self>) -> bool {
        let moved = self.open.as_mut().is_some_and(|(typeahead, _)| typeahead.select(delta));
        cx.notify();
        moved
    }

    /// Closes the list, and ends the `@` being typed; `false` when no list was open.
    fn close(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.open.take().is_some();
        self.dismissed |= open || self.mention.is_some();
        self.tell(None, cx);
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
/// buttons. `@` lists people, `#` items (issues, pull requests, Jira tickets), `!` merge requests, from where they
/// were typed (as the composer's `@`); Enter or a click picks one, Escape closes the list.
/// Ctrl+Enter posts.
///
/// shadcn-svelte's [textarea](https://www.shadcn-svelte.com/docs/components/textarea) with the
/// composer's building blocks: [`Typeahead`], a [`SuggestionList`] in an anchored [`Popover`](crate::Popover).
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
        let room = room(&id, window, cx);
        let (input, empty, open) = {
            let editor = self.state.read(cx);
            let open = editor.open.as_ref().map(|(typeahead, choices)| {
                let at = trigger_at(editor.input.read(cx), typeahead, &room, window);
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
                if crate::keyboard::sends(event, cx) {
                    cx.stop_propagation();
                    post.update(cx, |state, cx| state.submit(window, cx));
                }
            })
            // Enter picks the selected choice while the list is open (nothing while it only
            // searches), and starts a line otherwise.
            .capture_action(move |_: &Enter, window, cx| {
                if enter.read(cx).is_choosing() {
                    cx.stop_propagation();
                    enter.update(cx, |state, cx| state.pick(None, window, cx));
                }
            })
            .child(div().relative().child(field).children(list).child(measure(room)))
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

/// A token of the field: a person as `@handle` (or `@name`) on the inline surface, whatever
/// their mention, an item as its chip.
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
            .child(token.token().label().clone())
            .into_any_element()
    } else {
        token_chip(token, font, line)
    }
}

/// The list of `choices` in a [`Popover`](crate::Popover) anchored at the trigger in the field, the field keeping
/// the focus.
fn popover(
    id: &ElementId,
    state: &Entity<CommentEditorState>,
    choices: Choices,
    selected: Option<usize>,
    at: Option<Hang>,
    focus: &FocusHandle,
) -> Div {
    let (pick, dismiss, list_id) = (state.clone(), state.clone(), id.clone());
    anchored_list(
        (id.clone(), "choices").into(),
        at,
        focus,
        move |_, cx| {
            let pick = pick.clone();
            let list = SuggestionList::new((list_id.clone(), "choice-list"))
                .selected(selected)
                .on_pick(move |index, window, cx| {
                    pick.update(cx, |state, cx| state.pick(Some(*index), window, cx));
                });
            match &choices {
                Choices::People(people, searching) => people
                    .iter()
                    .enumerate()
                    .fold(list, |list, (index, person)| {
                        let avatar = Avatar::new(
                            (list_id.clone(), SharedString::from(format!("avatar-{index}"))),
                            person.name.clone(),
                        )
                        .size(ControlSize::Sm);
                        let avatar = match &person.avatar {
                            Some(src) => avatar.src(src.clone()),
                            None => avatar,
                        };
                        // `@handle` and their name, or their name alone.
                        let suggestion = Suggestion::new(person.shown()).leading(avatar);
                        list.suggestion(match person.handle {
                            Some(_) => suggestion.detail(person.name.clone()),
                            None => suggestion,
                        })
                    })
                    .when_some(searching.clone(), SuggestionList::waiting),
                Choices::Items(items) => items
                    .iter()
                    .fold(list, |list, key| list.suggestion(item_suggestion(key, cx))),
            }
            .into_any_element()
        },
        move |_, cx| {
            dismiss.update(cx, |state, cx| {
                state.close(cx);
            });
        },
    )
}
