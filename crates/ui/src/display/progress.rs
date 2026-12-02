use gpui_kit::component::progress::Progress as KitProgress;
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, SharedString, Window};

/// How far something has got, as a bar.
///
/// Follows [shadcn-svelte's progress](https://www.shadcn-svelte.com/docs/components/progress).
#[derive(Debug, IntoElement)]
pub struct Progress {
    id: ElementId,
    label: SharedString,
    value: Option<f32>,
}

impl Progress {
    /// An indeterminate bar until given a value; `label` says what progresses ("Downloading").
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            value: None,
        }
    }

    /// How far, from 0 to 100.
    #[must_use]
    pub fn value(mut self, value: f32) -> Self {
        self.value = Some(value);
        self
    }
}

impl RenderOnce for Progress {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let bar = KitProgress::new(self.id).accessibility_label(self.label);
        match self.value {
            Some(value) => bar.value(value),
            None => bar.loading(true),
        }
    }
}
