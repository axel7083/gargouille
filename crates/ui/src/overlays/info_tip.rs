//! An ⓘ that says more: what a count or a label leaves out.

use gpui_kit::assets::IconName;
use gpui_kit::component::ThemeStyled as _;
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Role, SharedString, TestSupportExt as _, Window, div};

use crate::keyboard;
use crate::overlays::{Escape, Tip};
use crate::tokens::{Radius, Tone};
use crate::{Icon, IconSize};

/// An ⓘ after a count or a label, muted, with what it leaves out in a tooltip: "1 of them ruled
/// out by your rules".
///
/// A toggletip: one tab stop, a button named by its text. Its tooltip shows while the pointer
/// rests on it and while it has the focus, from the keyboard or a click (touch has no hover);
/// Escape hides it. A click goes no further: a group's title it is in does not fold.
#[derive(Debug, IntoElement)]
pub struct InfoTip {
    id: ElementId,
    text: SharedString,
    size: IconSize,
    show_tip: bool,
    show_focus: bool,
}

impl InfoTip {
    /// An ⓘ saying `text`, at the size of a count.
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            size: IconSize::Sm,
            show_tip: false,
            show_focus: false,
        }
    }

    /// Its size, by the text beside it.
    #[must_use]
    pub fn size(mut self, size: IconSize) -> Self {
        self.size = size;
        self
    }

    /// Shows its tooltip as hover does, without the pointer: for a story.
    #[must_use]
    pub fn show_tip(mut self, show: bool) -> Self {
        self.show_tip = show;
        self
    }

    /// Shows it as the keyboard's focus does, its ring and its tooltip: for a story.
    #[must_use]
    pub fn show_focus(mut self, show: bool) -> Self {
        self.show_focus = show;
        self
    }
}

impl RenderOnce for InfoTip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (focus, ring) = keyboard::tab_stop(&self.id, window, cx);
        let focused = focus.is_focused(window);
        // It holds the keys: its Escape hides its tooltip.
        let escape = window
            .use_keyed_state((self.id.clone(), "escape"), cx, |_, _| Escape::default())
            .read(cx)
            .clone();
        escape.frame();
        let keys = escape.clone();
        let trigger = div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Button)
            .aria_label(self.text.clone())
            .track_focus(&focus)
            .on_key_down(move |event, window, cx| keys.on_key(event, window, cx))
            .flex_shrink_0()
            .flex()
            .items_center()
            .rounded(Radius::Full.get(cx))
            // A click focuses it, which shows its text; it goes no further.
            .on_click(|_, _, cx| cx.stop_propagation())
            .when(ring || self.show_focus, |trigger| trigger.focus_ring_style(window, cx))
            .child(Icon::new(IconName::Info).size(self.size).tone(Tone::Muted));
        Tip::new(self.id, self.text, escape)
            .keyboard(focused || self.show_focus)
            .shown(self.show_tip)
            .wrap(trigger, window, cx)
    }
}
