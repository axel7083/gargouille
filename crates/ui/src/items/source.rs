use gpui_kit::component::{Icon, IconNamed};
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Role, SharedString, TestSupportExt as _, Window, div};

use gargouille_model::SourceIdentity;

use crate::assets::source_mark;
use crate::theme::source_color;
use crate::tokens::{ControlSize, Space};

/// A source's mark, its path in the assets.
pub(super) struct Mark(pub(super) SharedString);

impl IconNamed for Mark {
    fn path(self) -> SharedString {
        self.0
    }
}

/// A source's mark, in its colour: where something comes from, at a glance. The source is data
/// ([`SourceIdentity`]): nothing here knows one by name.
#[derive(Debug, IntoElement)]
pub struct SourceMark {
    id: ElementId,
    source: SourceIdentity,
    size: ControlSize,
}

impl SourceMark {
    /// The mark of `source`, small.
    pub fn new(id: impl Into<ElementId>, source: SourceIdentity) -> Self {
        Self {
            id: id.into(),
            source,
            size: ControlSize::Sm,
        }
    }

    /// Its size: `Sm` beside text, `Md` and `Lg` as a heading's.
    #[must_use]
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }
}

impl RenderOnce for SourceMark {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = source_color(&self.source, cx);
        let side = match self.size {
            ControlSize::Sm => Space::Md,
            ControlSize::Md => Space::Lg,
            ControlSize::Lg => Space::Xl,
        };
        div()
            .id(self.id)
            .test_support()
            .role(Role::Image)
            .aria_label(self.source.name)
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .child(Icon::new(Mark(source_mark(&self.source))).size(side).text_color(color))
    }
}
