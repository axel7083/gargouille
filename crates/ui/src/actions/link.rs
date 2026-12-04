use gpui_kit::StyleRefinement;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::link::Link as KitLink;
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Role, SharedString, TestSupportExt as _, Window, div};

/// A link out of the app: a web page, documentation. Inside the app, use a [`Button`](crate::Button).
///
/// Follows [shadcn-svelte's link button](https://www.shadcn-svelte.com/docs/components/button#link).
#[derive(Debug, IntoElement)]
pub struct Link {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    href: SharedString,
}

impl Link {
    /// A link showing `label`, opening `href` in the browser.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, href: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
            href: href.into(),
        }
    }
}

impl RenderOnce for Link {
    fn render(mut self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        (div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Link)
            .aria_label(self.label.clone())
            .child(KitLink::new((self.id, "link")).href(self.href).child(self.label)))
        .refine_style(&style)
    }
}

impl Styled for Link {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}
