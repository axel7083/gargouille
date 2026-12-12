use std::collections::BTreeSet;
use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::component::input::InputState;
use gpui_kit::component::{ActiveTheme as _, StyledExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, ElementId, Entity, EntityId, FocusHandle, FontWeight, Hsla, Role, SharedString,
    TestSupportExt as _, Window, div,
};

use super::field::error_text;
use super::parts::{add_button, add_focus, row_id, tool};
use crate::tokens::{ControlSize, Space, Typography, TypographyExt as _, Width};
use crate::{IconName, Input, Label, SecretLabels};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type RowHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// One row of a [`KeyValueList`]: a name and a value, each in an [`InputState`] its owner keeps.
/// The value's state is the row's identity: its parts keep their ids, and their focus, as rows
/// move.
#[derive(Debug)]
pub struct KeyValueRow {
    name: Entity<InputState>,
    value: Entity<InputState>,
    note: Option<SharedString>,
    origin: Option<SharedString>,
    modified: bool,
    fixed_name: bool,
    removable: bool,
    secret: Option<SecretLabels>,
    name_error: Option<SharedString>,
    value_error: Option<SharedString>,
}

impl KeyValueRow {
    /// A row editing `name` and `value`.
    #[must_use]
    pub fn new(name: &Entity<InputState>, value: &Entity<InputState>) -> Self {
        Self {
            name: name.clone(),
            value: value.clone(),
            note: None,
            origin: None,
            modified: false,
            fixed_name: false,
            removable: true,
            secret: None,
            name_error: None,
            value_error: None,
        }
    }

    /// The key in the ids of its parts (`{list}-{key}-{part}`): its value state's entity.
    #[must_use]
    pub fn key(&self) -> EntityId {
        self.value.entity_id()
    }

    /// One line under it, saying what it does ("Turns on Claude Code's todo tools").
    #[must_use]
    pub fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.note = Some(note.into());
        self
    }

    /// Where it comes from, a quiet word after its note ("Built in", "Added by you").
    #[must_use]
    pub fn origin(mut self, origin: impl Into<SharedString>) -> Self {
        self.origin = Some(origin.into());
        self
    }

    /// Whether it differs from what it was given ("Changed from the built-in"): its origin in the
    /// warning colour, and the list's reset ([`KeyValueList::on_reset`]) in place of remove.
    #[must_use]
    pub fn modified(mut self, modified: bool) -> Self {
        self.modified = modified;
        self
    }

    /// Whether its name is given, not chosen (a built-in one): read only (still focused, selected
    /// and copied), and never removed.
    #[must_use]
    pub fn fixed_name(mut self, fixed: bool) -> Self {
        self.fixed_name = fixed;
        self
    }

    /// Whether the list's remove ([`KeyValueList::on_remove`]) is offered: by default.
    #[must_use]
    pub fn removable(mut self, removable: bool) -> Self {
        self.removable = removable;
        self
    }

    /// Its value is a secret: masked by the list until the user shows it with its button, which
    /// says `labels`, and masked again when hidden, whatever its state said before.
    #[must_use]
    pub fn secret(mut self, labels: SecretLabels) -> Self {
        self.secret = Some(labels);
        self
    }

    /// What is wrong with its name: its field outlined, the words under the row.
    #[must_use]
    pub fn name_error(mut self, error: impl Into<SharedString>) -> Self {
        self.name_error = Some(error.into());
        self
    }

    /// What is wrong with its value: its field outlined, the words under the row.
    #[must_use]
    pub fn value_error(mut self, error: impl Into<SharedString>) -> Self {
        self.value_error = Some(error.into());
        self
    }

    /// The field the focus goes to in it: its name, unless the name is given.
    fn first_field(&self) -> Entity<InputState> {
        if self.fixed_name {
            self.value.clone()
        } else {
            self.name.clone()
        }
    }
}

/// Names and their values, one pair a row, edited: environment variables, headers, labels.
///
/// Column heads over a name field and a value field per row; under a row its note and origin, or
/// what is wrong; at its end, reset (a row that was [`modified`](KeyValueRow::modified)) or
/// remove; an add under the rows. A secret value is masked until its button shows it.
///
/// Follows shadcn-svelte's field group, rows of [Input](https://www.shadcn-svelte.com/docs/components/input)s.
/// A group named by its label, each row a group named by its name that says what is wrong with it
/// (an alert as it appears); every field and button is a tab stop, in reading order. Removed, a
/// row gives the focus to the next row, else the previous one, else the add button; reset, to its
/// value. Its owner keeps the rows' states and changes the rows when told: each handler is given
/// the row's index.
#[derive(IntoElement)]
pub struct KeyValueList {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    name_head: SharedString,
    value_head: SharedString,
    rows: Vec<KeyValueRow>,
    add: Option<(SharedString, ClickHandler)>,
    remove: Option<(SharedString, RowHandler)>,
    reset: Option<(SharedString, RowHandler)>,
}

