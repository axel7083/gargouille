use gpui_kit::component::{ActiveTheme as _, StyledExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Role, SharedString, StyleRefinement, TestSupportExt as _, Window, div};

use crate::tokens::{Radius, Space};

/// A bordered surface that groups related content.
///
/// ```ignore
/// Card::new("brief").label("Brief").child(Label::secondary("Written by the agent"))
/// ```
#[derive(IntoElement)]
pub struct Card {
    id: ElementId,
    label: Option<SharedString>,
    style: StyleRefinement,
    children: Vec<AnyElement>,
}

impl Card {
    /// A card with the given element id.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            label: None,
            style: StyleRefinement::default(),
            children: Vec::new(),
        }
    }

    /// The name assistive technology announces for the card.
    #[must_use]
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }
}

impl ParentElement for Card {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for Card {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Card {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .id(self.id)
            .test_support()
            .role(Role::Group)
            .when_some(self.label, StatefulInteractiveElement::aria_label)
            .flex()
            .flex_col()
            .gap(Space::Sm)
            .p(Space::Lg)
            .bg(theme.background)
            .text_color(theme.foreground)
            .border_1()
            .border_color(theme.border)
            .rounded(Radius::Lg.get(cx))
            .refine_style(&self.style)
            .children(self.children)
    }
}

impl std::fmt::Debug for Card {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Card")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("children", &self.children.len())
            .finish_non_exhaustive()
    }
}
