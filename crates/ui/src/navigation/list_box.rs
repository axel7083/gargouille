use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::component::StyledExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, FocusHandle, Role, SharedString, TestSupportExt as _, Window, div};

use crate::keyboard::{self, Move};

type SelectHandler = Rc<dyn Fn(&usize, &mut Window, &mut App)>;

/// A list the keyboard moves a selection through, as the WAI-ARIA
/// [listbox](https://www.w3.org/WAI/ARIA/apg/patterns/listbox/) with the selection following the
/// focus: one tab stop; Up, Down, Home and End select the previous, next, first or last option;
/// Enter or Space select the one selected again. Modified keys are left to the shortcuts.
///
/// It holds what draws the options (rows, a virtual list) and knows only how many there are. Its
/// owner keeps the selection and the focus handle ([`ListBox::focus`]; without one, the list takes
/// no keys): the option selected is the one the keys are on, highlighted while
/// [`ListBox::shows_focus`] ([`Item::highlighted`](crate::Item::highlighted)).
#[derive(IntoElement)]
pub struct ListBox {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    focus: Option<FocusHandle>,
    count: usize,
    selected: Option<usize>,
    on_select: Option<SelectHandler>,
    children: Vec<AnyElement>,
}

impl ListBox {
    /// An empty list named `label`.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
            focus: None,
            count: 0,
            selected: None,
            on_select: None,
            children: Vec::new(),
        }
    }

    /// Its owner's focus handle: the list is a tab stop and takes the keys.
    #[must_use]
    pub fn focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    /// How many options it has.
    #[must_use]
    pub fn count(mut self, count: usize) -> Self {
        self.count = count;
        self
    }

    /// The option selected, if any.
    #[must_use]
    pub fn selected(mut self, selected: Option<usize>) -> Self {
        self.selected = selected;
        self
    }

    /// What selecting an option by the keyboard does, given its place: what a click on it does.
    #[must_use]
    pub fn on_select(mut self, handler: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }

    /// Whether the option selected shows the focus ring: the list has the focus, from the
    /// keyboard.
    #[must_use]
    pub fn shows_focus(focus: &FocusHandle, window: &Window) -> bool {
        focus.is_focused(window) && window.last_input_was_keyboard()
    }
}

/// The place a key down selects among `count` options, from `selected`, if it selects one.
fn target(event: &gpui_kit::KeyDownEvent, count: usize, selected: Option<usize>) -> Option<usize> {
    let last = count.checked_sub(1)?;
    match keyboard::moves(event) {
        Some(Move::Previous) => Some(selected.map_or(0, |at| at.saturating_sub(1))),
        Some(Move::Next) => Some(selected.map_or(0, |at| (at + 1).min(last))),
        Some(Move::First) => Some(0),
        Some(Move::Last) => Some(last),
        None => selected.filter(|_| keyboard::activates(event)),
    }
}

impl ParentElement for ListBox {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for ListBox {
    fn render(mut self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        let (count, selected, on_select) = (self.count, self.selected, self.on_select);
        (div()
            .id(self.id)
            .test_support()
            .role(Role::ListBox)
            .aria_label(self.label)
            .when_some(self.focus, |list, focus| {
                list.track_focus(&focus.tab_stop(true))
                    .on_key_down(move |event, window, cx| {
                        if let (Some(at), Some(handler)) = (target(event, count, selected), &on_select) {
                            cx.stop_propagation();
                            handler(&at, window, cx);
                        }
                    })
            })
            .children(self.children))
        .refine_style(&style)
    }
}

impl Styled for ListBox {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for ListBox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ListBox")
            .field("id", &self.id)
            .field("count", &self.count)
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{KeyDownEvent, Keystroke};

    use super::*;

    fn key(source: &'static str) -> KeyDownEvent {
        KeyDownEvent {
            keystroke: Keystroke::parse(source).expect("a keystroke"),
            is_held: false,
            prefer_character_input: false,
        }
    }

    #[test]
    fn the_keys_move_the_selection_and_stop_at_the_ends() {
        assert_eq!(target(&key("down"), 3, None), Some(0), "nothing selected: the first");
        assert_eq!(target(&key("down"), 3, Some(1)), Some(2));
        assert_eq!(target(&key("down"), 3, Some(2)), Some(2), "the last stays");
        assert_eq!(target(&key("up"), 3, Some(0)), Some(0), "the first stays");
        assert_eq!(target(&key("end"), 3, Some(0)), Some(2));
        assert_eq!(target(&key("home"), 3, Some(2)), Some(0));
        assert_eq!(target(&key("enter"), 3, Some(1)), Some(1), "Enter selects it again");
        assert_eq!(target(&key("enter"), 3, None), None);
        assert_eq!(target(&key("ctrl-down"), 3, Some(0)), None, "a shortcut");
        assert_eq!(target(&key("down"), 0, None), None, "an empty list");
    }
}
