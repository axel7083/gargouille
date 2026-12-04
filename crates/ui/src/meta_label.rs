use std::panic::Location;

use gpui_kit::component::label::Label;
use gpui_kit::component::{ActiveTheme as _, StyledExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, SharedString, StyleRefinement, Window};

use crate::tokens::{Typography, TypographyExt as _};

/// Secondary text about something: who wrote it, when, where it comes from.
///
/// [`Typography::Sm`], in the theme's muted foreground.
#[derive(Debug, IntoElement)]
pub struct MetaLabel {
    id: ElementId,
    text: SharedString,
    style: StyleRefinement,
}

impl MetaLabel {
    /// A label showing `text`. Its element id is the caller's location; give it a stable one
    /// with [`MetaLabel::id`] when it is repeated, in a list for example.
    #[track_caller]
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            id: ElementId::CodeLocation(*Location::caller()),
            text: text.into(),
            style: StyleRefinement::default(),
        }
    }

    /// Replaces the element id.
    #[must_use]
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }
}

impl Styled for MetaLabel {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for MetaLabel {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        Label::new(self.text)
            .id(self.id)
            .typography(Typography::Sm)
            .text_color(cx.theme().muted_foreground)
            .refine_style(&self.style)
    }
}
