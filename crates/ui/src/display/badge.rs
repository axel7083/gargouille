use gpui_kit::StyleRefinement;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::StyledExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Role, SharedString, TestSupportExt as _, Window, div, relative};

use crate::tokens::{Space, Typography, TypographyExt as _};

/// Counts above this show as `99+`.
const MAX: usize = 99;

/// A count or a dot on top of something: unread notifications on an icon.
///
/// gpui-kit's name; shadcn-svelte's badge is a [`Tag`](crate::Tag) here. Drawn here rather than
/// by gpui-kit, whose count is in fixed pixels and off centre.
#[derive(IntoElement)]
pub struct Badge {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    count: Option<usize>,
    child: Option<AnyElement>,
}

impl Badge {
    /// `count` on top of the child, hidden at zero; `label` says what it counts ("3 unread").
    pub fn count(id: impl Into<ElementId>, count: usize, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
            count: Some(count),
            child: None,
        }
    }

    /// A dot on top of the child; `label` says what it means ("New activity").
    pub fn dot(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
            count: None,
            child: None,
        }
    }

    /// What it sits on.
    #[must_use]
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.child = Some(child.into_any_element());
        self
    }
}

impl RenderOnce for Badge {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let theme = cx.theme();
        // A ring in the background colour keeps the badge apart from what it sits on.
        let mark = div()
            .absolute()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_2()
            .border_color(theme.background)
            .bg(theme.danger)
            // The background colour reads on red in both themes; `danger_foreground` does not in
            // the dark one.
            .text_color(theme.background);
        let mark = match self.count {
            Some(0) => None,
            Some(count) => {
                let text = if count > MAX {
                    format!("{MAX}+")
                } else {
                    count.to_string()
                };
                Some(
                    // Anchored near the child's right edge, a long count grows outwards.
                    mark.top(Space::Xs.negative())
                        .left(relative(1.))
                        .ml(Space::Md.negative())
                        .min_w(Space::Lg)
                        .h(Space::Lg)
                        .px(Space::Xxs)
                        .typography(Typography::Xs)
                        .child(text),
                )
            }
            None => Some(
                mark.top(Space::Xs.negative())
                    .right(Space::Xs.negative())
                    .size(Space::Md),
            ),
        };
        (div()
            .id(self.id)
            .test_support()
            .role(Role::Status)
            .aria_label(self.label)
            .relative()
            .flex()
            .children(self.child)
            .children(mark))
        .refine_style(&style)
    }
}

impl Styled for Badge {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for Badge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Badge")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("count", &self.count)
            .finish_non_exhaustive()
    }
}
