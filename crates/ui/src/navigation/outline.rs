//! What every tree of the kit shares, whatever its rows are: which rows show, past the closed
//! ones, and what the arrows do (the WAI-ARIA
//! [tree view](https://www.w3.org/WAI/ARIA/apg/patterns/treeview/)).

use gpui_kit::KeyDownEvent;

use super::list_box::target;
use crate::keyboard;

/// What a key asks of a tree, rows by their place in its [`Outline`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    /// The selection goes to this row.
    Select(usize),
    /// This row opens.
    Open(usize),
    /// This row closes.
    Close(usize),
    /// A tree's key, with nothing to do here: Left on a top row with nothing to close.
    Stay,
}

/// The rows of a tree in order, each parent before its children, those of closed parents
/// included. A tree says what its rows are; what shows and what the keys do follow.
pub(crate) trait Outline {
    /// How many rows it has.
    fn count(&self) -> usize;

    /// How deep `row` is; a top row is at 0.
    fn depth(&self, row: usize) -> usize;

    /// The place after the last row under `row`; `None` when it cannot have any.
    fn end(&self, row: usize) -> Option<usize>;

    /// Whether `row` shows its children.
    fn is_open(&self, row: usize) -> bool;

    /// The row `row` is under, if any.
    fn parent(&self, row: usize) -> Option<usize> {
        let depth = self.depth(row);
        (0..row).rev().find(|above| self.depth(*above) < depth)
    }

    /// The rows shown, in order: those of no closed parent.
    fn shown(&self) -> Vec<usize> {
        let mut shown = Vec::new();
        let mut at = 0;
        while at < self.count() {
            shown.push(at);
            at = self.end(at).filter(|_| !self.is_open(at)).unwrap_or(at + 1);
        }
        shown
    }

    /// `row` if it is among the rows `shown`, else the closed parent that hides it.
    fn holder(&self, row: usize, shown: &[usize]) -> Option<usize> {
        match shown.binary_search(&row) {
            Ok(_) => Some(row),
            Err(at) => shown[..at]
                .iter()
                .rev()
                .copied()
                .find(|above| self.end(*above).is_some_and(|end| row < end)),
        }
    }

    /// What a key down does with `selected` among the rows `shown`, if it is a tree's: Up, Down,
    /// Home and End select; Right opens a row, then goes into it; Left closes it, else goes to
    /// its parent.
    fn step(&self, event: &KeyDownEvent, shown: &[usize], selected: Option<usize>) -> Option<Step> {
        if keyboard::moves(event).is_some() {
            let at = selected.and_then(|row| shown.binary_search(&row).ok());
            return target(event, shown.len(), at).map(|at| Step::Select(shown[at]));
        }
        if event.keystroke.modifiers.modified() {
            return None;
        }
        let row = selected?;
        match event.keystroke.key.as_str() {
            "right" => {
                let end = self.end(row)?;
                Some(if !self.is_open(row) {
                    Step::Open(row)
                } else if row + 1 < end {
                    Step::Select(row + 1)
                } else {
                    Step::Stay
                })
            }
            "left" => Some(if self.is_open(row) {
                Step::Close(row)
            } else {
                self.parent(row).map_or(Step::Stay, Step::Select)
            }),
            _ => None,
        }
    }
}
