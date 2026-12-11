use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::component::{StyledExt as _, ThemeStyled as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, Rems, Role, SharedString, TestSupportExt as _, Window, div,
};

use crate::tokens::{ControlSize, Radius, Space};
use crate::{Button, ButtonVariant, IconName, Label};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// What to do with the rows chosen in a list ([`GroupedList::multi_select`](crate::GroupedList::multi_select)):
/// how many there are ("3 selected") with a × that clears them at the top right, and under them
/// its actions, the primary one last. Always two lines, at any width. It floats over the foot of
/// its list ([`GroupedList::selection_bar`](crate::GroupedList::selection_bar)), on a popover's
/// surface; the list leaves room under its last row so that it scrolls above it.
///
/// A toolbar named by its count.
#[derive(IntoElement)]
pub struct SelectionBar {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    clear: Option<(SharedString, ClickHandler)>,
    actions: Vec<AnyElement>,
}

impl SelectionBar {
    /// A bar saying `label`, how many are chosen ("3 selected"), already translated.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
            clear: None,
            actions: Vec::new(),
        }
    }

    /// Its ×, named `label` ("Clear selection"), and what it does: clearing the rows chosen.
    #[must_use]
    pub fn on_clear(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.clear = Some((label.into(), Rc::new(handler)));
        self
    }

    /// One of its actions (a [`Button`], a [`DropdownMenu`](crate::DropdownMenu)), in order: the
    /// primary one last.
    #[must_use]
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }

    /// How tall it is, but for its border: its two lines and its padding, from the tokens.
    #[must_use]
    pub(crate) fn height() -> Rems {
        let padding = Space::Xs.rems().0;
        Rems(2. * padding + ControlSize::Sm.height().0 + Space::Xs.rems().0 + ControlSize::Md.height().0)
    }
}

impl RenderOnce for SelectionBar {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        let id = self.id;
        let clear = self.clear.map(|(label, handler)| {
            Button::icon((id.clone(), "clear"), IconName::Close, label)
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Sm)
                .on_click(move |event, window, cx| handler(event, window, cx))
        });
        (div()
            .id(id.clone())
            .test_support()
            .role(Role::Toolbar)
            .aria_label(self.label.clone())
            .popover_style(cx)
            .rounded(Radius::Lg.get(cx))
            .flex()
            .flex_col()
            .gap(Space::Xs)
            .p(Space::Xs)
            // How many, and the × at the top right.
            .child(
                div()
                    .h(ControlSize::Sm.height())
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(Space::Xs)
                    .pl(Space::Sm)
                    .child(
                        Label::new(self.label)
                            .id((id.clone(), "count"))
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate(),
                    )
                    .children(clear),
            )
            // What to do with them, the primary one last.
            .child(
                div()
                    .h(ControlSize::Md.height())
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(Space::Xs)
                    .children(self.actions),
            ))
        .refine_style(&style)
    }
}

impl Styled for SelectionBar {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for SelectionBar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SelectionBar")
            .field("id", &self.id)
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}
