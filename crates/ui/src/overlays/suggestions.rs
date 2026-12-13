use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::StyledExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, FontWeight, Role, SharedString, TestSupportExt as _, Window, div};

use crate::forms::waiting_note;
use crate::tokens::{ActiveDensity as _, Row, Space, Typography, TypographyExt as _, Width};
use crate::{Item, ItemSize, Label};

/// One choice of a [`SuggestionList`]: a mark, a name, what it is.
pub struct Suggestion {
    name: SharedString,
    detail: Option<SharedString>,
    leading: Option<AnyElement>,
    label: Option<SharedString>,
}

impl Suggestion {
    /// A choice named `name` ("acme/infra!88", "/review").
    pub fn new(name: impl Into<SharedString>) -> Self {
        Self {
            name: name.into(),
            detail: None,
            leading: None,
            label: None,
        }
    }

    /// What it is, quieter, after its name: an item's title, what a command does.
    #[must_use]
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// Its mark: an [`ItemMark`](crate::ItemMark), an icon.
    #[must_use]
    pub fn leading(mut self, element: impl IntoElement) -> Self {
        self.leading = Some(element.into_any_element());
        self
    }

    /// Its name for assistive technology, when the name alone does not say it all.
    #[must_use]
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }
}

/// How many choices show before the list scrolls.
const MAX_ROWS: u16 = 8;

type PickHandler = Rc<dyn Fn(&usize, &mut Window, &mut App)>;

/// Choices offered for what is being typed elsewhere: items after `@`, commands after `/`. The
/// field keeps the focus and the keys; the list shows the choices, the selected one, and how to
/// use them. Shown in a [`Popover`](crate::Popover) anchored to the field.
#[derive(IntoElement)]
pub struct SuggestionList {
    style: StyleRefinement,
    id: ElementId,
    suggestions: Vec<Suggestion>,
    selected: Option<usize>,
    on_pick: Option<PickHandler>,
    hint: Option<SharedString>,
    label: Option<SharedString>,
    waiting: Option<SharedString>,
}

impl SuggestionList {
    /// An empty list.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            suggestions: Vec::new(),
            selected: None,
            on_pick: None,
            hint: None,
            label: None,
            waiting: None,
        }
    }

    /// Adds a choice; repeat for several, the most likely first.
    #[must_use]
    pub fn suggestion(mut self, suggestion: Suggestion) -> Self {
        self.suggestions.push(suggestion);
        self
    }

    /// The selected choice, which Enter picks.
    #[must_use]
    pub fn selected(mut self, index: Option<usize>) -> Self {
        self.selected = index;
        self
    }

    /// What picking a choice by clicking it does, given its index.
    #[must_use]
    pub fn on_pick(mut self, handler: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(handler));
        self
    }

    /// What the choices are, for assistive technology ("Items").
    #[must_use]
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// More choices are on their way: a row under those given, a spinner and `text`
    /// ("Searching…"), muted, said as a status. Not a choice: the keys pass over it.
    #[must_use]
    pub fn waiting(mut self, text: impl Into<SharedString>) -> Self {
        self.waiting = Some(text.into());
        self
    }

    /// How to use the list, under it ("Enter to insert · Esc to close").
    #[must_use]
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

impl RenderOnce for SuggestionList {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let border = cx.theme().border;
        let id = self.id;
        // Each choice an `Item` on one line, an option the field's arrows select.
        let rows = self.suggestions.into_iter().enumerate().map(|(index, suggestion)| {
            let row = ElementId::Name(format!("{id}-{index}").into());
            let on_pick = self.on_pick.clone();
            let title = div()
                .flex()
                .items_center()
                .gap(Space::Sm)
                .min_w_0()
                .child(
                    Label::new(suggestion.name.clone())
                        .id((row.clone(), "name"))
                        .typography(Typography::Sm)
                        .font_weight(FontWeight::MEDIUM)
                        .flex_shrink_0(),
                )
                .children(
                    suggestion
                        .detail
                        .map(|detail| Label::secondary(detail).id((row.clone(), "detail")).flex_1().truncate()),
                );
            Item::new(row)
                .size(ItemSize::Xs)
                .option()
                .label(suggestion.label.unwrap_or(suggestion.name))
                .selected(self.selected == Some(index))
                .when_some(suggestion.leading, Item::media)
                .title_element(title)
                .when_some(on_pick, |row, handler| {
                    row.on_click(move |_, window, cx| handler(&index, window, cx))
                })
        });
        (div()
            .id(id.clone())
            .test_support()
            .role(Role::ListBox)
            .when_some(self.label, StatefulInteractiveElement::aria_label)
            .w(Width::Dialog)
            .max_w_full()
            .flex()
            .flex_col()
            .child(
                // Past a few choices, they scroll.
                div()
                    .id((id.clone(), "choices"))
                    .flex()
                    .flex_col()
                    .max_h(cx.density().rows_height(Row::OneLine, MAX_ROWS))
                    .overflow_y_scroll()
                    .children(rows)
                    .children(self.waiting.map(|text| {
                        let waiting = ElementId::from((id.clone(), "waiting"));
                        // An `Xs` item's room, so its spinner sits where the choices' marks do.
                        waiting_note(&waiting, &text)
                            .id(waiting)
                            .test_support()
                            .role(Role::Status)
                            .aria_label(text)
                            .flex_shrink_0()
                            .min_h(cx.density().row_height(Row::OneLine))
                            .px(Space::Xs)
                    })),
            )
            .children(self.hint.map(|hint| {
                div()
                    .mt(Space::Xs)
                    .pt(Space::Xs)
                    // In line with the choices' marks: an `Item`'s padding.
                    .px(Space::Xs)
                    .border_t_1()
                    .border_color(border)
                    .child(Label::secondary(hint).id((id, "hint")))
            })))
        .refine_style(&style)
    }
}

impl Styled for SuggestionList {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for SuggestionList {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SuggestionList")
            .field("id", &self.id)
            .field("suggestions", &self.suggestions.len())
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Suggestion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Suggestion")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}
