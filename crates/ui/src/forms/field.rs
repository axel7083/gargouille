use gpui_kit::StyleRefinement;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::StyledExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, FontWeight, Role, SharedString, TestSupportExt as _, Window, div};

use crate::tokens::{Space, Typography, TypographyExt as _, Width};
use crate::{Label, Separator};

/// A control with what goes around it: a label above, a description or an error under it.
///
/// Follows [shadcn-svelte's field](https://www.shadcn-svelte.com/docs/components/field). Drawn
/// here, so every form in the app labels and explains its controls the same way.
#[derive(IntoElement)]
pub struct Field {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    description: Option<SharedString>,
    error: Option<SharedString>,
    required: Option<SharedString>,
    control: Option<AnyElement>,
}

impl Field {
    /// A field labelled `label`.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
            description: None,
            error: None,
            required: None,
            control: None,
        }
    }

    /// The control: an [`Input`](crate::Input), a [`Select`](crate::Select)…
    #[must_use]
    pub fn control(mut self, control: impl IntoElement) -> Self {
        self.control = Some(control.into_any_element());
        self
    }

    /// A sentence under the control, saying what it is for.
    #[must_use]
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// What is wrong with the value; shown instead of the description, in the danger colour.
    #[must_use]
    pub fn error(mut self, error: Option<SharedString>) -> Self {
        self.error = error;
        self
    }

    /// Marks it as required, with `mark` after the label (a translated "required").
    #[must_use]
    pub fn required(mut self, mark: impl Into<SharedString>) -> Self {
        self.required = Some(mark.into());
        self
    }
}

impl RenderOnce for Field {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let theme = cx.theme();
        let (muted, danger) = (theme.muted_foreground, theme.danger);
        let error = self.error.clone();
        let under = match (self.error, self.description) {
            (Some(error), _) => Some(error_text((self.id.clone(), "error").into(), error, danger).into_any_element()),
            (None, Some(description)) => Some(
                Label::new(description)
                    .id((self.id.clone(), "description"))
                    .typography(Typography::Sm)
                    .muted(true)
                    .into_any_element(),
            ),
            (None, None) => None,
        };
        (div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Group)
            .aria_label(self.label.clone())
            // What is wrong is read as the focus enters it, not by its colour alone.
            .when_some(error, |group, error| group.aria_description(error))
            .flex()
            .flex_col()
            .gap(Space::Xs)
            .child(
                div()
                    .flex()
                    .gap(Space::Xs)
                    .child(
                        Label::new(self.label)
                            .id((self.id.clone(), "label"))
                            .typography(Typography::Sm)
                            .font_weight(FontWeight::MEDIUM),
                    )
                    .children(self.required.map(|mark| {
                        Label::new(mark)
                            .id((self.id.clone(), "required"))
                            .typography(Typography::Sm)
                            .text_color(muted)
                    })),
            )
            .children(self.control)
            .children(under))
        .refine_style(&style)
    }
}

/// What is wrong with a value, under its field, `id`: in the danger colour, inside an alert
/// (`{id}` then `alert`) so that it is said as it appears. Its group says it too
/// (`aria_description`), as the focus enters.
pub(crate) fn error_text(id: ElementId, error: SharedString, danger: gpui_kit::Hsla) -> impl IntoElement {
    div()
        .id((id.clone(), "alert"))
        .test_support()
        .role(Role::Alert)
        .child(Label::new(error).id(id).typography(Typography::Sm).text_color(danger))
}

impl Styled for Field {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Fields one under the other, and the actions that submit them.
///
/// Follows [shadcn-svelte's field set](https://www.shadcn-svelte.com/docs/components/field).
#[derive(IntoElement)]
pub struct Form {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    fields: Vec<AnyElement>,
    actions: Vec<AnyElement>,
}

impl Form {
    /// An empty form; `label` says what it edits.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
            fields: Vec::new(),
            actions: Vec::new(),
        }
    }

    /// Adds a field; repeat for several.
    #[must_use]
    pub fn field(mut self, field: Field) -> Self {
        self.fields.push(field.into_any_element());
        self
    }

    /// Adds fields side by side; repeat for several.
    #[must_use]
    pub fn row(mut self, row: FieldRow) -> Self {
        self.fields.push(row.into_any_element());
        self
    }

    /// Adds an action at the end, a [`Button`](crate::Button); the primary one last.
    #[must_use]
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
}

