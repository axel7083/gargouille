//! What every control a click activates also gives the keyboard: a tab stop, Enter and Space,
//! and a focus ring when focus came from the keyboard (as CSS's `:focus-visible`), the ring
//! gpui-kit's own controls draw.
//!
//! Lists are not built with this: a list is one tab stop and arrows move within it (the
//! listbox pattern of the WAI-ARIA Authoring Practices).

use gpui_kit::component::ThemeStyled as _;
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Entity, FocusHandle, KeyDownEvent, Role, Window};

/// A tab stop of the control `id`: its focus handle, kept with it, and whether the keyboard
/// focused it (a ring shows then, not after a click).
pub(crate) fn tab_stop(id: &ElementId, window: &mut Window, cx: &mut App) -> (FocusHandle, bool) {
    let handle = window.use_keyed_state((id.clone(), "focus"), cx, |_, cx| cx.focus_handle().tab_stop(true));
    let handle = handle.read(cx).clone();
    let ring = handle.is_focused(window) && window.last_input_was_keyboard();
    (handle, ring)
}

/// Whether `event` activates a focused button, disclosure or choice: Enter or Space, once (a
/// held key's repeats do nothing), without a modifier.
pub(crate) fn activates(event: &KeyDownEvent) -> bool {
    pressed(event, &["enter", "space"])
}

/// Whether `event` follows a focused link: Enter only, once, as a link takes no Space (it
/// scrolls).
pub(crate) fn follows(event: &KeyDownEvent) -> bool {
    pressed(event, &["enter"])
}

/// Whether a key down acts on an element of `role`: a link follows on Enter only, anything else
/// activates on Enter or Space.
pub(crate) fn acts(role: Role, event: &KeyDownEvent) -> bool {
    if role == Role::Link {
        follows(event)
    } else {
        activates(event)
    }
}

/// A move in a list: Up, Down, Home, End.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Move {
    Previous,
    Next,
    First,
    Last,
}

/// The move a key down asks of a list, if it is one; a modified key (Ctrl+Home, Cmd+Up) is left
/// to the shortcuts.
pub(crate) fn moves(event: &KeyDownEvent) -> Option<Move> {
    along(event, "up", "down")
}

/// The move a key down asks of a row of controls (tabs): Left, Right, Home, End; a modified key
/// is left to the shortcuts.
pub(crate) fn moves_across(event: &KeyDownEvent) -> Option<Move> {
    along(event, "left", "right")
}

fn along(event: &KeyDownEvent, previous: &str, next: &str) -> Option<Move> {
    if event.keystroke.modifiers.modified() {
        return None;
    }
    match event.keystroke.key.as_str() {
        key if key == previous => Some(Move::Previous),
        key if key == next => Some(Move::Next),
        "home" => Some(Move::First),
        "end" => Some(Move::Last),
        _ => None,
    }
}

impl Move {
    /// The place it goes to among `count`, from `at`.
    pub(crate) fn from(self, at: usize, count: usize) -> usize {
        let last = count.saturating_sub(1);
        match self {
            Self::Previous => at.min(last).saturating_sub(1),
            Self::Next => (at + 1).min(last),
            Self::First => 0,
            Self::Last => last,
        }
    }
}

/// Whether `event` closes what has the focus (a tab): Delete, once, without a modifier. On macOS
/// also the key a laptop labels Delete, which sends Backspace.
pub(crate) fn deletes(event: &KeyDownEvent) -> bool {
    if cfg!(target_os = "macos") {
        pressed(event, &["delete", "backspace"])
    } else {
        pressed(event, &["delete"])
    }
}

fn pressed(event: &KeyDownEvent, keys: &[&str]) -> bool {
    let keystroke = &event.keystroke;
    !event.is_held && !keystroke.modifiers.modified() && keys.contains(&keystroke.key.as_str())
}

/// Makes `element` the control of a disclosure (WAI-ARIA) of what `open` says: a click, Enter or
/// Space shows or hides it; a tab stop, with its ring when the keyboard focused it.
pub(crate) fn disclosure<E>(element: E, open: &Entity<bool>, id: &ElementId, window: &mut Window, cx: &mut App) -> E
where
    E: StatefulInteractiveElement + ParentElement + Styled,
{
    let open = open.clone();
    toggling(
        element,
        id,
        move |cx| {
            open.update(cx, |open, cx| {
                *open = !*open;
                cx.notify();
            });
        },
        window,
        cx,
    )
}

/// Makes `element` a control that `toggle` acts for: a click, Enter or Space; a tab stop, with
/// its ring when the keyboard focused it. For a disclosure whose state is not a plain flag.
pub(crate) fn toggling<E>(
    element: E,
    id: &ElementId,
    toggle: impl Fn(&mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> E
where
    E: StatefulInteractiveElement + ParentElement + Styled,
{
    let (focus, ring) = tab_stop(id, window, cx);
    let toggle = std::rc::Rc::new(toggle);
    let key = toggle.clone();
    let element = element
        .track_focus(&focus)
        .on_click(move |_, _, cx| toggle(cx))
        .on_key_down(move |event, _, cx| {
            if activates(event) {
                cx.stop_propagation();
                key(cx);
            }
        });
    if ring {
        element.focus_ring_style(window, cx)
    } else {
        element
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::Keystroke;

    use super::*;

    fn key(source: &'static str, is_held: bool) -> KeyDownEvent {
        KeyDownEvent {
            keystroke: Keystroke::parse(source).expect("a keystroke"),
            is_held,
            prefer_character_input: false,
        }
    }

    #[test]
    fn enter_and_space_activate_once_and_a_link_takes_enter_only() {
        assert!(activates(&key("enter", false)));
        assert!(activates(&key("space", false)));
        assert!(!activates(&key("enter", true)), "a held key's repeats do nothing");
        assert!(!activates(&key("ctrl-enter", false)), "nor a modified key");
        assert!(!activates(&key("a", false)));
        assert!(follows(&key("enter", false)));
        assert!(!follows(&key("space", false)), "a link takes no Space");
        assert!(!follows(&key("enter", true)));
        assert!(acts(Role::Link, &key("enter", false)));
        assert!(!acts(Role::Link, &key("space", false)));
        assert!(acts(Role::Button, &key("space", false)));
        assert_eq!(moves(&key("down", false)), Some(Move::Next));
        assert_eq!(moves(&key("home", false)), Some(Move::First));
        assert_eq!(moves(&key("ctrl-home", false)), None, "a shortcut, not a move");
    }
}
