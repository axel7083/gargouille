//! The open tabs and which one is active: the same whatever the place shown.

use gpui_kit::{App, FocusHandle, Window};

/// Where a frame's focus goes once its last tab closes: `center` is tracked by its centre (the
/// tab bar and the tab's page), `action` by the empty centre's action alone.
#[derive(Debug)]
pub(crate) struct CenterFocus {
    pub(crate) center: FocusHandle,
    pub(crate) action: FocusHandle,
}

impl CenterFocus {
    pub(crate) fn new(cx: &mut App) -> Self {
        Self {
            center: cx.focus_handle(),
            action: cx.focus_handle(),
        }
    }

    /// Closes some of `tabs` with `close`, saying whether one closed. When none is left and the
    /// focus was in the centre, the empty centre's action takes it: the keyboard keeps a place,
    /// its ring shown after a key. A focus elsewhere (the side panel's list) stays.
    pub(crate) fn close<T>(
        &self,
        tabs: &mut Tabs<T>,
        window: &mut Window,
        cx: &mut App,
        close: impl FnOnce(&mut Tabs<T>) -> bool,
    ) -> bool {
        let in_center = self.center.contains_focused(window, cx);
        let closed = close(tabs);
        if closed && in_center && tabs.is_empty() {
            window.focus(&self.action, cx);
        }
        closed
    }
}

/// A tab, whatever its place: the tabs before it closing move it, not its id. A tab opened
/// never takes the id of one closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TabId(u64);

/// Tabs in order, each with its id, and the active one (always one while there are tabs).
#[derive(Debug)]
pub(crate) struct Tabs<T> {
    open: Vec<(TabId, T)>,
    active: Option<usize>,
    next: u64,
}

impl<T> Default for Tabs<T> {
    fn default() -> Self {
        Self {
            open: Vec::new(),
            active: None,
            next: 0,
        }
    }
}

