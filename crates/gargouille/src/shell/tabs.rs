//! The open tabs and which one is active: the same whatever the place shown.

/// Tabs in order, and the active one (always one while there are tabs).
#[derive(Debug)]
pub(crate) struct Tabs<T> {
    tabs: Vec<T>,
    active: Option<usize>,
}

impl<T> Default for Tabs<T> {
    fn default() -> Self {
        Self {
            tabs: Vec::new(),
            active: None,
        }
    }
}

impl<T> Tabs<T> {
    /// The tabs, in order.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &T> {
        self.tabs.iter()
    }

    /// Where the active tab is.
    pub(crate) fn active_index(&self) -> Option<usize> {
        self.active
    }

    /// The active tab.
    pub(crate) fn active(&self) -> Option<&T> {
        self.tabs.get(self.active?)
    }

    /// The active tab, to change it.
    pub(crate) fn active_mut(&mut self) -> Option<&mut T> {
        self.tabs.get_mut(self.active?)
    }

    /// The tabs, in order, to change them.
    pub(crate) fn iter_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.tabs.iter_mut()
    }

    /// Where the first tab `is` holds is.
    pub(crate) fn find(&self, is: impl Fn(&T) -> bool) -> Option<usize> {
        self.tabs.iter().position(is)
    }

    /// Adds `tab` after the others, active.
    pub(crate) fn push(&mut self, tab: T) {
        self.tabs.push(tab);
        self.active = Some(self.tabs.len() - 1);
    }

    /// Makes the tab at `index` the active one; false when there is none there.
    pub(crate) fn activate(&mut self, index: usize) -> bool {
        if index >= self.tabs.len() {
            return false;
        }
        self.active = Some(index);
        true
    }

    /// Closes the tab at `index`. Closing the active tab activates the one after it, or the one
    /// before when it was the last.
    pub(crate) fn close(&mut self, index: usize) -> Option<T> {
        if index >= self.tabs.len() {
            return None;
        }
        let closed = self.tabs.remove(index);
        self.active = match self.active {
            _ if self.tabs.is_empty() => None,
            Some(active) if active > index => Some(active - 1),
            Some(active) if active == index => Some(index.min(self.tabs.len() - 1)),
            active => active,
        };
        Some(closed)
    }

    /// Closes every tab but the one at `index`, each as [`close`](Self::close) does: the one
    /// kept is then the active one. Nothing closes when there is no tab at `index`.
    pub(crate) fn close_others(&mut self, index: usize) -> Vec<T> {
        if index >= self.tabs.len() {
            return Vec::new();
        }
        let after = self.close_to_the_right(index);
        // From the end, so that the indices left to close stay where they are.
        let mut closed: Vec<T> = (0..index).rev().filter_map(|before| self.close(before)).collect();
        closed.reverse();
        closed.extend(after);
        closed
    }

    /// Closes the tabs after the one at `index`, each as [`close`](Self::close) does: the
    /// active one among them leaves the one at `index` active.
    pub(crate) fn close_to_the_right(&mut self, index: usize) -> Vec<T> {
        let mut closed: Vec<T> = (index + 1..self.tabs.len())
            .rev()
            .filter_map(|after| self.close(after))
            .collect();
        closed.reverse();
        closed
    }

    /// The tabs, in order, and where the active one is.
    pub(crate) fn into_parts(self) -> (Vec<T>, Option<usize>) {
        (self.tabs, self.active)
    }

    /// Whether no tab is open.
    pub(crate) fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    /// Activates the next tab (`forward`) or the previous one, round from the ends.
    pub(crate) fn step(&mut self, forward: bool) {
        let count = self.tabs.len();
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
        assert_eq!(open.close_others(1), ["a", "c"]);
        assert_eq!(open.into_parts(), (vec!["b"], Some(0)), "the one kept, active");
        let mut alone = tabs(&["a"]);
        assert_eq!(alone.close_others(0), Vec::<&str>::new());
        assert_eq!(alone.close_others(1), Vec::<&str>::new(), "no tab there: none closed");
        assert_eq!(alone.into_parts(), (vec!["a"], Some(0)));
    }

    #[test]
    fn closing_the_tabs_to_the_right_keeps_the_active_one_or_the_one_kept() {
        let mut open = tabs(&["a", "b", "c", "d"]);
        open.activate(0);
        assert_eq!(open.close_to_the_right(1), ["c", "d"]);
        assert_eq!(open.into_parts(), (vec!["a", "b"], Some(0)), "the active one stays");
        let mut open = tabs(&["a", "b", "c", "d"]);
        assert_eq!(open.close_to_the_right(1), ["c", "d"]);
        assert_eq!(
            open.into_parts(),
            (vec!["a", "b"], Some(1)),
            "the active one closed: the one kept"
        );
        let mut open = tabs(&["a", "b"]);
        assert_eq!(open.close_to_the_right(1), Vec::<&str>::new(), "none to the right");
        assert_eq!(open.close_to_the_right(5), Vec::<&str>::new());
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
