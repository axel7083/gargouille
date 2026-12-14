//! What every control a click activates also gives the keyboard: a tab stop, Enter and Space,
//! and a focus ring when focus came from the keyboard (as CSS's `:focus-visible`), the ring
//! gpui-kit's own controls draw.
//!
//! Enter and Space come from gpui: it clicks the focused control as the key comes up, once, not
//! a held key's repeats. A control acts in its click handler only; handling the keys as well
//! would act twice (on the key down, then on its click). A link ignores the click of Space
//! ([`clicks`]): Space scrolls.
//!
//! Lists are not built with this: a list is one tab stop and arrows move within it (the
//! listbox pattern of the WAI-ARIA Authoring Practices).

use gpui_kit::component::ThemeStyled as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, ElementId, Entity, FocusHandle, KeyDownEvent, KeyboardButton, KeyboardClickEvent, Role, Window,
};

/// Controls quiet until wanted (a row's actions, a comment's Reply): unless `shown` (the focus
/// is in their owner), transparent until the pointer is over their hover `group`. Transparent,
/// not hidden: a hidden element is not painted, so not a tab stop, and the focus could never
/// reach them to show them.
pub(crate) fn quiet_until_hovered<E: Styled + InteractiveElement>(
    controls: E,
    group: impl Into<gpui_kit::SharedString>,
    shown: bool,
) -> E {
    if shown {
        controls
    } else {
        controls.opacity(0.).group_hover(group, |style| style.opacity(1.))
    }
}

/// What stands in for quiet controls until they are wanted (a tab's status dot, in its close
/// button's place): hidden while `wanted` (the focus is in their owner) or the pointer is over
/// their hover `group`, the controls then showing instead.
pub(crate) fn gives_way_on_hover<E: Styled + InteractiveElement>(
    stand_in: E,
    group: impl Into<gpui_kit::SharedString>,
    wanted: bool,
) -> E {
    if wanted {
        stand_in.opacity(0.)
    } else {
        stand_in.group_hover(group, |style| style.opacity(0.))
    }
}

/// A tab stop of the control `id`: its focus handle, kept with it, and whether the keyboard
/// focused it (a ring shows then, not after a click).
pub(crate) fn tab_stop(id: &ElementId, window: &mut Window, cx: &mut App) -> (FocusHandle, bool) {
    let handle = window.use_keyed_state((id.clone(), "focus"), cx, |_, cx| cx.focus_handle().tab_stop(true));
    let handle = handle.read(cx).clone();
    let ring = handle.is_focused(window) && window.last_input_was_keyboard();
    (handle, ring)
}

/// One entry of a group the keyboard goes through with the arrows, the group one tab stop (the
/// roving tab index of the WAI-ARIA Authoring Practices): its focus handle, kept with it, and
/// all of the group's, to move to.
#[derive(Clone)]
pub(crate) struct Roving {
    handles: std::rc::Rc<Vec<FocusHandle>>,
    index: usize,
    stop: usize,
    across: bool,
}

impl Roving {
    /// The entries `ids` of a group, the tab stop on the one focused, else `current` (where the
    /// user is), else the first.
    pub(crate) fn group(ids: &[ElementId], current: Option<usize>, window: &mut Window, cx: &mut App) -> Vec<Self> {
        let handles: Vec<FocusHandle> = ids
            .iter()
            .map(|id| {
                let handle = window.use_keyed_state((id.clone(), "focus"), cx, |_, cx| cx.focus_handle());
                handle.read(cx).clone()
            })
            .collect();
        let stop = handles
            .iter()
            .position(|handle| handle.is_focused(window))
            .or(current.filter(|at| *at < handles.len()))
            .unwrap_or(0);
        let handles = std::rc::Rc::new(handles);
        (0..handles.len())
            .map(|index| Self {
                handles: handles.clone(),
                index,
                stop,
                across: false,
            })
            .collect()
    }

    /// A group laid out in rows that wrap (a grid of choices): Left and Right move as Up and
    /// Down do.
    pub(crate) fn across(mut self) -> Self {
        self.across = true;
        self
    }

    /// Makes `element` this entry: focusable, the group's tab stop if it is the one, Up, Down,
    /// Home and End moving the focus in the group; its ring when the keyboard focused it.
    pub(crate) fn apply<E>(self, element: E, window: &mut Window, cx: &mut App) -> E
    where
        E: InteractiveElement + ParentElement + Styled,
    {
        let handle = self.handles[self.index].clone();
        let ring = handle.is_focused(window) && window.last_input_was_keyboard();
        let (handles, index, across) = (self.handles, self.index, self.across);
        let element =
            element
                .track_focus(&handle.tab_stop(index == self.stop))
                .on_key_down(move |event, window, cx| {
                    let to = moves(event).or_else(|| if across { moves_across(event) } else { None });
                    if let Some(to) = to {
                        cx.stop_propagation();
                        window.focus(&handles[to.from(index, handles.len())], cx);
                    }
                });
        if ring {
            element.focus_ring_style(window, cx)
        } else {
            element
        }
    }
}

/// Whether `event` activates a focused button, disclosure or choice: Enter or Space, once (a
/// held key's repeats do nothing), without a modifier.
pub(crate) fn activates(event: &KeyDownEvent) -> bool {
    pressed(event, &["enter", "space"])
}

/// Whether a click acts on an element of `role`: a link follows a click or Enter, not Space
/// (which scrolls); anything else acts on any click.
pub(crate) fn clicks(role: Role, event: &ClickEvent) -> bool {
    role != Role::Link || !from_space(event)
}

