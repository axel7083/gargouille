//! Several options chosen at once in a [`ListBox`](super::ListBox): the WAI-ARIA listbox's
//! multi-selection, its recommended keys. Where the keys are is kept by key, not by place, so that
//! it stays on the same rows as rows come, go or move.

use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Entity, FocusHandle, KeyDownEvent, MouseButton, Window, div};

use crate::keyboard::{self, Along, Move};

type ChangeHandler = Rc<dyn Fn(&ChosenChange, &mut Window, &mut App)>;

/// How the options chosen in a list change ([`ListBox::multi_select`](super::ListBox::multi_select)).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChosenChange {
    /// These of its options are now chosen, by place, in order; those chosen elsewhere
    /// ([`ListBox::chosen_elsewhere`](super::ListBox::chosen_elsewhere): rows of a folded group)
    /// stay chosen.
    Options(Vec<usize>),
    /// None is chosen any more, here or elsewhere.
    Cleared,
}

/// What a list where several options can be chosen says of one of them, as it draws
/// ([`ListOption::choice`](super::ListOption::choice)).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Choice {
    /// Among those chosen (the one selected, while none is): tinted, selected to assistive
    /// technology.
    pub chosen: bool,
    /// Whether the keys are on it.
    pub focus: OptionFocus,
    /// The option selected (the item open) while others are chosen and it is not: a quieter mark.
    pub open: bool,
}

/// Whether the keys of a list where several options can be chosen are on one of them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OptionFocus {
    /// On another.
    #[default]
    Elsewhere,
    /// On it: its menu is the one Shift+F10 opens.
    Here,
    /// On it, and they show: its focus ring too, with no tint unless it is chosen.
    Shown,
}

/// The options chosen in a list, its owner's.
pub(crate) struct Multi {
    pub(crate) chosen: Rc<[usize]>,
    /// How many are chosen that are not among its options.
    pub(crate) elsewhere: usize,
    pub(crate) on_change: ChangeHandler,
}

impl Multi {
    pub(crate) fn new(chosen: Rc<[usize]>, on_change: impl Fn(&ChosenChange, &mut Window, &mut App) + 'static) -> Self {
        Self {
            chosen,
            elsewhere: 0,
            on_change: Rc::new(on_change),
        }
    }
}

/// Where the keys are in a list where several options can be chosen, by the keys of its rows:
/// the option focused, apart from the one selected, and where a range starts. Kept between
/// frames.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Cursor {
    focus: Option<u64>,
    anchor: Option<u64>,
    /// The row selected as the list last drew: when its owner selects another (a click), the
    /// focus goes there.
    selected: Option<u64>,
}

impl Cursor {
    /// The row the keys moved to apart from the one selected, if they did.
    pub(crate) fn focus_key(&self) -> Option<u64> {
        self.focus
    }

    /// Where a range starts: the last row toggled or reached without Shift, else the row the keys
    /// are on.
    fn anchor(&self) -> Option<u64> {
        self.anchor.or(self.focus).or(self.selected)
    }
}

/// The keys' place in the list `id` where several options can be chosen, kept by whoever calls
/// it, in their element's scope.
pub(crate) fn cursor(id: &ElementId, window: &mut Window, cx: &mut App) -> Entity<Cursor> {
    window.use_keyed_state((id.clone(), "cursor"), cx, |_, _| Cursor::default())
}

/// A list where several options can be chosen, as it draws: its owner's options chosen, each
/// option's row key, and where its keys are.
#[derive(Clone)]
pub(crate) struct Choosing {
    multi: Rc<Multi>,
    cursor: Entity<Cursor>,
    /// Each option's row key, by place.
    keys: Rc<[u64]>,
    selected: Option<usize>,
}

impl Choosing {
    /// Its owner's `multi` over options keyed `keys`, the keys at `cursor`, which go to the
    /// option `selected` when its owner selects another row (a click on it).
    pub(crate) fn new(
        multi: Multi,
        cursor: Entity<Cursor>,
        keys: Rc<[u64]>,
        selected: Option<usize>,
        cx: &mut App,
    ) -> Self {
        let selected_key = selected.and_then(|at| keys.get(at).copied());
        cursor.update(cx, |cursor, _| {
            if cursor.selected != selected_key {
                *cursor = Cursor {
                    selected: selected_key,
                    ..Cursor::default()
                };
            }
        });
        Self {
            multi: Rc::new(multi),
            cursor,
            keys,
            selected,
        }
    }

    /// The place of the option keyed `key`, if it is one.
    fn place(&self, key: u64) -> Option<usize> {
        self.keys.iter().position(|option| *option == key)
    }

    /// The option the keys are on: the one focused if it is still there, else the one selected.
    pub(crate) fn focus(&self, cx: &App) -> Option<usize> {
        let cursor = self.cursor.read(cx);
        cursor.focus.and_then(|key| self.place(key)).or(self.selected)
    }

    /// Where a range starts, if that row is still there.
    fn anchor(&self, cx: &App) -> Option<usize> {
        self.cursor
            .read(cx)
            .anchor()
            .and_then(|key| self.place(key))
            .or(self.selected)
    }

    /// Moves the keys to the option at `focus`, a range starting at the one at `anchor`.
    fn go(&self, focus: usize, anchor: usize, cx: &mut App) {
        let (focus, anchor) = (self.keys.get(focus).copied(), self.keys.get(anchor).copied());
        self.cursor.update(cx, |cursor, cx| {
            cursor.focus = focus;
            cursor.anchor = anchor;
            cx.notify();
        });
    }

    /// Whether any is chosen, here or elsewhere.
    fn any(&self) -> bool {
        !self.multi.chosen.is_empty() || self.multi.elsewhere > 0
    }

