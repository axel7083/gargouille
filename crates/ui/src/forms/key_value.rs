use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::component::input::InputState;
use gpui_kit::component::{ActiveTheme as _, StyledExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, ElementId, Entity, FontWeight, Hsla, Role, SharedString, TestSupportExt as _, Window, div,
};

use crate::tokens::{ControlSize, Space, Typography, TypographyExt as _, Width};
use crate::{Button, ButtonVariant, IconName, Input, Label};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type RowHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// The id of a part of a list's row: `{list}-{index}-{part}`, or the row's own with no part.
pub(crate) fn row_id(list: &ElementId, index: usize, part: Option<&str>) -> ElementId {
    match part {
        Some(part) => ElementId::Name(format!("{list}-{index}-{part}").into()),
        None => ElementId::Name(format!("{list}-{index}").into()),
    }
}

/// One row of a [`KeyValueList`]: a name and a value, each in an [`InputState`] its owner keeps.
#[derive(Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "a builder's independent switches, one method each"
)]
pub struct KeyValueRow {
    name: Entity<InputState>,
    value: Entity<InputState>,
    note: Option<SharedString>,
    origin: Option<SharedString>,
    modified: bool,
    fixed_name: bool,
    removable: bool,
    secret: bool,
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
            secret: false,
            name_error: None,
            value_error: None,
        }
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

    /// Whether its name is given, not chosen (a built-in one): shown, not edited, and never removed.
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

    /// Whether its value is a secret: a button shows and hides it (its owner masks its state with
    /// [`InputState::masked`] to start with).
    #[must_use]
    pub fn secret(mut self, secret: bool) -> Self {
        self.secret = secret;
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
}

/// Names and their values, one pair a row, edited: environment variables, headers, labels.
///
/// Column heads over a name field and a value field per row; under a row its note and origin, or
/// what is wrong; at its end, reset (a row that was [`modified`](KeyValueRow::modified)) or
/// remove; an add under the rows. A secret value has a button that shows and hides it.
///
/// Follows shadcn-svelte's field group, rows of [Input](https://www.shadcn-svelte.com/docs/components/input)s.
/// A group named by its label, each row a group named by its name; every field and button is a
/// tab stop, in reading order. Its owner keeps the rows' states and changes the rows when told:
/// each handler is given the row's index.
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
    reveal: Option<(SharedString, SharedString)>,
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
            reveal: None,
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

    /// A remove button on each removable row, `{id}-{index}-remove`, named `label` ("Remove").
    #[must_use]
    pub fn on_remove(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.remove = Some((label.into(), Rc::new(handler)));
        self
    }

    /// A reset button on each modified row, `{id}-{index}-reset`, named `label` ("Reset to the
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

    /// The names of a secret value's button, `{id}-{index}-reveal`, while hidden and while shown.
    #[must_use]
    pub fn reveal_labels(mut self, show: impl Into<SharedString>, hide: impl Into<SharedString>) -> Self {
        self.reveal = Some((show.into(), hide.into()));
        self
    }
}

/// The colours of what is said under a row.
struct Tones {
    muted: Hsla,
    warning: Hsla,
    danger: Hsla,
}

impl KeyValueList {
    /// The value's field of the row `index`, with its show and hide button when it is a secret.
    fn value_field(&self, index: usize, row: &KeyValueRow, cx: &App) -> Input {
        let field = Input::new(
            row_id(&self.id, index, Some("value")),
            &row.value,
            self.value_head.clone(),
        )
        .typography(Typography::Mono)
        .invalid(row.value_error.is_some())
        .flex_1();
        let Some((show, hide)) = self.reveal.as_ref().filter(|_| row.secret) else {
            return field;
        };
        let masked = row.value.read(cx).presentation().is_masked();
        let state = row.value.clone();
        field.trailing(
            Button::icon(
                row_id(&self.id, index, Some("reveal")),
                if masked { IconName::Eye } else { IconName::EyeOff },
                if masked { show.clone() } else { hide.clone() },
            )
            .variant(ButtonVariant::Ghost)
            .size(ControlSize::Sm)
            .on_click(move |_, window, cx| {
                state.update(cx, |state, cx| state.set_masked(!masked, window, cx));
            }),
        )
    }

    /// The button at the end of the row `index`: reset once it was modified, else remove when
    /// it can go.
    fn button(&self, index: usize, row: &KeyValueRow) -> Option<Button> {
        let (part, icon, (label, handler)) = match (&self.reset, &self.remove) {
            (Some(reset), _) if row.modified => ("reset", IconName::Undo2, reset),
            (_, Some(remove)) if row.removable && !row.fixed_name => ("remove", IconName::Trash, remove),
            _ => return None,
        };
        let handler = handler.clone();
        Some(
            Button::icon(row_id(&self.id, index, Some(part)), icon, label.clone())
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Sm)
                .on_click(move |_, window, cx| handler(index, window, cx)),
        )
    }

    /// What is said under the row `index`: what is wrong, or its note and origin.
    fn under(&self, index: usize, row: &KeyValueRow, tones: &Tones) -> Option<gpui_kit::Div> {
        let part = |name: &str| row_id(&self.id, index, Some(name));
        if let Some(error) = row.name_error.clone().or_else(|| row.value_error.clone()) {
            return Some(
                div().child(
                    Label::new(error)
                        .id(part("error"))
                        .typography(Typography::Sm)
                        .text_color(tones.danger),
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

impl RenderOnce for KeyValueList {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        let theme = cx.theme();
        let tones = Tones {
            muted: theme.muted_foreground,
            warning: theme.warning,
            danger: theme.danger,
        };
        let id = self.id.clone();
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
            let part = |name: &str| row_id(&id, index, Some(name));
            let name = row.name.read(cx).value();
            let value_field = self.value_field(index, row, cx);
            let button = self.button(index, row);
            let under = self.under(index, row, &tones);
            list = list.child(
                div()
                    .id(row_id(&id, index, None))
                    .test_support()
                    .role(Role::Group)
                    .aria_label(name)
                    .flex()
                    .flex_col()
                    .gap(Space::Xxs)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(Space::Sm)
                            .child(
                                Input::new(part("name"), &row.name, self.name_head.clone())
                                    .typography(Typography::Mono)
                                    .disabled(row.fixed_name)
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
        let add = self.add.map(|(label, handler)| {
            div().flex().child(
                Button::new(ElementId::Name(format!("{id}-add").into()), label)
                    .leading_icon(IconName::Plus)
                    .variant(ButtonVariant::Ghost)
                    .size(ControlSize::Sm)
                    .on_click(move |event, window, cx| handler(event, window, cx)),
            )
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
