//! An ⓘ that says more: what a count or a label leaves out.

use gpui_kit::assets::IconName;
use gpui_kit::component::ThemeStyled as _;
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Role, SharedString, TestSupportExt as _, Window, div};

use crate::keyboard;
use crate::overlays::Tip;
use crate::tokens::{Radius, Tone};
use crate::{Icon, IconSize};

/// An ⓘ after a count or a label, muted, with what it leaves out in a tooltip: "1 of them ruled
/// out by your rules".
///
/// One tab stop: the tooltip shows while the pointer rests on it and while the keyboard is on
/// it, and Escape hides it. It is named by its text, an image, not a button: a click does
/// nothing more, and goes no further (a group's title it is in does not fold).
#[derive(Debug, IntoElement)]
pub struct InfoTip {
    id: ElementId,
    text: SharedString,
    size: IconSize,
    show_tip: bool,
}

impl InfoTip {
    /// An ⓘ saying `text`, at the size of a count.
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            size: IconSize::Sm,
            show_tip: false,
        }
    }

    /// Its size, by the text beside it.
    #[must_use]
    pub fn size(mut self, size: IconSize) -> Self {
        self.size = size;
        self
    }

    /// Shows its tooltip without hover or focus: for a story.
    #[must_use]
    pub fn show_tip(mut self, show: bool) -> Self {
        self.show_tip = show;
        self
    }
}

impl RenderOnce for InfoTip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (focus, ring) = keyboard::tab_stop(&self.id, window, cx);
        let trigger = div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Image)
            .aria_label(self.text.clone())
            .track_focus(&focus)
            .flex_shrink_0()
            .flex()
            .items_center()
            .rounded(Radius::Full.get(cx))
            // A click focuses it, and is its own: what it is in does not act on it.
            .on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .when(ring, |trigger| trigger.focus_ring_style(window, cx))
            .child(Icon::new(IconName::Info).size(self.size).tone(Tone::Muted));
        Tip::new(self.id, self.text)
            .keyboard(ring)
            .shown(self.show_tip)
            .wrap(trigger, window, cx)
    }
}
