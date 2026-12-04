use gpui_kit::component::StyledExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Role, SharedString, StyleRefinement, TestSupportExt as _, Window, div};

use crate::theme::ActiveSurfaces as _;
use crate::tokens::Radius;

/// The hover group of every island: what is shown only while the pointer is over its island
/// (a panel's actions) uses `group_hover(ISLAND_GROUP, …)`.
pub const ISLAND_GROUP: &str = "island";

/// A region of the window: the list, an item, a dock. Rounded, without a border, on the window's
/// canvas, a [`Space::Xs`](crate::tokens::Space::Xs) gap from the next one: the Islands look.
#[derive(IntoElement)]
pub struct Island {
    id: ElementId,
    label: SharedString,
    style: StyleRefinement,
    children: Vec<AnyElement>,
}

impl Island {
    /// An empty island; `label` names the region ("Inbox", "Details").
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            style: StyleRefinement::default(),
            children: Vec::new(),
        }
    }
}

impl ParentElement for Island {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for Island {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Island {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .id(self.id)
            .test_support()
            .role(Role::Region)
            .group(ISLAND_GROUP)
            .aria_label(self.label)
            .flex()
            .flex_col()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .bg(cx.surfaces().island)
            .rounded(Radius::Xl.get(cx))
            .refine_style(&self.style)
            .children(self.children)
    }
}

impl std::fmt::Debug for Island {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Island")
            .field("id", &self.id)
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}
