use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::component::input::InputState;
use gpui_kit::component::{ActiveTheme as _, StyledExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, ElementId, Entity, EntityId, Role, SharedString, TestSupportExt as _, Window, div};

use super::key_value::Focus;
use super::parts::{add_button, add_focus, row_id, tool};
use crate::tokens::{ControlSize, Space, Typography, TypographyExt as _, Width};
use crate::{IconName, Input, Label};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type RowHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;
type MoveHandler = Rc<dyn Fn(usize, usize, &mut Window, &mut App)>;

/// One argument of an [`ArgumentList`], in an [`InputState`] its owner keeps: its identity, so
/// its parts keep their ids, and their focus, as it moves.
#[derive(Debug)]
pub struct ArgumentRow {
    state: Entity<InputState>,
    note: Option<SharedString>,
    removable: bool,
}

impl ArgumentRow {
    /// An argument editing `state`.
    #[must_use]
    pub fn new(state: &Entity<InputState>) -> Self {
        Self {
            state: state.clone(),
            note: None,
            removable: true,
        }
    }

    /// The key in the ids of its parts (`{list}-{key}-{part}`): its state's entity.
    #[must_use]
    pub fn key(&self) -> EntityId {
        self.state.entity_id()
    }

    /// A quiet word beside it: where it comes from, what it does ("Built in").
    #[must_use]
    pub fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.note = Some(note.into());
        self
    }

    /// Whether the list's remove ([`ArgumentList::on_remove`]) is offered: by default.
    #[must_use]
    pub fn removable(mut self, removable: bool) -> Self {
        self.removable = removable;
        self
    }
}

/// Words given in order, edited: a command's arguments.
///
/// One field per argument, numbered; beside each, move up, move down and remove, then its note;
/// an add under them, then the line they make (`preview`). Alt+Up and Alt+Down move the argument
/// being edited, the focus staying in it; a move button keeps its argument as it moves; removed,
/// an argument gives the focus to the next one, else the previous one, else the add button.
///
/// A list named by its label, each argument a list item; its field is named by the label and its
/// place ("Arguments 1"). Its owner keeps the arguments' states and reorders them when told: each
/// handler is given the indices.
#[derive(IntoElement)]
pub struct ArgumentList {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    rows: Vec<ArgumentRow>,
    preview: Option<SharedString>,
    add: Option<(SharedString, ClickHandler)>,
    moves: Option<(SharedString, SharedString, MoveHandler)>,
    remove: Option<(SharedString, RowHandler)>,
}

impl ArgumentList {
    /// An empty list named `label`.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
            rows: Vec::new(),
            preview: None,
            add: None,
            moves: None,
            remove: None,
        }
    }

    /// An argument, after the others.
    #[must_use]
    pub fn argument(mut self, row: ArgumentRow) -> Self {
        self.rows.push(row);
        self
    }

    /// Arguments, after the others.
    #[must_use]
    pub fn arguments(mut self, rows: impl IntoIterator<Item = ArgumentRow>) -> Self {
        self.rows.extend(rows);
        self
    }

    /// The line the arguments make, under them, in the monospace font (`{id}-preview`):
    /// "opencode --print-logs acp".
    #[must_use]
    pub fn preview(mut self, line: impl Into<SharedString>) -> Self {
        self.preview = Some(line.into());
        self
    }

    /// An add button under the arguments, `{id}-add`, saying `label` ("Add an argument").
    #[must_use]
    pub fn on_add(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.add = Some((label.into(), Rc::new(handler)));
        self
    }

    /// Move up and move down buttons on each argument (`{id}-{index}-up`, `-down`), named `up`
    /// and `down`, and Alt+Up, Alt+Down in its field; the handler is given where from and where to.
    #[must_use]
    pub fn on_move(
        mut self,
        up: impl Into<SharedString>,
        down: impl Into<SharedString>,
        handler: impl Fn(usize, usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.moves = Some((up.into(), down.into(), Rc::new(handler)));
        self
    }

    /// A remove button on each removable argument, `{id}-{index}-remove`, named `label`.
    #[must_use]
    pub fn on_remove(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.remove = Some((label.into(), Rc::new(handler)));
        self
    }
}

impl ArgumentList {
    /// The move up and move down buttons of the argument `index` of `count`.
    fn move_buttons(&self, index: usize, key: EntityId, count: usize) -> Option<gpui_kit::Div> {
        let (up, down, handler) = self.moves.as_ref()?;
        let part = |name: &str| row_id(&self.id, key, Some(name));
        let (to_up, to_down) = (handler.clone(), handler.clone());
        Some(
            div()
                .flex()
                .child(
                    tool(part("up"), IconName::ArrowUp, up.clone())
                        .disabled(index == 0)
                        .on_click(move |_, window, cx| to_up(index, index - 1, window, cx)),
                )
                .child(
                    tool(part("down"), IconName::ArrowDown, down.clone())
                        .disabled(index + 1 == count)
                        .on_click(move |_, window, cx| to_down(index, index + 1, window, cx)),
                ),
        )
    }
}

