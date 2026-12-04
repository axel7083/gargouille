use std::panic::Location;

use gpui_kit::StyleRefinement;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::separator::Separator as KitSeparator;
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Role, SharedString, TestSupportExt as _, Window, div};

/// A line between groups of things, with an optional word in it.
///
/// Follows [shadcn-svelte's separator](https://www.shadcn-svelte.com/docs/components/separator).
#[derive(Debug, IntoElement)]
pub struct Separator {
    style: StyleRefinement,
    id: ElementId,
    vertical: bool,
    label: Option<SharedString>,
}

impl Separator {
    /// A horizontal line. Its element id is the caller's location.
    #[track_caller]
    #[must_use]
    pub fn horizontal() -> Self {
        Self {
            style: StyleRefinement::default(),
            id: ElementId::CodeLocation(*Location::caller()),
            vertical: false,
            label: None,
        }
    }

    /// A vertical line. Its element id is the caller's location.
    #[track_caller]
    #[must_use]
    pub fn vertical() -> Self {
        Self {
            vertical: true,
            ..Self::horizontal()
        }
    }

    /// Replaces the element id: separators drawn in a loop or by one helper need their own.
    #[must_use]
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    /// A word in the middle of the line ("or").
    #[must_use]
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }
}

impl RenderOnce for Separator {
    fn render(mut self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let line = if self.vertical {
            KitSeparator::vertical()
        } else {
            KitSeparator::horizontal()
        };
        (div()
            .id(self.id)
            .test_support()
            .role(Role::Splitter)
            .when_some(self.label.clone(), StatefulInteractiveElement::aria_label)
            .flex()
            .when(self.vertical, |this| this.h_full())
            .when(!self.vertical, |this| this.w_full())
            .child(
                match self.label {
                    Some(label) => line.label(label),
                    None => line,
                }
                .when(self.vertical, |line| line.h_full())
                .when(!self.vertical, |line| line.w_full()),
            ))
        .refine_style(&style)
    }
}

impl Styled for Separator {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}
