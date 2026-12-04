use gpui_kit::component::ActiveTheme as _;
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
    warning: bool,
}

impl Progress {
    /// An indeterminate bar until given a value; `label` says what progresses ("Downloading").
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            value: None,
            warning: false,
        }
    }

    /// How far, from 0 to 100.
    #[must_use]
    pub fn value(mut self, value: f32) -> Self {
        self.value = Some(value);
        self
    }

    /// In the theme's warning colour: something nearly full, nearly late.
    #[must_use]
    pub fn warning(mut self, warning: bool) -> Self {
        self.warning = warning;
        self
    }
}

impl RenderOnce for Progress {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let warning = cx.theme().warning;
        let bar = KitProgress::new(self.id)
            .accessibility_label(self.label)
            .when(self.warning, |bar| bar.color(warning));
        match self.value {
            Some(value) => bar.value(value),
            None => bar.loading(true),
        }
    }
}
