use gpui_kit::component::badge::Badge as KitBadge;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Role, SharedString, TestSupportExt as _, Window, div};

/// A count or a dot on top of something: unread notifications on an icon.
///
/// gpui-kit's badge; shadcn-svelte's badge is a [`Tag`](crate::Tag) here.
#[derive(IntoElement)]
pub struct Badge {
    id: ElementId,
    label: SharedString,
    count: Option<usize>,
    child: Option<AnyElement>,
}

impl Badge {
    /// `count` on top of the child, hidden at zero; `label` says what it counts ("3 unread").
    pub fn count(id: impl Into<ElementId>, count: usize, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            count: Some(count),
            child: None,
        }
    }

    /// A dot on top of the child; `label` says what it means ("New activity").
    pub fn dot(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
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
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let badge = match self.count {
            Some(count) => KitBadge::new().count(count).max(99),
            None => KitBadge::new().dot(),
        };
        div()
            .id(self.id)
            .test_support()
            .role(Role::Status)
            .aria_label(self.label)
            .flex()
            .child(badge.children(self.child))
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
