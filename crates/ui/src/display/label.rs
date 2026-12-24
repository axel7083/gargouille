use std::ops::Range;
use std::panic::Location;

use gpui_kit::component::label::Label as KitLabel;
use gpui_kit::component::{ActiveTheme as _, StyledExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Hsla, Role, SharedString, StyleRefinement, TestSupportExt as _, Window, div};

use super::highlighted;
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
    matches: Vec<Range<usize>>,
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
            matches: Vec::new(),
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

    /// The parts of it a search matched, by byte range, in any order: bold, in the accent's text
    /// colour. Its text is then on one line.
    #[must_use]
    pub fn matches(mut self, matches: impl IntoIterator<Item = Range<usize>>) -> Self {
        self.matches = matches.into_iter().collect();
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
        let (step, muted) = (self.step, self.muted.then(|| cx.theme().muted_foreground));
        if self.matches.is_empty() {
            return styled(KitLabel::new(self.text).id(self.id), step, muted, cx)
                .refine_style(&self.style)
                .into_any_element();
        }
        // gpui-kit's label marks a text it finds, not ranges its owner found: drawn as it is, with
        // its role and value.
        let (color, marked) = (cx.theme().foreground, cx.theme().link);
        let label = div()
            .id(self.id)
            .test_support()
            .role(Role::Label)
            .aria_value(self.text.clone())
            .text_color(color)
            .child(highlighted(self.text, &self.matches, marked));
        styled(label, step, muted, cx)
            .refine_style(&self.style)
            .into_any_element()
    }
}

/// `label` in the type `step`, in the `muted` colour if there is one.
fn styled<E: Styled + FluentBuilder>(label: E, step: Typography, muted: Option<Hsla>, cx: &App) -> E {
    label
        .map(|label| match step {
            Typography::Mono => label.code_font(cx),
            step => label.typography(step),
        })
        .when_some(muted, Styled::text_color)
}