impl RenderOnce for Form {
    fn render(mut self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let actions =
            (!self.actions.is_empty()).then(|| div().flex().justify_end().gap(Space::Sm).children(self.actions));
        (div()
            .id(self.id)
            .test_support()
            .role(Role::Form)
            .aria_label(self.label)
            .flex()
            .flex_col()
            .gap(Space::Lg)
            .children(self.fields)
            .children(actions))
        .refine_style(&style)
    }
}

impl Styled for Form {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Several [`Field`]s side by side on one row of a [`Form`]: a project board's owner and number.
/// Each keeps its own label, description and error.
///
/// They share the row's width, equally or by the share given to each ([`FieldRow::field_share`]);
/// the widest share goes no narrower than [`Width::Field`], the others in proportion: in a narrow
/// dialog, they wrap onto the next line.
#[derive(IntoElement)]
pub struct FieldRow {
    style: StyleRefinement,
    id: ElementId,
    fields: Vec<(Field, f32)>,
}

impl FieldRow {
    /// An empty row.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            fields: Vec::new(),
        }
    }

    /// Adds a field, taking an equal share of the row; repeat for several.
    #[must_use]
    pub fn field(self, field: Field) -> Self {
        self.field_share(field, 1.)
    }

    /// Adds a field taking `share` of the row against the others' (2 for twice as wide as a
    /// field of 1).
    #[must_use]
    pub fn field_share(mut self, field: Field, share: f32) -> Self {
        // A share that is not a positive number (zero, negative, infinite, NaN) counts as one:
        // it would collapse the field, or make every part NaN.
        let share = if share.is_finite() && share > 0. { share } else { 1. };
        self.fields.push((field, share));
        self
    }
}

impl RenderOnce for FieldRow {
    fn render(mut self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        let widest = self.fields.iter().map(|(_, share)| *share).fold(0., f32::max);
        let fields = self.fields.into_iter().map(move |(field, share)| {
            // Its basis and its growth both by its share, so the widths keep the shares: the
            // widest share's basis is a field's narrowest, the others' a part of it. The row
            // wraps when their bases no longer fit.
            let part = if widest > 0. { share / widest } else { 1. };
            let mut cell = div().min_w_0().flex_basis(Width::Field.times(part));
            // flex_grow() only sets 1.
            cell.style().flex_grow = Some(share);
            cell.child(field)
        });
        (div()
            .id(self.id)
            .flex()
            .flex_wrap()
            .items_start()
            .gap(Space::Md)
            .children(fields))
        .refine_style(&style)
    }
}

impl Styled for FieldRow {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for FieldRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FieldRow")
            .field("id", &self.id)
            .field("fields", &self.fields.len())
            .finish_non_exhaustive()
    }
}

/// A titled part of a form or a settings page: a quiet label with a rule to its right, then its
/// body (rows on a muted surface, fields).
///
/// Follows [shadcn-svelte's field set](https://www.shadcn-svelte.com/docs/components/field) and
/// its legend. A group for assistive technology, named by its label.
#[derive(IntoElement)]
pub struct FormSection {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    children: Vec<AnyElement>,
}

impl FormSection {
    /// An empty section titled `label`.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
            children: Vec::new(),
        }
    }
}

impl ParentElement for FormSection {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for FormSection {
    fn render(mut self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        (div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Group)
            .aria_label(self.label.clone())
            .flex()
            .flex_col()
            .gap(Space::Sm)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(Space::Sm)
                    .child(Label::secondary(self.label).id((self.id.clone(), "label")))
                    .child(Separator::horizontal().id((self.id, "rule")).flex_1()),
            )
            .children(self.children))
        .refine_style(&style)
    }
}

impl Styled for FormSection {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for FormSection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FormSection")
            .field("id", &self.id)
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Field {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Field")
            .field("id", &self.id)
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Form {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Form")
            .field("id", &self.id)
            .field("fields", &self.fields.len())
            .finish_non_exhaustive()
    }
}
