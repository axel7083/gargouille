use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::StyledExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Role, SharedString, TestSupportExt as _, Window, div};

use crate::Label;
use crate::tokens::{ActiveDensity as _, Radius, Row, Space, Typography, TypographyExt as _, Width};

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

        let theme = cx.theme();
        let (active, hover, border) = (theme.list_active, theme.list_hover, theme.border);
        let height = cx.density().row_height(Row::OneLine);
        let radius = Radius::Md.get(cx);
        let id = self.id;
        let rows = self.suggestions.into_iter().enumerate().map(|(index, suggestion)| {
            let chosen = self.selected == Some(index);
            let row = ElementId::Name(format!("{id}-{index}").into());
            let on_pick = self.on_pick.clone();
            div()
                .id(row.clone())
                .test_support()
                .role(Role::ListBoxOption)
                .aria_label(suggestion.label.unwrap_or_else(|| suggestion.name.clone()))
                .aria_selected(chosen)
                .h(height)
                .flex()
                .items_center()
                .gap(Space::Sm)
                .px(Space::Sm)
                .rounded(radius)
                .cursor_pointer()
                .when(chosen, |row| row.bg(active))
                .when(!chosen, |row| row.hover(move |row| row.bg(hover)))
                .when_some(on_pick, |row, handler| {
                    row.on_click(move |_, window, cx| handler(&index, window, cx))
                })
                .children(suggestion.leading)
                .child(
                    Label::new(suggestion.name)
                        .id((row.clone(), "name"))
                        .typography(Typography::Sm)
                        .flex_shrink_0(),
                )
                .children(
                    suggestion
                        .detail
                        .map(|detail| Label::secondary(detail).id((row, "detail")).flex_1().truncate()),
                )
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
                    .children(rows),
            )
            .children(self.hint.map(|hint| {
                div()
                    .mt(Space::Xs)
                    .pt(Space::Xs)
                    .px(Space::Sm)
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
