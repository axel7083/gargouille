use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::component::{StyledExt as _, ThemeStyled as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ElementId, FocusHandle, MouseButton, Role, SharedString, TestSupportExt as _, WeakFocusHandle,
    Window, div,
};

use gpui_kit::component::menu::ShowContextMenu;

use crate::keyboard::{self, Move};
use crate::tokens::Radius;

type SelectHandler = Rc<dyn Fn(&usize, &mut Window, &mut App)>;

/// The menus Shift+F10 opens: per list that has the focus, the handle its selected option's
/// [`ContextMenu`](crate::ContextMenu) takes Shift+F10 through. A focused list starts its entry
/// as it draws, its selected option fills it as it draws, after it: per list, so that lists in
/// other windows keep theirs.
#[derive(Default)]
struct OptionMenus {
    /// The focused list drawing its options, if any.
    drawing: Option<WeakFocusHandle>,
    /// Per list, its selected option's menu; handles, so that those gone are dropped.
    menus: Vec<(WeakFocusHandle, WeakFocusHandle)>,
}

impl OptionMenus {
    fn take(&mut self, list: &WeakFocusHandle) -> Option<WeakFocusHandle> {
        self.menus
            .retain(|(list, menu)| list.upgrade().is_some() && menu.upgrade().is_some());
        let at = self.menus.iter().position(|(entry, _)| entry == list)?;
        Some(self.menus.swap_remove(at).1)
    }
}

impl gpui_kit::Global for OptionMenus {}

/// Offers the menu of the selected option of the list drawing it (`focus`, its
/// [`ContextMenu`](crate::ContextMenu)'s keys): Shift+F10 in the list opens it.
pub(crate) fn offer_menu(focus: &FocusHandle, cx: &mut App) {
    let menus = cx.default_global::<OptionMenus>();
    if let Some(list) = menus.drawing.clone() {
        menus.take(&list);
        menus.menus.push((list, focus.downgrade()));
    }
}

/// Shift+F10 in the focused list `list`: the menu its selected option offered, if any, opens.
/// Whether one took it.
fn open_menu(list: &FocusHandle, window: &mut Window, cx: &mut App) -> bool {
    let list = list.downgrade();
    // Out while it opens: a menu that cannot open propagates the action back here, to nothing.
    let Some(menu) = cx.default_global::<OptionMenus>().take(&list) else {
        return false;
    };
    let Some(handle) = menu.upgrade() else {
        return false;
    };
    handle.dispatch_action(&ShowContextMenu, window, cx);
    cx.default_global::<OptionMenus>().menus.push((list, menu));
    true
}

/// A list the keyboard moves a selection through, as the WAI-ARIA
/// [listbox](https://www.w3.org/WAI/ARIA/apg/patterns/listbox/) with the selection following the
/// focus: one tab stop; Up, Down, Home and End select the previous, next, first or last option;
/// Enter or Space select the one selected again; Shift+F10 opens its menu, as a right click on it
/// would. Modified keys are left to the shortcuts.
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
    // A selection gone past the end (the list shrank) counts as the last.
    let selected = selected.map(|at| at.min(last));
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
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        let (count, selected, on_select) = (self.count, self.selected, self.on_select);
        let focused = self
            .focus
            .as_ref()
            .filter(|focus| focus.is_focused(window))
            .map(FocusHandle::downgrade);
        // Nothing selected, no option shows the focus: the list does.
        let ring = selected.is_none() && focused.is_some() && window.last_input_was_keyboard();
        // Its selected option offers its menu again as it draws, after this.
        let menus = cx.default_global::<OptionMenus>();
        if let Some(list) = &focused {
            menus.take(list);
        }
        menus.drawing = focused;
        (div()
            .id(self.id)
            .test_support()
            .role(Role::ListBox)
            .aria_label(self.label)
            .when_some(self.focus, |list, focus| {
                let (keys, click, menu) = (focus.clone(), focus.clone(), focus.clone());
                list.track_focus(&focus.tab_stop(true))
                    // A click in it gives it the focus: the arrows go on from the row clicked.
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| window.focus(&click, cx))
                    // Shift+F10: the menu of the option selected, at its corner.
                    .on_action(move |_: &ShowContextMenu, window, cx| {
                        // Only its own: a control in it (a group's header) has its own menu.
                        if !menu.is_focused(window) || !open_menu(&menu, window, cx) {
                            cx.propagate();
                        }
                    })
                    .on_key_down(move |event, window, cx| {
                        // Only its own keys: a control in it (a group's header) keeps its arrows.
                        if !keys.is_focused(window) {
                            return;
                        }
                        if let (Some(at), Some(handler)) = (target(event, count, selected), &on_select) {
                            cx.stop_propagation();
                            handler(&at, window, cx);
                        }
                    })
            })
            .when(ring, |list| {
                list.rounded(Radius::Md.get(cx)).focus_ring_style(window, cx)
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
        assert_eq!(
            target(&key("up"), 3, Some(7)),
            Some(1),
            "a selection past the end is the last"
        );
        assert_eq!(target(&key("enter"), 3, Some(7)), Some(2));
    }
}