/// Alt+Up and Alt+Down on the argument `index` of `count`: moves it, before its field sees the
/// keys; at an end, nothing moves and the keys stop there.
fn move_by_keys(
    index: usize,
    count: usize,
    handler: MoveHandler,
) -> impl Fn(&gpui_kit::KeyDownEvent, &mut Window, &mut App) + 'static {
    move |event, window, cx| {
        let modifiers = event.keystroke.modifiers;
        if !modifiers.alt || modifiers.control || modifiers.platform || modifiers.shift {
            return;
        }
        let to = match event.keystroke.key.as_str() {
            "up" if index > 0 => Some(index - 1),
            "down" if index + 1 < count => Some(index + 1),
            "up" | "down" => None,
            _ => return,
        };
        cx.stop_propagation();
        if let Some(to) = to {
            handler(index, to, window, cx);
        }
    }
}

impl RenderOnce for ArgumentList {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        let muted = cx.theme().muted_foreground;
        let id = self.id.clone();
        let add_focus = self.add.as_ref().map(|_| add_focus(&id, window, cx));
        let rows = std::mem::take(&mut self.rows);
        let count = rows.len();
        let fields: Vec<_> = rows.iter().map(|row| row.state.clone()).collect();
        let mut list = div()
            .id(id.clone())
            .test_support()
            .role(Role::List)
            .aria_label(self.label.clone())
            .flex()
            .flex_col()
            .gap(Space::Xs);
        for (index, row) in rows.into_iter().enumerate() {
            let key = row.key();
            let part = |name: &str| row_id(&id, key, Some(name));
            let place = index + 1;
            let moves = self.move_buttons(index, key, count);
            let keys = self.moves.as_ref().map(|(_, _, handler)| handler.clone());
            let after = Focus::after_removing(index, &fields, add_focus.as_ref());
            let remove = self.remove.as_ref().filter(|_| row.removable).map(|(label, handler)| {
                let handler = handler.clone();
                tool(part("remove"), IconName::Trash, label.clone()).on_click(move |_, window, cx| {
                    handler(index, window, cx);
                    after.give(window, cx);
                })
            });
            list = list.child(
                div()
                    .id(row_id(&id, key, None))
                    .test_support()
                    .role(Role::ListItem)
                    .flex()
                    .items_center()
                    .gap(Space::Xs)
                    // Alt and the arrows move the argument being edited, before its field sees them.
                    .when_some(keys, |row, handler| {
                        row.capture_key_down(move_by_keys(index, count, handler))
                    })
                    .child(
                        Label::new(place.to_string())
                            .typography(Typography::Sm)
                            .text_color(muted)
                            .w(Space::Lg)
                            .flex_none(),
                    )
                    .child(
                        Input::new(part("input"), &row.state, format!("{} {place}", self.label))
                            .typography(Typography::Mono)
                            .w(Width::RowSummary)
                            .flex_none(),
                    )
                    .children(moves)
                    // Its place kept on an argument that stays, so the notes line up.
                    .when(self.remove.is_some(), |line| {
                        line.child(
                            div()
                                .w(ControlSize::Sm.height())
                                .flex_none()
                                .flex()
                                .justify_center()
                                .children(remove),
                        )
                    })
                    .children(row.note.map(|note| {
                        Label::new(note)
                            .id(part("note"))
                            .typography(Typography::Sm)
                            .text_color(muted)
                            .truncate()
                    })),
            );
        }
        let add = self.add.zip(add_focus).map(|((label, handler), focus)| {
            add_button(&id, label, &focus, move |event, window, cx| handler(event, window, cx))
        });
        let preview = self.preview.map(|line| {
            Label::new(line)
                .id(ElementId::Name(format!("{id}-preview").into()))
                .typography(Typography::Mono)
                .text_color(muted)
        });
        // The list holds the arguments only; what adds one and the line they make follow it.
        div()
            .flex()
            .flex_col()
            .gap(Space::Sm)
            .child(list)
            .children(add)
            .children(preview)
            .refine_style(&style)
    }
}

impl Styled for ArgumentList {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for ArgumentList {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ArgumentList")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("arguments", &self.rows.len())
            .finish_non_exhaustive()
    }
}
