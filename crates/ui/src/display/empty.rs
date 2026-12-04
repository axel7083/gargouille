use gpui_kit::StyleRefinement;
use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::empty::{
    Empty as KitEmpty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant, EmptyTitle,
};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Role, SharedString, TestSupportExt as _, Window, div};

/// A place with nothing in it: what it is for, and what to do about it.
///
/// Follows [shadcn-svelte's empty](https://www.shadcn-svelte.com/docs/components/empty).
#[derive(IntoElement)]
pub struct Empty {
    style: StyleRefinement,
    id: ElementId,
    icon: IconName,
    title: SharedString,
    description: Option<SharedString>,
    action: Option<AnyElement>,
}

impl Empty {
    /// An empty place showing `icon` and `title`; the title is its accessible name.
    pub fn new(id: impl Into<ElementId>, icon: IconName, title: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            icon,
            title: title.into(),
            description: None,
            action: None,
        }
    }

    /// A sentence under the title.
    #[must_use]
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// What to do about it: a [`Button`](crate::Button).
    #[must_use]
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.action = Some(action.into_any_element());
        self
    }
}

impl RenderOnce for Empty {
    fn render(mut self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let mut header = EmptyHeader::new()
            .media(
                EmptyMedia::new()
                    .with_variant(EmptyMediaVariant::Icon)
                    .child(Icon::new(self.icon)),
            )
            .title(EmptyTitle::new().child(self.title.clone()));
        if let Some(description) = self.description {
            header = header.description(EmptyDescription::new().child(description));
        }
        let mut empty = KitEmpty::new().header(header);
        if let Some(action) = self.action {
            empty = empty.content(EmptyContent::new().child(action));
        }
        (div()
            .id(self.id)
            .test_support()
            .role(Role::Status)
            .aria_label(self.title)
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(empty))
        .refine_style(&style)
    }
}

impl Styled for Empty {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for Empty {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Empty")
            .field("id", &self.id)
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}
