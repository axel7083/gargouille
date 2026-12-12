use gpui_kit::component::Sizable as _;
use gpui_kit::component::spinner::Spinner as KitSpinner;
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Role, SharedString, TestSupportExt as _, Window, div};

use crate::tokens::{ActiveDensity as _, ControlSize};

/// Something running, for an unknown time. With reduced motion (`App::reduce_motion`) it holds
/// still: the same mark, not turning, and the same name.
///
/// Follows [shadcn-svelte's spinner](https://www.shadcn-svelte.com/docs/components/spinner).
#[derive(Debug, IntoElement)]
pub struct Spinner {
    id: ElementId,
    label: SharedString,
    size: Option<ControlSize>,
}

impl Spinner {
    /// A spinner; `label` says what runs ("Syncing").
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            size: None,
        }
    }

    /// Its size, instead of the density's.
    #[must_use]
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = Some(size);
        self
    }
}

impl RenderOnce for Spinner {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let size = self.size.unwrap_or_else(|| cx.density().size());
        div()
            .id(self.id)
            .test_support()
            .role(Role::ProgressIndicator)
            .aria_label(self.label)
            .flex()
            .child(KitSpinner::new().with_size(size))
    }
}
