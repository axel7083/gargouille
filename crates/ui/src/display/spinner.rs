use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::spinner::Spinner as KitSpinner;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Role, SharedString, TestSupportExt as _, Window, div};

use crate::tokens::{ActiveDensity as _, ControlSize, Space};

/// Something running, for an unknown time.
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

/// Work running on something, quietly: a small [`Spinner`], or a still dot when the user asked
/// for less motion. Named `label` either way, `{id}-spinner` or `{id}-dot` inside it.
pub(crate) fn running(id: ElementId, label: SharedString, cx: &App) -> AnyElement {
    if cx.reduce_motion() {
        let muted = cx.theme().muted_foreground;
        let dot = ElementId::Name(format!("{id}-dot").into());
        div()
            .id(id)
            .test_support()
            .role(Role::ProgressIndicator)
            .aria_label(label)
            .flex()
            .items_center()
            .child(div().id(dot).test_support().size(Space::Sm).rounded_full().bg(muted))
            .into_any_element()
    } else {
        let spinner = ElementId::Name(format!("{id}-spinner").into());
        div()
            .id(id)
            .flex()
            .child(Spinner::new(spinner, label).size(ControlSize::Sm))
            .into_any_element()
    }
}
