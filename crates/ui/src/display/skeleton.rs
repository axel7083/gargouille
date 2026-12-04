use std::panic::Location;

use gpui_kit::StyleRefinement;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::skeleton::Skeleton as KitSkeleton;
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Role, TestSupportExt as _, Window, div};

use crate::tokens::{Radius, Typography};

/// The shape of something still loading.
///
/// Follows [shadcn-svelte's skeleton](https://www.shadcn-svelte.com/docs/components/skeleton).
#[derive(Debug, IntoElement)]
pub struct Skeleton {
    style: StyleRefinement,
    id: ElementId,
    shape: Shape,
}

#[derive(Debug, Clone, Copy)]
enum Shape {
    Text(Typography),
    Block,
}

impl Skeleton {
    /// A line of text in `step`, as wide as its parent. Its element id is the caller's location.
    #[track_caller]
    #[must_use]
    pub fn text(step: Typography) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: ElementId::CodeLocation(*Location::caller()),
            shape: Shape::Text(step),
        }
    }

    /// A block filling its parent: a picture, a card. Its element id is the caller's location.
    #[track_caller]
    #[must_use]
    pub fn block() -> Self {
        Self {
            style: StyleRefinement::default(),
            id: ElementId::CodeLocation(*Location::caller()),
            shape: Shape::Block,
        }
    }

    /// Replaces the element id.
    #[must_use]
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }
}

impl RenderOnce for Skeleton {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let skeleton = KitSkeleton::new().rounded(Radius::Sm.get(cx));
        (div()
            .id(self.id)
            .test_support()
            .role(Role::ProgressIndicator)
            .w_full()
            .map(|this| match self.shape {
                Shape::Text(step) => this.child(skeleton.h(step.size())),
                Shape::Block => this.h_full().child(skeleton.size_full()),
            }))
        .refine_style(&style)
    }
}

impl Styled for Skeleton {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}