impl KeyValueList {
    /// An empty list named `label`, its columns headed `name` and `value` (also each field's name).
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        name: impl Into<SharedString>,
        value: impl Into<SharedString>,
    ) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
            name_head: name.into(),
            value_head: value.into(),
            rows: Vec::new(),
            add: None,
            remove: None,
            reset: None,
        }
    }

    /// A row, after the others.
    #[must_use]
    pub fn row(mut self, row: KeyValueRow) -> Self {
        self.rows.push(row);
        self
    }

    /// Rows, after the others.
    #[must_use]
    pub fn rows(mut self, rows: impl IntoIterator<Item = KeyValueRow>) -> Self {
        self.rows.extend(rows);
        self
    }

    /// An add button under the rows, `{id}-add`, saying `label` ("Add a variable").
    #[must_use]
    pub fn on_add(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.add = Some((label.into(), Rc::new(handler)));
        self
    }

    /// A remove button on each removable row, `{id}-{key}-remove`, named `label` ("Remove").
    #[must_use]
    pub fn on_remove(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.remove = Some((label.into(), Rc::new(handler)));
        self
    }

    /// A reset button on each modified row, `{id}-{key}-reset`, named `label` ("Reset to the
    /// built-in").
    #[must_use]
    pub fn on_reset(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.reset = Some((label.into(), Rc::new(handler)));
        self
    }
}

/// The colours of what is said under a row.
struct Tones {
    muted: Hsla,
    warning: Hsla,
    danger: Hsla,
}

/// The rows a list shows the secret of, by key: kept with the list.
type Shown = Entity<BTreeSet<EntityId>>;

impl KeyValueList {
    /// The value's field of a row; a secret masked unless shown, with its button.
    fn value_field(&self, row: &KeyValueRow, shown: &Shown, window: &mut Window, cx: &mut App) -> Input {
        let key = row.key();
        let field = Input::new(
            row_id(&self.id, key, Some("value")),
            &row.value,
            self.value_head.clone(),
        )
        .typography(Typography::Mono)
        .invalid(row.value_error.is_some())
        .flex_1();
        let Some(labels) = &row.secret else {
            return field;
        };
        let visible = shown.read(cx).contains(&key);
        // The list owns the mask: a secret row never draws its value unless shown.
        if row.value.read(cx).presentation().is_masked() == visible {
            row.value.update(cx, |state, cx| state.set_masked(!visible, window, cx));
        }
        let (shown, state) = (shown.clone(), row.value.clone());
        field.trailing(
            tool(
                row_id(&self.id, key, Some("reveal")),
                if visible { IconName::EyeOff } else { IconName::Eye },
                if visible {
                    labels.hide.clone()
                } else {
                    labels.show.clone()
                },
            )
            .on_click(move |_, window, cx| {
                shown.update(cx, |shown, cx| {
                    if !shown.remove(&key) {
                        shown.insert(key);
                    }
                    cx.notify();
                });
                state.update(cx, |state, cx| state.set_masked(visible, window, cx));
            }),
        )
    }

    /// The button at the end of the row `index`: reset once it was modified (the focus then on
    /// its value), else remove when it can go (the focus then on `after`).
    fn button(&self, index: usize, row: &KeyValueRow, after: Focus) -> Option<crate::Button> {
        let key = row.key();
        if let (Some((label, handler)), true) = (&self.reset, row.modified) {
            let (handler, value) = (handler.clone(), row.value.clone());
            return Some(
                tool(row_id(&self.id, key, Some("reset")), IconName::Undo2, label.clone()).on_click(
                    move |_, window, cx| {
                        handler(index, window, cx);
                        value.update(cx, |value, cx| value.focus(window, cx));
                    },
                ),
            );
        }
        let (label, handler) = self.remove.as_ref().filter(|_| row.removable && !row.fixed_name)?;
        let handler = handler.clone();
        Some(
            tool(row_id(&self.id, key, Some("remove")), IconName::Trash, label.clone()).on_click(
                move |_, window, cx| {
                    handler(index, window, cx);
                    after.give(window, cx);
                },
            ),
        )
    }

    /// What is said under a row: what is wrong with each field, or its note and origin.
    fn under(&self, row: &KeyValueRow, tones: &Tones) -> Option<gpui_kit::Div> {
        let key = row.key();
        let part = |name: &str| row_id(&self.id, key, Some(name));
        if row.name_error.is_some() || row.value_error.is_some() {
            return Some(
                div()
                    .flex()
                    .flex_col()
                    .children(
                        row.name_error
                            .clone()
                            .map(|error| error_text(part("name-error"), error, tones.danger)),
                    )
                    .children(
                        row.value_error
                            .clone()
                            .map(|error| error_text(part("value-error"), error, tones.danger)),
                    ),
            );
        }
        if row.note.is_none() && row.origin.is_none() {
            return None;
        }
        let both = row.note.is_some() && row.origin.is_some();
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(Space::Xs)
                .children(row.note.clone().map(|note| {
                    Label::new(note)
                        .id(part("note"))
                        .typography(Typography::Sm)
                        .text_color(tones.muted)
                }))
                .when(both, |line| {
                    line.child(Label::new("\u{b7}").typography(Typography::Sm).text_color(tones.muted))
                })
                .children(row.origin.clone().map(|origin| {
                    Label::new(origin)
                        .id(part("origin"))
                        .typography(Typography::Sm)
                        .text_color(if row.modified { tones.warning } else { tones.muted })
                })),
        )
    }
}

