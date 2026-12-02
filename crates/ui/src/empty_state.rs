use gpui_kit::component::empty::{Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant, EmptyTitle};
use gpui_kit::component::{Icon, IconNamed};
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Role, SharedString, TestSupportExt as _, Window, div};

/// What a place shows when it has nothing: an icon, a title, a sentence on what to do.
///
/// ```ignore
/// EmptyState::new("inbox-empty", IconName::Inbox, "Nothing needs you").description("…")
/// ```
#[derive(IntoElement)]
pub struct EmptyState {
    id: ElementId,
    icon: Icon,
    title: SharedString,
    description: Option<SharedString>,
}

impl EmptyState {
    /// An empty state with an icon and a title.
    pub fn new(id: impl Into<ElementId>, icon: impl IconNamed, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            icon: Icon::new(icon),
            title: title.into(),
            description: None,
        }
    }

    /// The sentence under the title.
    #[must_use]
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }
}

impl RenderOnce for EmptyState {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let mut header = EmptyHeader::new()
            .media(EmptyMedia::new().with_variant(EmptyMediaVariant::Icon).child(self.icon))
            .title(EmptyTitle::new().child(self.title.clone()));
        if let Some(description) = self.description {
            header = header.description(EmptyDescription::new().child(description));
        }
        div()
            .id(self.id)
            .test_support()
            .role(Role::Status)
            .aria_label(self.title)
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(Empty::new().header(header))
    }
}

impl std::fmt::Debug for EmptyState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EmptyState")
            .field("id", &self.id)
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}
