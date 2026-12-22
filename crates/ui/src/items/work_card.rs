//! What the cards of a session's work share (its plan, its sub-agents, its background work), one
//! above the other over its composer: their frame, and the columns their headers and rows are on,
//! the ones of an [`Item`](crate::Item): a mark [`Space::Lg`] wide, a text, an end.

use std::rc::Rc;

use gpui_kit::component::{ActiveTheme as _, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{App, Div, ElementId, TestSupportExt as _, Window, div};

use crate::theme::ActiveSurfaces as _;
use crate::tokens::{Radius, Space};

/// What folding or unfolding a card does, given the new state.
pub(super) type ToggleHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

/// The card `id`. Its padding is as far from every edge: its header's hover band sits in it,
/// inset as evenly as the kit's other collapsible headers in their list.
pub(super) fn card(
    id: ElementId,
    cx: &App,
) -> impl StatefulInteractiveElement + ParentElement + IntoElement + StyledExt + FluentBuilder + use<> {
    div()
        .id(id)
        .test_support()
        .p(Space::Xs)
        .rounded(Radius::Lg.get(cx))
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.surfaces().inline)
}

/// A line of a card, its parts on the card's columns: a [`mark_slot`], then its text.
pub(super) fn line() -> Div {
    div()
        .flex()
        .items_center()
        .gap(Space::Sm)
        .px(Space::Sm)
        // As the border an item keeps for its outline.
        .border_1()
        .border_color(gpui_kit::transparent_black())
}

/// The column of the marks: a spinner and an icon are not as wide.
pub(super) fn mark_slot(mark: impl IntoElement) -> Div {
    div().flex_shrink_0().w(Space::Lg).flex().justify_center().child(mark)
}

/// A line whose small button's words start where the texts do.
pub(super) fn text_column() -> Div {
    // The columns up to the texts, but for the button's own padding.
    div()
        .flex()
        .pl(Space::Xl)
        .border_l_1()
        .border_color(gpui_kit::transparent_black())
}