/// Where the focus goes once a row is removed: a field of another row, or the add button.
#[derive(Clone)]
pub(crate) enum Focus {
    Field(Entity<InputState>),
    Handle(FocusHandle),
    Nowhere,
}

impl Focus {
    /// Gives it the focus.
    pub(crate) fn give(&self, window: &mut Window, cx: &mut App) {
        match self {
            Self::Field(field) => field.update(cx, |field, cx| field.focus(window, cx)),
            Self::Handle(handle) => window.focus(handle, cx),
            Self::Nowhere => {}
        }
    }

    /// Where the focus goes from the row `index` of `fields` (each row's first field) once it is
    /// removed: the next row, else the previous one, else `add`.
    pub(crate) fn after_removing(index: usize, fields: &[Entity<InputState>], add: Option<&FocusHandle>) -> Self {
        fields
            .get(index + 1)
            .or_else(|| index.checked_sub(1).and_then(|previous| fields.get(previous)))
            .map(|field| Self::Field(field.clone()))
            .or_else(|| add.map(|add| Self::Handle(add.clone())))
            .unwrap_or(Self::Nowhere)
    }
}

impl RenderOnce for KeyValueList {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        let theme = cx.theme();
        let tones = Tones {
            muted: theme.muted_foreground,
            warning: theme.warning,
            danger: theme.danger,
        };
        let id = self.id.clone();
        let shown: Shown = window.use_keyed_state((id.clone(), "shown"), cx, |_, _| BTreeSet::new());
        let add_focus = self.add.as_ref().map(|_| add_focus(&id, window, cx));
        let head = |text: SharedString| {
            Label::new(text)
                .typography(Typography::Sm)
                .font_weight(FontWeight::MEDIUM)
        };
        let heads = div()
            .flex()
            .gap(Space::Sm)
            .child(head(self.name_head.clone()).w(Width::RowTitle).flex_none())
            .child(head(self.value_head.clone()).flex_1())
            // The place of the row's button.
            .child(div().w(ControlSize::Sm.height()).flex_none());
        let rows = std::mem::take(&mut self.rows);
        let fields: Vec<_> = rows.iter().map(KeyValueRow::first_field).collect();
        let mut list = div()
            .id(id.clone())
            .test_support()
            .role(Role::Group)
            .aria_label(self.label.clone())
            .flex()
            .flex_col()
            .gap(Space::Sm)
            .child(heads);
        for (index, row) in rows.iter().enumerate() {
            let key = row.key();
            let name = row.name.read(cx).value();
            let value_field = self.value_field(row, &shown, window, cx);
            let button = self.button(index, row, Focus::after_removing(index, &fields, add_focus.as_ref()));
            let errors: Vec<SharedString> = row.name_error.iter().chain(&row.value_error).cloned().collect();
            let under = self.under(row, &tones);
            list = list.child(
                div()
                    .id(row_id(&id, key, None))
                    .test_support()
                    .role(Role::Group)
                    .aria_label(name)
                    // What is wrong is read as the focus enters the row, not by its colour alone.
                    .when(!errors.is_empty(), |group| group.aria_description(errors.join(" ")))
                    .flex()
                    .flex_col()
                    .gap(Space::Xxs)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(Space::Sm)
                            .child(
                                Input::new(row_id(&id, key, Some("name")), &row.name, self.name_head.clone())
                                    .typography(Typography::Mono)
                                    .readonly(row.fixed_name)
                                    .invalid(row.name_error.is_some())
                                    .w(Width::RowTitle)
                                    .flex_none(),
                            )
                            .child(value_field)
                            .child(
                                div()
                                    .w(ControlSize::Sm.height())
                                    .flex_none()
                                    .flex()
                                    .justify_center()
                                    .children(button),
                            ),
                    )
                    .children(under),
            );
        }
        let add = self.add.zip(add_focus).map(|((label, handler), focus)| {
            add_button(&id, label, &focus, move |event, window, cx| handler(event, window, cx))
        });
        list.children(add).refine_style(&style)
    }
}

impl Styled for KeyValueList {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for KeyValueList {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyValueList")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("rows", &self.rows.len())
            .finish_non_exhaustive()
    }
}