/// Whether a click is gpui's for Space on the focused control.
fn from_space(event: &ClickEvent) -> bool {
    matches!(
        event,
        ClickEvent::Keyboard(KeyboardClickEvent {
            button: KeyboardButton::Space,
            ..
        })
    )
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

/// What a move with a modifier does in a list where several can be chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Along {
    /// Shift: the rows chosen run from where it started to where it goes.
    Extend,
    /// The secondary key (Ctrl, Cmd): only the focus moves, the rows chosen stay.
    Focus,
}

/// Which of Shift and the secondary key (Ctrl, Cmd) `modifiers` hold, if they hold nothing
/// else: what a click or a move does in a list where several can be chosen.
pub(crate) fn choosing_modifiers(modifiers: gpui_kit::Modifiers, cx: &App) -> (bool, bool) {
    let secondary = gpui_kit::Modifiers::secondary_key(cx);
    let shift = gpui_kit::Modifiers::shift();
    let both = gpui_kit::Modifiers {
        shift: true,
        ..secondary
    };
    if modifiers == shift {
        (true, false)
    } else if modifiers == secondary {
        (false, true)
    } else if modifiers == both {
        (true, true)
    } else {
        (false, false)
    }
}

/// The move a key down asks of a list where several can be chosen, with Shift (and maybe the
/// secondary key) or the secondary key (Ctrl, Cmd) alone, if it is one.
pub(crate) fn moves_along(event: &KeyDownEvent, cx: &App) -> Option<(Move, Along)> {
    let along = match choosing_modifiers(event.keystroke.modifiers, cx) {
        (true, _) => Along::Extend,
        (false, true) => Along::Focus,
        (false, false) => return None,
    };
    let unmodified = KeyDownEvent {
        keystroke: gpui_kit::Keystroke {
            modifiers: gpui_kit::Modifiers::none(),
            ..event.keystroke.clone()
        },
        ..event.clone()
    };
    moves(&unmodified).map(|step| (step, along))
}

/// Whether a key down toggles the focused row of a list where several can be chosen (Space), or
/// chooses the rows from where a range starts to it (Shift+Space: `true`), as the WAI-ARIA
/// listbox's recommended keys.
pub(crate) fn toggles(event: &KeyDownEvent) -> Option<bool> {
    if event.keystroke.key != "space" {
        return None;
    }
    let modifiers = event.keystroke.modifiers;
    if modifiers == gpui_kit::Modifiers::none() {
        Some(false)
    } else if modifiers == gpui_kit::Modifiers::shift() {
        Some(true)
    } else {
        None
    }
}

/// Whether a key down chooses every row of a list where several can be chosen: Ctrl/Cmd+A.
pub(crate) fn chooses_all(event: &KeyDownEvent, cx: &App) -> bool {
    event.keystroke.key == "a" && event.keystroke.modifiers == gpui_kit::Modifiers::secondary_key(cx)
}

/// Whether a key down is Escape, unmodified.
pub(crate) fn cancels(event: &KeyDownEvent) -> bool {
    pressed(event, &["escape"])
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

/// Whether `event` sends what is being written in a form (a comment, an answer): Ctrl+Enter, or
/// Cmd+Enter on macOS. Plain Enter starts a line.
pub(crate) fn sends(event: &KeyDownEvent, cx: &App) -> bool {
    event.keystroke.key == "enter" && event.keystroke.modifiers.secondary(cx)
}

/// The shortcut of [`sends`] on this platform, to show beside the button it presses.
pub(crate) fn send_shortcut(cx: &App) -> gpui_kit::Keystroke {
    let mut keystroke = gpui_kit::Keystroke::parse("enter").expect("a valid keystroke");
    keystroke.modifiers = gpui_kit::Modifiers::secondary_key(cx);
    keystroke
}

/// Whether `event` removes what has the focus (a tag): Backspace or Delete, once, without a
/// modifier.
pub(crate) fn removes(event: &KeyDownEvent) -> bool {
    pressed(event, &["backspace", "delete"])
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
        move |_, cx| {
            open.update(cx, |open, cx| {
                *open = !*open;
                cx.notify();
            });
        },
        window,
        cx,
    )
}

/// Makes `element` a control that `toggle` acts for: a click, Enter or Space (gpui's click); a tab stop, with
/// its ring when the keyboard focused it. For a disclosure whose state is not a plain flag.
pub(crate) fn toggling<E>(
    element: E,
    id: &ElementId,
    toggle: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> E
where
    E: StatefulInteractiveElement + ParentElement + Styled,
{
    let (focus, ring) = tab_stop(id, window, cx);
    // A click, and Enter or Space on the focused control: gpui clicks it as the key comes up.
    let element = element
        .track_focus(&focus)
        .on_click(move |_, window, cx| toggle(window, cx));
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
    fn enter_and_space_activate_once_and_a_link_ignores_space() {
        assert!(activates(&key("enter", false)));
        assert!(activates(&key("space", false)));
        assert!(!activates(&key("enter", true)), "a held key's repeats do nothing");
        assert!(!activates(&key("ctrl-enter", false)), "nor a modified key");
        assert!(!activates(&key("a", false)));
        let click = |button| {
            ClickEvent::Keyboard(KeyboardClickEvent {
                button,
                ..Default::default()
            })
        };
        assert!(clicks(Role::Link, &click(KeyboardButton::Enter)));
        assert!(
            !clicks(Role::Link, &click(KeyboardButton::Space)),
            "a link takes no Space"
        );
        assert!(clicks(Role::Button, &click(KeyboardButton::Space)));
        assert!(clicks(Role::Link, &ClickEvent::default()), "nor anything else");
        assert_eq!(moves(&key("down", false)), Some(Move::Next));
        assert_eq!(moves(&key("home", false)), Some(Move::First));
        assert_eq!(moves(&key("ctrl-home", false)), None, "a shortcut, not a move");
    }
}
