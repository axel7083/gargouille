//! What the cards of a session's work share (its plan, its sub-agents, its background work), one
//! above the other over its composer: their frame, and the columns their headers and rows are on,
//! the ones of an [`Item`](crate::Item): a mark [`Space::Lg`] wide, a text, an end.

use std::rc::Rc;

use gpui_kit::component::{ActiveTheme as _, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{App, Div, ElementId, Rems, TestSupportExt as _, Window, canvas, div};

use crate::theme::ActiveSurfaces as _;
use crate::tokens::{Radius, Space, Width};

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
        // What measures it is as large as it is.
        .relative()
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

/// How wide the bars of the card `id` are, the same for all of them so that they line up: by how
/// wide the card was last drawn. With it, what measures the card, to put in it.
pub(super) fn bar_width(id: &ElementId, window: &mut Window, cx: &mut App) -> (Rems, impl IntoElement + use<>) {
    let narrow = window.use_keyed_state((id.clone(), "narrow"), cx, |_, _| false);
    let is_narrow = *narrow.read(cx);
    let width = if is_narrow {
        Width::PlanBarNarrow
    } else {
        Width::PlanBar
    };
    let measure = canvas(
        move |bounds, window, cx| {
            let now = bounds.size.width < Width::WorkCard.rems().to_pixels(window.rem_size());
            if now != is_narrow {
                // Once this frame is drawn: the next one has the other width.
                window.defer(cx, move |_, cx| {
                    narrow.update(cx, |narrow, cx| {
                        *narrow = now;
                        cx.notify();
                    });
                });
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0();
    (width.rems(), measure)
}
