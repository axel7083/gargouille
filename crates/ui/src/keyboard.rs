//! What every control a click activates also gives the keyboard: a tab stop, Enter and Space,
//! and a focus ring when focus came from the keyboard (as CSS's `:focus-visible`), the ring
//! gpui-kit's own controls draw.
//!
//! Lists are not built with this: a list is one tab stop and arrows move within it (the
//! listbox pattern of the WAI-ARIA Authoring Practices).

use gpui_kit::component::ThemeStyled as _;
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Entity, FocusHandle, KeyDownEvent, Window};

/// A tab stop of the control `id`: its focus handle, kept with it, and whether the keyboard
/// focused it (a ring shows then, not after a click).
pub(crate) fn tab_stop(id: &ElementId, window: &mut Window, cx: &mut App) -> (FocusHandle, bool) {
    let handle = window.use_keyed_state((id.clone(), "focus"), cx, |_, cx| cx.focus_handle().tab_stop(true));
    let handle = handle.read(cx).clone();
    let ring = handle.is_focused(window) && window.last_input_was_keyboard();
    (handle, ring)
}

/// Whether `event` activates a focused control: Enter or Space, without a modifier.
pub(crate) fn activates(event: &KeyDownEvent) -> bool {
    let keystroke = &event.keystroke;
    !keystroke.modifiers.modified() && matches!(keystroke.key.as_str(), "enter" | "space")
}

/// Makes `element` the control of a disclosure (WAI-ARIA): a click, Enter or Space shows or
/// hides what `open` says; a tab stop, with its ring when the keyboard focused it.
pub(crate) fn disclosure<E>(element: E, open: &Entity<bool>, id: &ElementId, window: &mut Window, cx: &mut App) -> E
where
    E: StatefulInteractiveElement + ParentElement + Styled,
{
    let (focus, ring) = tab_stop(id, window, cx);
    let (click, key) = (open.clone(), open.clone());
    let element = element
        .track_focus(&focus)
        .on_click(move |_, _, cx| toggle(&click, cx))
        .on_key_down(move |event, _, cx| {
            if activates(event) {
                cx.stop_propagation();
                toggle(&key, cx);
            }
        });
    if ring {
        element.focus_ring_style(window, cx)
    } else {
        element
    }
}

fn toggle(open: &Entity<bool>, cx: &mut App) {
    open.update(cx, |open, cx| {
        *open = !*open;
        cx.notify();
    });
}