impl<T> Tabs<T> {
    /// The tabs, in order.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &T> {
        self.open.iter().map(|(_, tab)| tab)
    }

    /// How many tabs are open.
    pub(crate) fn len(&self) -> usize {
        self.open.len()
    }

    /// The id of the tab at `index`.
    pub(crate) fn id(&self, index: usize) -> Option<TabId> {
        self.open.get(index).map(|(id, _)| *id)
    }

    /// Where the tab `id` is now; none once it closed.
    pub(crate) fn index_of(&self, id: TabId) -> Option<usize> {
        self.open.iter().position(|(at, _)| *at == id)
    }

    /// Where the active tab is.
    pub(crate) fn active_index(&self) -> Option<usize> {
        self.active
    }

    /// The active tab.
    pub(crate) fn active(&self) -> Option<&T> {
        self.open.get(self.active?).map(|(_, tab)| tab)
    }

    /// The active tab, to change it.
    pub(crate) fn active_mut(&mut self) -> Option<&mut T> {
        self.open.get_mut(self.active?).map(|(_, tab)| tab)
    }

    /// The tabs, in order, to change them.
    pub(crate) fn iter_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.open.iter_mut().map(|(_, tab)| tab)
    }

    /// Where the first tab `is` holds is.
    pub(crate) fn find(&self, is: impl Fn(&T) -> bool) -> Option<usize> {
        self.open.iter().position(|(_, tab)| is(tab))
    }

    /// Adds `tab` after the others, active.
    pub(crate) fn push(&mut self, tab: T) {
        self.open.push((TabId(self.next), tab));
        self.next += 1;
        self.active = Some(self.open.len() - 1);
    }

    /// Puts `tab` in the place of the tab `id`, which keeps its id (and stays active when it
    /// was); false when there is no such tab.
    pub(crate) fn replace(&mut self, id: TabId, tab: T) -> bool {
        match self.open.iter_mut().find(|(at, _)| *at == id) {
            Some((_, open)) => {
                *open = tab;
                true
            }
            None => false,
        }
    }

    /// Makes the tab at `index` the active one; false when there is none there.
    pub(crate) fn activate(&mut self, index: usize) -> bool {
        if index >= self.open.len() {
            return false;
        }
        self.active = Some(index);
        true
    }

    /// Closes the tab at `index`. Closing the active tab activates the one after it, or the one
    /// before when it was the last.
    pub(crate) fn close(&mut self, index: usize) -> Option<T> {
        if index >= self.open.len() {
            return None;
        }
        let (_, closed) = self.open.remove(index);
        self.active = match self.active {
            _ if self.open.is_empty() => None,
            Some(active) if active > index => Some(active - 1),
            Some(active) if active == index => Some(index.min(self.open.len() - 1)),
            active => active,
        };
        Some(closed)
    }

    /// Closes every tab but the one at `index`, each as [`close`](Self::close) does: the one
    /// kept is then the active one. How many closed: none when there is no tab at `index`.
    pub(crate) fn close_others(&mut self, index: usize) -> usize {
        if index >= self.open.len() {
            return 0;
        }
        let after = self.close_to_the_right(index);
        // From the end, so that the indices left to close stay where they are.
        after + (0..index).rev().filter_map(|before| self.close(before)).count()
    }

    /// Closes the tabs after the one at `index`, each as [`close`](Self::close) does: the
    /// active one among them leaves the one at `index` active. How many closed.
    pub(crate) fn close_to_the_right(&mut self, index: usize) -> usize {
        (index + 1..self.open.len())
            .rev()
            .filter_map(|after| self.close(after))
            .count()
    }

    /// Closes every tab, each as [`close`](Self::close) does: none is active then. How many
    /// closed.
    pub(crate) fn close_all(&mut self) -> usize {
        // From the end, so that the indices left to close stay where they are.
        (0..self.open.len()).rev().filter_map(|index| self.close(index)).count()
    }

    /// Whether no tab is open.
    pub(crate) fn is_empty(&self) -> bool {
        self.open.is_empty()
    }

    /// Activates the next tab (`forward`) or the previous one, round from the ends.
    pub(crate) fn step(&mut self, forward: bool) {
        let count = self.open.len();
        if let Some(active) = self.active {
            self.active = Some(if forward {
                (active + 1) % count
            } else {
                (active + count - 1) % count
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tabs(names: &[&'static str]) -> Tabs<&'static str> {
        let mut tabs = Tabs::default();
        for name in names {
            tabs.push(*name);
        }
        tabs
    }

    /// The tabs, in order, and where the active one is.
    fn parts(tabs: Tabs<&'static str>) -> (Vec<&'static str>, Option<usize>) {
        let active = tabs.active_index();
        (tabs.open.into_iter().map(|(_, tab)| tab).collect(), active)
    }

    #[test]
    fn a_tab_opens_active_and_closing_the_active_one_activates_its_neighbour() {
        let mut open = tabs(&["a", "b", "c"]);
        assert_eq!(open.active(), Some(&"c"), "the one opened last");
        assert!(open.activate(1));
        assert!(!open.activate(3));
        assert_eq!(open.close(1), Some("b"));
        assert_eq!(open.active(), Some(&"c"), "the one after it");
        assert_eq!(open.close(1), Some("c"));
        assert_eq!(open.active(), Some(&"a"), "the last: the one before it");
        assert_eq!(open.close(0), Some("a"));
        assert_eq!(open.active(), None);
        assert_eq!(open.close(0), None);
    }

    #[test]
    fn closing_another_tab_keeps_the_active_one() {
        let mut open = tabs(&["a", "b", "c"]);
        open.close(0);
        assert_eq!(open.active(), Some(&"c"));
        open.activate(0);
        open.close(1);
        assert_eq!(open.active(), Some(&"b"));
    }

    #[test]
    fn closing_the_others_keeps_one_tab_active() {
        let mut open = tabs(&["a", "b", "c"]);
        assert_eq!(open.close_others(1), 2);
        assert_eq!(parts(open), (vec!["b"], Some(0)), "the one kept, active");
        let mut alone = tabs(&["a"]);
        assert_eq!(alone.close_others(0), 0);
        assert_eq!(alone.close_others(1), 0, "no tab there: none closed");
        assert_eq!(parts(alone), (vec!["a"], Some(0)));
    }

    #[test]
    fn closing_the_tabs_to_the_right_keeps_the_active_one_or_the_one_kept() {
        let mut open = tabs(&["a", "b", "c", "d"]);
        open.activate(0);
        assert_eq!(open.close_to_the_right(1), 2);
        assert_eq!(parts(open), (vec!["a", "b"], Some(0)), "the active one stays");
        let mut open = tabs(&["a", "b", "c", "d"]);
        assert_eq!(open.close_to_the_right(1), 2);
        assert_eq!(
            parts(open),
            (vec!["a", "b"], Some(1)),
            "the active one closed: the one kept"
        );
        let mut open = tabs(&["a", "b"]);
        assert_eq!(open.close_to_the_right(1), 0, "none to the right");
        assert_eq!(open.close_to_the_right(5), 0);
        assert_eq!(open.len(), 2);
    }

    #[test]
    fn closing_all_leaves_none_active() {
        let mut open = tabs(&["a", "b", "c"]);
        open.activate(1);
        assert_eq!(open.close_all(), 3);
        assert_eq!(parts(open), (vec![], None));
        let mut none = tabs(&[]);
        assert_eq!(none.close_all(), 0);
    }

    #[test]
    fn a_tab_keeps_its_id_while_the_others_close_and_a_closed_one_has_no_place() {
        let mut open = tabs(&["a", "b", "c"]);
        let (a, c) = (open.id(0).unwrap(), open.id(2).unwrap());
        assert_eq!(open.id(3), None);
        assert_eq!(open.index_of(c), Some(2));
        open.close(1);
        assert_eq!(open.index_of(c), Some(1), "moved up a place, the same tab");
        open.close(0);
        assert_eq!(open.index_of(a), None, "closed");
        open.push("d");
        assert_ne!(open.id(1), Some(a), "a new tab never takes a closed one's id");
    }

    #[test]
    fn a_tab_replaced_keeps_its_place_its_id_and_the_active_one() {
        let mut open = tabs(&["a", "b", "c"]);
        open.activate(1);
        let b = open.id(1).unwrap();
        assert!(open.replace(b, "B"));
        assert_eq!(open.index_of(b), Some(1));
        assert_eq!(open.active(), Some(&"B"));
        open.close(1);
        assert!(!open.replace(b, "x"), "closed: nothing to replace");
        assert_eq!(parts(open), (vec!["a", "c"], Some(1)));
    }

    #[test]
    fn stepping_goes_round() {
        let mut open = tabs(&["a", "b"]);
        open.step(true);
        assert_eq!(open.active(), Some(&"a"));
        open.step(false);
        assert_eq!(open.active(), Some(&"b"));
        let mut none = tabs(&[]);
        none.step(true);
        assert_eq!(none.active(), None);
    }
}
