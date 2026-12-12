use gpui_kit::component::kbd::Kbd as KitKbd;
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Keystroke, Role, SharedString, TestSupportExt as _, Window, div};

/// A keyboard shortcut, written the way the platform writes it (`Ctrl+K`, `⌘K`).
///
/// Follows [shadcn-svelte's kbd](https://www.shadcn-svelte.com/docs/components/kbd).
#[derive(Debug, IntoElement)]
pub struct Kbd {
    id: ElementId,
    keystroke: Keystroke,
}

impl Kbd {
    /// The shortcut `keystroke`.
    pub fn new(id: impl Into<ElementId>, keystroke: Keystroke) -> Self {
        Self {
            id: id.into(),
            keystroke,
        }
    }

    /// What `keystroke` is called: its accessible name, written as the platform writes it.
    pub(crate) fn name(keystroke: &Keystroke) -> SharedString {
        KitKbd::format(keystroke).into()
    }
}

impl RenderOnce for Kbd {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        div()
            .id(self.id)
            .test_support()
            .role(Role::Label)
            .aria_label(Self::name(&self.keystroke))
            .child(KitKbd::new(self.keystroke))
    }
}