    /// Those chosen here, or the one selected while none is chosen anywhere: what a toggle
    /// starts from.
    fn base(&self) -> Vec<usize> {
        if self.any() {
            self.multi.chosen.to_vec()
        } else {
            self.selected.into_iter().collect()
        }
    }

    fn change(&self, change: &ChosenChange, window: &mut Window, cx: &mut App) {
        (self.multi.on_change)(change, window, cx);
    }

    /// A key down, before the plain keys, among its options: whether it took it.
    pub(crate) fn key_down(&self, event: &KeyDownEvent, window: &mut Window, cx: &mut App) -> bool {
        let count = self.keys.len();
        if keyboard::cancels(event) {
            if !self.any() {
                return false;
            }
            self.change(&ChosenChange::Cleared, window, cx);
            return true;
        }
        if keyboard::chooses_all(event, cx) {
            let all: Vec<usize> = (0..count).collect();
            // Again, with all chosen: none.
            let change = if self.multi.chosen.len() == count && self.multi.elsewhere == 0 {
                ChosenChange::Cleared
            } else {
                ChosenChange::Options(all)
            };
            self.change(&change, window, cx);
            return true;
        }
        if let Some(extend) = keyboard::toggles(event) {
            let Some(at) = self.focus(cx) else {
                return false;
            };
            let next = if extend {
                // Shift+Space: from where the range starts to the row the keys are on.
                with(&self.multi.chosen, range(self.anchor(cx).unwrap_or(at), at))
            } else {
                self.go(at, at, cx);
                toggled(self.base(), at)
            };
            self.change(&ChosenChange::Options(next), window, cx);
            return true;
        }
        let Some((step, along)) = keyboard::moves_along(event, cx) else {
            return false;
        };
        if count == 0 {
            return false;
        }
        let to = match (self.focus(cx), step) {
            (Some(at), step) => step.from(at, count),
            // Nothing focused yet: End goes to the last, the others to the first.
            (None, Move::Last) => count - 1,
            (None, _) => 0,
        };
        let anchor = self.anchor(cx).unwrap_or(to);
        self.go(to, anchor, cx);
        if along == Along::Extend {
            self.change(&ChosenChange::Options(range(anchor, to)), window, cx);
        }
        true
    }

    /// A plain key or click selected the option `at`: those chosen are cleared, and the keys go
    /// on from it.
    pub(crate) fn selected_one(&self, at: usize, window: &mut Window, cx: &mut App) {
        self.go(at, at, cx);
        if self.any() {
            self.change(&ChosenChange::Cleared, window, cx);
        }
    }

    /// The row `drawn` (line `row`) of the option at `option`, if it is one, with the clicks of
    /// a list where several can be chosen. Before the row's own click: Shift+click chooses a
    /// range, Ctrl/Cmd+click toggles it, both add a range to those chosen (the row's click is
    /// not told, the focus going to the `list`). After a plain click, which the row selects: the
    /// keys go there and those chosen are cleared (not on a click a control in the row took).
    pub(crate) fn clicks(
        &self,
        drawn: AnyElement,
        row: usize,
        option: Option<usize>,
        list: &FocusHandle,
    ) -> AnyElement {
        let Some(option) = option else {
            return drawn;
        };
        let (choosing, plain, list) = (self.clone(), self.clone(), list.clone());
        div()
            .id(ElementId::NamedInteger("choice".into(), row as u64))
            .capture_any_mouse_down(move |event, window, cx| {
                if event.button != MouseButton::Left {
                    return;
                }
                let (shift, secondary) = keyboard::choosing_modifiers(event.modifiers, cx);
                let anchor = choosing.anchor(cx).unwrap_or(option);
                let next = match (shift, secondary) {
                    (true, false) => {
                        choosing.go(option, anchor, cx);
                        range(anchor, option)
                    }
                    (false, true) => {
                        choosing.go(option, option, cx);
                        toggled(choosing.base(), option)
                    }
                    (true, true) => {
                        choosing.go(option, anchor, cx);
                        with(&choosing.base(), range(anchor, option))
                    }
                    (false, false) => return,
                };
                cx.stop_propagation();
                window.focus(&list, cx);
                choosing.change(&ChosenChange::Options(next), window, cx);
            })
            .on_click(move |event, window, cx| {
                if !event.modifiers().modified() {
                    plain.selected_one(option, window, cx);
                }
            })
            .child(drawn)
            .into_any_element()
    }
}

/// `base` once `at` is toggled in or out, in order.
fn toggled(mut base: Vec<usize>, at: usize) -> Vec<usize> {
    match base.iter().position(|option| *option == at) {
        Some(found) => {
            base.remove(found);
        }
        None => base.push(at),
    }
    base.sort_unstable();
    base.dedup();
    base
}

/// `chosen` and `more`, in order.
fn with(chosen: &[usize], more: Vec<usize>) -> Vec<usize> {
    let mut all: Vec<usize> = chosen.iter().copied().chain(more).collect();
    all.sort_unstable();
    all.dedup();
    all
}

/// The options from `from` to `to`, either way, in order.
fn range(from: usize, to: usize) -> Vec<usize> {
    (from.min(to)..=from.max(to)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_toggle_adds_or_removes_and_a_range_goes_either_way() {
        assert_eq!(toggled(vec![1, 4], 2), [1, 2, 4]);
        assert_eq!(toggled(vec![1, 2, 4], 2), [1, 4]);
        assert_eq!(range(4, 1), [1, 2, 3, 4]);
        assert_eq!(with(&[0, 7], range(3, 1)), [0, 1, 2, 3, 7]);
    }
}
