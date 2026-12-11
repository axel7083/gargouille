use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::component::{StyledExt as _, ThemeStyled as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, FontWeight, Rems, Role, SharedString, TestSupportExt as _,
    Window, div,
};

use crate::tokens::{ControlSize, Radius, Space};
use crate::{Button, ButtonVariant, IconName, Label};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// Its padding, and the room between its lines.
const PADDING: Space = Space::Xs;
/// How tall each of its lines is: how many with the ×, what to do with them.
const LINES: [ControlSize; 2] = [ControlSize::Sm, ControlSize::Md];
/// The room around it over its list's foot.
const INSET: Space = Space::Sm;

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
    primary: Option<Button>,
    /// The handle its focus is tracked by, and the list's, which takes it back after the ×.
    within: Option<(FocusHandle, FocusHandle)>,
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
            primary: None,
            within: None,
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

    /// One of its secondary actions (a [`Button`], a [`DropdownMenu`](crate::DropdownMenu)), in
    /// order, at their width.
    #[must_use]
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }

    /// Its primary action, last ("Start a session with 3 items"): it takes what is left of the
    /// line, its label shortened (…) where the bar is narrow, the side panel's width.
    #[must_use]
    pub fn primary(mut self, action: Button) -> Self {
        self.primary = Some(action);
        self
    }

    /// Tracks its focus by `within`, and gives it back to the `list` once its × cleared the
    /// rows: the bar goes, the keys stay where they were.
    #[must_use]
    pub(crate) fn focus_within(mut self, within: &FocusHandle, list: &FocusHandle) -> Self {
        self.within = Some((within.clone(), list.clone()));
        self
    }

    /// What its list leaves under its last row: its two lines, its padding, and the room around
    /// it, from the tokens (its border within the room).
    #[must_use]
    pub(crate) fn room() -> Rems {
        let lines: f32 = LINES.iter().map(|line| line.height().0).sum();
        Rems(2. * PADDING.rems().0 + lines + PADDING.rems().0 + 2. * INSET.rems().0)
    }

    /// How far from its list's edges it floats.
    pub(crate) fn inset() -> Space {
        INSET
    }
}

impl RenderOnce for SelectionBar {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        let id = self.id;
        let list = self.within.as_ref().map(|(_, list)| list.clone());
        let clear = self.clear.map(|(label, handler)| {
            Button::icon((id.clone(), "clear"), IconName::Close, label)
                .variant(ButtonVariant::Ghost)
                .size(LINES[0])
                .on_click(move |event, window, cx| {
                    handler(event, window, cx);
                    // The × goes with the bar: the keys go back to the list.
                    if let Some(list) = &list {
                        window.focus(list, cx);
                    }
                })
        });
        (div()
            .id(id.clone())
            .test_support()
            .role(Role::Toolbar)
            .aria_label(self.label.clone())
            .when_some(self.within.map(|(within, _)| within), |bar, within| {
                bar.track_focus(&within)
            })
            .popover_style(cx)
            .rounded(Radius::Lg.get(cx))
            .flex()
            .flex_col()
            .gap(PADDING)
            .p(PADDING)
            // How many, and the × at the top right.
            .child(
                div()
                    .h(LINES[0].height())
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(Space::Xs)
                    .pl(Space::Sm)
                    // A status: a change of the count is said.
                    .child(
                        div().id((id.clone(), "status")).role(Role::Status).min_w_0().child(
                            Label::new(self.label)
                                .id((id.clone(), "count"))
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate(),
                        ),
                    )
                    .children(clear),
            )
            // What to do with them, the primary one last.
            .child(
                div()
                    .h(LINES[1].height())
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(Space::Xs)
                    .children(self.actions)
                    .children(self.primary.map(|primary| primary.flex_shrink(1.).min_w_0())),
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
