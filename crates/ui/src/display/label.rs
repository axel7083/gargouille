use std::panic::Location;

use gpui_kit::component::label::Label as KitLabel;
use gpui_kit::component::{ActiveTheme as _, StyledExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, SharedString, StyleRefinement, Window};

use crate::tokens::{Typography, TypographyExt as _};

/// Text: body text unless given a step of the [`Typography`] scale and a weight
/// (`docs/design.md` lists which use takes which).
///
/// Follows [shadcn-svelte's typography](https://www.shadcn-svelte.com/docs/components/typography).
///
/// ```ignore
/// Label::new(text("item.brief")).typography(Typography::Lg).font_weight(FontWeight::SEMIBOLD)
/// Label::new(text("inbox.updated")).typography(Typography::Sm).muted(true)
/// Label::code(commit.sha)
/// ```
#[derive(Debug, IntoElement)]
pub struct Label {
    id: ElementId,
    text: SharedString,
    step: Typography,
    muted: bool,
    style: StyleRefinement,
}

impl Label {
    /// A label showing `text`. Its element id is the caller's location; give it a stable one
    /// with [`Label::id`] when it is repeated, in a list for example.
    #[track_caller]
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            id: ElementId::CodeLocation(*Location::caller()),
            text: text.into(),
            step: Typography::Md,
            muted: false,
            style: StyleRefinement::default(),
        }
    }

    /// Secondary text: who, when, where from. [`Typography::Sm`], muted.
    #[track_caller]
    pub fn secondary(text: impl Into<SharedString>) -> Self {
        let mut label = Self::new(text);
        label.step = Typography::Sm;
        label.muted = true;
        label
    }

    /// Code or an identifier: a branch, a commit, a variable's name. [`Typography::Mono`], in
    /// the code font the user chose ([`theme::code_font`](crate::theme::code_font)).
    #[track_caller]
    pub fn code(text: impl Into<SharedString>) -> Self {
        let mut label = Self::new(text);
        label.step = Typography::Mono;
        label
    }

    /// Replaces the element id.
    #[must_use]
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    /// In the theme's muted foreground: secondary text.
    #[must_use]
    pub fn muted(mut self, muted: bool) -> Self {
        self.muted = muted;
        self
    }
}

impl Styled for Label {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Label {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        KitLabel::new(self.text)
            .id(self.id)
            .map(|label| match self.step {
                Typography::Mono => label.code_font(cx),
                step => label.typography(step),
            })
            .when(self.muted, |label| label.text_color(muted))
            .refine_style(&self.style)
    }
}
