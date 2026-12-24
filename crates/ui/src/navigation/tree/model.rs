//! The tree without gpui: its rows, which are closed, which one is chosen.

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::{KeyDownEvent, SharedString};

use super::TreeRow;
use crate::keyboard::{self, Move};
use crate::navigation::outline::{Outline, Step};

/// A row, in the order they show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Node {
    pub(super) id: SharedString,
    pub(super) label: SharedString,
    /// The parts of its label marked, by byte range.
    pub(super) matches: Vec<Range<usize>>,
    pub(super) quiet: Option<SharedString>,
    mark: Option<SharedString>,
    pub(super) depth: usize,
    /// The place after its last descendant, for a row with children.
    end: Option<usize>,
    /// Its place among the rows of the same parent, from 1, and how many they are.
    pub(super) position: usize,
    pub(super) siblings: usize,
}

/// Rows, and which of them are closed.
#[derive(Debug, Default)]
struct Rows {
    nodes: Vec<Node>,
    /// The rows closed, by id: kept while a row is away, so it comes back as it was.
    closed: HashSet<SharedString>,
}

impl Outline for Rows {
    fn count(&self) -> usize {
        self.nodes.len()
    }

    fn depth(&self, row: usize) -> usize {
        self.nodes[row].depth
    }

    fn end(&self, row: usize) -> Option<usize> {
        self.nodes[row].end
    }

    fn is_open(&self, row: usize) -> bool {
        self.nodes[row].end.is_some() && !self.closed.contains(&self.nodes[row].id)
    }
}

impl Rows {
    fn new(rows: Vec<TreeRow>, closed: HashSet<SharedString>) -> Self {
        let mut nodes = Vec::new();
        flatten(rows, 0, &mut nodes);
        debug_assert!(
            nodes.iter().map(|node| &node.id).collect::<HashSet<_>>().len() == nodes.len(),
            "two rows of a tree have the same id"
        );
        Self { nodes, closed }
    }

    fn find(&self, id: &str) -> Option<usize> {
        self.nodes.iter().position(|node| node.id.as_ref() == id)
    }

    fn set_open(&mut self, row: usize, open: bool) {
        let node = &self.nodes[row];
        if open {
            self.closed.remove(&node.id);
        } else if node.end.is_some() {
            self.closed.insert(node.id.clone());
        }
    }

    /// Opens every parent of `row`.
    fn uncover(&mut self, row: usize) {
        let mut above = self.parent(row);
        while let Some(parent) = above {
            self.set_open(parent, true);
            above = self.parent(parent);
        }
    }
}

fn flatten(rows: Vec<TreeRow>, depth: usize, nodes: &mut Vec<Node>) {
    let siblings = rows.len();
    for (at, row) in rows.into_iter().enumerate() {
        let place = nodes.len();
        let parent = !row.children.is_empty();
        nodes.push(Node {
            id: row.id,
            label: row.label,
            matches: row.matches,
            quiet: row.quiet,
            mark: row.mark,
            depth,
            end: None,
            position: at + 1,
            siblings,
        });
        flatten(row.children, depth + 1, nodes);
        if parent {
            nodes[place].end = Some(nodes.len());
        }
    }
}

/// A tree's rows, the others it shows for a while, and the row chosen. The row chosen is never
/// under a closed parent.
#[derive(Debug, Default)]
pub(super) struct Model {
    own: Rows,
    /// The rows shown instead of its own, if any.
    filtered: Option<Rows>,
    chosen: Option<SharedString>,
    /// The rows shown: places in the current rows.
    shown: Vec<usize>,
    /// The rows shown, as the list's keys.
    keys: Rc<[u64]>,
}

impl Model {
    pub(super) fn new(rows: Vec<TreeRow>) -> Self {
        let mut model = Self {
            own: Rows::new(rows, HashSet::new()),
            ..Self::default()
        };
        model.refold();
        model
    }

    fn rows(&self) -> &Rows {
        self.filtered.as_ref().unwrap_or(&self.own)
    }

    fn rows_mut(&mut self) -> &mut Rows {
        self.filtered.as_mut().unwrap_or(&mut self.own)
    }

    pub(super) fn chosen(&self) -> Option<&SharedString> {
        self.chosen.as_ref()
    }

    /// The row chosen, if the current rows have it.
    fn chosen_row(&self) -> Option<usize> {
        self.rows().find(self.chosen.as_deref()?)
    }

    /// Where the row chosen shows, if it does.
    pub(super) fn chosen_line(&self) -> Option<usize> {
        self.shown.binary_search(&self.chosen_row()?).ok()
    }

    pub(super) fn keys(&self) -> Rc<[u64]> {
        self.keys.clone()
    }

    /// The row shown at `line`, and whether it is open, for one with children.
    pub(super) fn line(&self, line: usize) -> Option<(&Node, Option<bool>)> {
        let row = *self.shown.get(line)?;
        let node = &self.rows().nodes[row];
        Some((node, node.end.map(|_| self.rows().is_open(row))))
    }

    /// What is wrong at `line`: its own mark and, closed, those of the rows it hides, each once.
    pub(super) fn mark(&self, line: usize) -> Option<SharedString> {
        let rows = self.rows();
        let row = *self.shown.get(line)?;
        let end = rows.end(row).filter(|_| !rows.is_open(row)).unwrap_or(row + 1);
        let mut said: Vec<&str> = Vec::new();
        for mark in rows.nodes[row..end].iter().filter_map(|node| node.mark.as_deref()) {
            if !said.contains(&mark) {
                said.push(mark);
            }
        }
        (!said.is_empty()).then(|| said.join(", ").into())
    }

    /// The row chosen, if it shows, in words: its label, what is said of it, and the label of the
    /// row it is under.
    pub(super) fn said(&self) -> Option<SharedString> {
        let line = self.chosen_line()?;
        let row = self.shown[line];
        let (rows, mark) = (self.rows(), self.mark(line));
        let node = &rows.nodes[row];
        let parent = rows.parent(row).map(|parent| &rows.nodes[parent].label);
        let said: Vec<&str> = [Some(&node.label), node.quiet.as_ref(), mark.as_ref(), parent]
            .into_iter()
            .flatten()
            .map(AsRef::as_ref)
            .collect();
        Some(said.join(", ").into())
    }

    pub(super) fn is_open(&self, id: &str) -> bool {
        self.rows().find(id).is_some_and(|row| self.rows().is_open(row))
    }

    pub(super) fn set_rows(&mut self, rows: Vec<TreeRow>) {
        let closed = std::mem::take(&mut self.own.closed);
        self.own = Rows::new(rows, closed);
        self.settle();
    }

    pub(super) fn set_filtered(&mut self, rows: Option<Vec<TreeRow>>) {
        self.filtered = rows.map(|rows| Rows::new(rows, HashSet::new()));
        self.settle();
    }

    /// After the rows changed: a row chosen that is gone is no longer chosen; one that is there
    /// shows.
    fn settle(&mut self) {
        match self.chosen_row() {
            Some(row) => self.rows_mut().uncover(row),
            // Not among the rows shown for a while, it is still chosen in the tree's own.
            None => self.chosen = self.chosen.take().filter(|id| self.own.find(id).is_some()),
        }
        self.refold();
    }

    fn refold(&mut self) {
        self.shown = self.rows().shown();
        self.keys = self
            .shown
            .iter()
            .map(|row| {
                let mut hasher = DefaultHasher::new();
                self.rows().nodes[*row].id.hash(&mut hasher);
                hasher.finish()
            })
            .collect();
    }

    /// Chooses the row `id`, opening its parents; one it doesn't have changes nothing.
    pub(super) fn choose(&mut self, id: &str) {
        let known = [Some(&self.own), self.filtered.as_ref()]
            .into_iter()
            .flatten()
            .any(|rows| rows.find(id).is_some());
        if known {
            self.chosen = Some(id.to_owned().into());
            self.settle();
        }
    }

    fn choose_row(&mut self, row: usize) {
        self.chosen = Some(self.rows().nodes[row].id.clone());
    }

    /// Chooses the row shown before or after the one chosen; the first when none shown is.
    pub(super) fn go(&mut self, to: Move) {
        let line = self.chosen_line().map_or(0, |line| to.from(line, self.shown.len()));
        if let Some(row) = self.shown.get(line).copied() {
            self.choose_row(row);
        }
    }

    /// Opens or closes `row`. The row chosen, once hidden, gives way to the parent hiding it.
    fn set_row_open(&mut self, row: usize, open: bool) {
        self.rows_mut().set_open(row, open);
        self.refold();
        if let Some(chosen) = self.chosen_row()
            && let Some(holder) = self.rows().holder(chosen, &self.shown)
        {
            self.choose_row(holder);
        }
    }

    pub(super) fn set_open(&mut self, id: &str, open: bool) {
        if let Some(row) = self.rows().find(id) {
            self.set_row_open(row, open);
        }
    }

    /// A click on the row `id`: chooses it and opens it.
    pub(super) fn press(&mut self, id: &str) {
        if let Some(row) = self.rows().find(id) {
            self.choose_row(row);
            self.set_row_open(row, true);
        }
    }

    /// What a key does; whether it took it.
    pub(super) fn key(&mut self, event: &KeyDownEvent) -> bool {
        let chosen = self.chosen_row();
        match self.rows().step(event, &self.shown, chosen) {
            Some(Step::Select(row)) => self.choose_row(row),
            Some(Step::Open(row)) => self.set_row_open(row, true),
            Some(Step::Close(row)) => self.set_row_open(row, false),
            Some(Step::Stay) => {}
            None => {
                // Enter and Space, as a click.
                let Some(row) = chosen.filter(|_| keyboard::activates(event)) else {
                    return false;
                };
                self.set_row_open(row, true);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::Keystroke;

    use super::*;

    fn key(source: &'static str) -> KeyDownEvent {
        KeyDownEvent {
            keystroke: Keystroke::parse(source).expect("a keystroke"),
            is_held: false,
            prefer_character_input: false,
        }
    }

    /// Fruits (apple, citrus (lemon, lime)), bread, tools (saw).
    fn rows() -> Vec<TreeRow> {
        let row = |id: &'static str| TreeRow::new(id, id);
        vec![
            row("fruits").children([row("apple"), row("citrus").children([row("lemon"), row("lime")])]),
            row("bread"),
            row("tools").children([row("saw")]),
        ]
    }

    fn shown(model: &Model) -> Vec<&str> {
        (0..model.shown.len())
            .filter_map(|line| Some(model.line(line)?.0.id.as_ref()))
            .collect()
    }

    fn chosen(model: &Model) -> Option<&str> {
        model.chosen().map(AsRef::as_ref)
    }

    #[test]
    fn the_row_chosen_is_said_with_the_one_it_is_under() {
        let mut model = Model::new(vec![
            TreeRow::new("fruits", "Fruits").child(TreeRow::new("apple", "Apple").quiet("Not there").mark("Rotten")),
        ]);
        assert_eq!(model.said(), None);
        model.choose("fruits");
        assert_eq!(model.said().as_deref(), Some("Fruits"));
        model.choose("apple");
        assert_eq!(model.said().as_deref(), Some("Apple, Not there, Rotten, Fruits"));
    }

    #[test]
    fn every_row_shows_until_its_parent_closes() {
        let mut model = Model::new(rows());
        assert_eq!(
            shown(&model),
            ["fruits", "apple", "citrus", "lemon", "lime", "bread", "tools", "saw"]
        );
        model.set_open("citrus", false);
        model.set_open("fruits", false);
        assert_eq!(shown(&model), ["fruits", "bread", "tools", "saw"]);
        model.set_open("fruits", true);
        assert_eq!(
            shown(&model),
            ["fruits", "apple", "citrus", "bread", "tools", "saw"],
            "a closed row under it stays closed"
        );
        model.set_open("bread", false);
        assert!(!model.is_open("bread"), "a row without children is neither");
        assert_eq!(model.line(3).map(|(_, open)| open), Some(None));
    }

    #[test]
    fn the_arrows_move_open_and_close() {
        let mut model = Model::new(rows());
        assert!(!model.key(&key("left")), "nothing chosen to close");
        assert!(model.key(&key("down")));
        assert_eq!(chosen(&model), Some("fruits"), "nothing chosen: the first");
        model.key(&key("right"));
        assert_eq!(chosen(&model), Some("apple"), "Right on an open row goes in");
        assert!(model.key(&key("right")), "nothing to open: still the tree's key");
        assert_eq!(chosen(&model), Some("apple"));
        model.key(&key("left"));
        assert_eq!(chosen(&model), Some("fruits"), "Left goes to the parent");
        model.key(&key("left"));
        assert!(!model.is_open("fruits"), "then closes it");
        assert!(model.key(&key("left")), "and does nothing more");
        assert_eq!(chosen(&model), Some("fruits"));
        model.key(&key("right"));
        assert!(model.is_open("fruits"));
        assert_eq!(chosen(&model), Some("fruits"), "Right opens before it goes in");
        model.key(&key("end"));
        assert_eq!(chosen(&model), Some("saw"));
        model.key(&key("down"));
        assert_eq!(chosen(&model), Some("saw"), "the last stays");
        model.key(&key("home"));
        assert_eq!(chosen(&model), Some("fruits"));
        assert!(!model.key(&key("ctrl-down")), "a shortcut");
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "the same id")]
    fn two_rows_with_the_same_id_are_a_mistake() {
        let _ = Model::new(vec![
            TreeRow::new("fruits", "Fruits").child(TreeRow::new("bread", "Bread")),
            TreeRow::new("bread", "Bread"),
        ]);
    }

    #[test]
    fn a_press_opens_and_never_closes() {
        let mut model = Model::new(rows());
        model.press("fruits");
        assert!(model.is_open("fruits"));
        model.set_open("fruits", false);
        model.press("fruits");
        assert!(model.is_open("fruits"));
        model.key(&key("enter"));
        assert!(model.is_open("fruits"), "Enter is a press");
    }

    #[test]
    fn a_choice_hidden_by_a_closed_parent_goes_to_it() {
        let mut model = Model::new(rows());
        model.choose("lemon");
        model.set_open("tools", false);
        assert_eq!(chosen(&model), Some("lemon"), "another parent leaves it");
        model.set_open("fruits", false);
        assert_eq!(chosen(&model), Some("fruits"), "the one shown, not the nearest");
    }

    #[test]
    fn choosing_a_row_opens_its_parents_and_an_unknown_one_changes_nothing() {
        let mut model = Model::new(rows());
        model.set_open("citrus", false);
        model.set_open("fruits", false);
        model.choose("lime");
        assert_eq!(chosen(&model), Some("lime"));
        assert!(shown(&model).contains(&"lime"));
        model.choose("hammer");
        assert_eq!(chosen(&model), Some("lime"));
    }

    #[test]
    fn new_rows_keep_what_is_closed_and_chosen() {
        let mut model = Model::new(rows());
        model.choose("saw");
        model.set_open("citrus", false);
        let mut more = rows();
        more.insert(0, TreeRow::new("water", "water"));
        model.set_rows(more);
        assert_eq!(chosen(&model), Some("saw"));
        assert_eq!(
            shown(&model),
            ["water", "fruits", "apple", "citrus", "bread", "tools", "saw"]
        );

        model.set_rows(vec![TreeRow::new("bread", "bread")]);
        assert_eq!(chosen(&model), None, "a row gone is no longer chosen");
        model.set_rows(rows());
        assert_eq!(chosen(&model), None, "nor when it comes back");
        assert!(!model.is_open("citrus"), "a row that comes back is as it was");
    }

    #[test]
    fn other_rows_show_all_open_then_its_own_as_they_were() {
        let mut model = Model::new(rows());
        model.set_open("citrus", false);
        model.choose("bread");
        let before: Vec<String> = shown(&model).into_iter().map(str::to_owned).collect();

        let found = || {
            vec![
                TreeRow::new("fruits", "fruits")
                    .child(TreeRow::new("citrus", "citrus").child(TreeRow::new("lime", "lime"))),
            ]
        };
        model.set_filtered(Some(found()));
        assert_eq!(shown(&model), ["fruits", "citrus", "lime"], "all open");
        assert_eq!(chosen(&model), Some("bread"), "still chosen, not shown");
        assert_eq!(model.chosen_line(), None);
        model.set_open("fruits", false);
        model.set_filtered(Some(found()));
        assert_eq!(shown(&model), ["fruits", "citrus", "lime"], "open again, given again");
        model.set_open("fruits", false);
        model.set_filtered(None);
        assert_eq!(shown(&model), before);
        assert_eq!(chosen(&model), Some("bread"));

        // Chosen among them, a row of its own shows in its own; another is no longer chosen.
        model.set_filtered(Some(found()));
        model.go(Move::Next);
        assert_eq!(chosen(&model), Some("fruits"), "none shown is chosen: the first");
        model.choose("lime");
        model.set_filtered(None);
        assert_eq!(chosen(&model), Some("lime"));
        assert!(shown(&model).contains(&"lime"));
        model.set_filtered(Some(vec![TreeRow::new("a match", "a match")]));
        model.choose("a match");
        model.set_filtered(None);
        assert_eq!(chosen(&model), None);
    }

    #[test]
    fn a_closed_row_says_what_is_wrong_under_it_once() {
        let row = |id: &'static str| TreeRow::new(id, id);
        let mut model = Model::new(vec![row("fruits").children([
            row("apple").mark("rotten"),
            row("citrus").children([row("lemon").mark("rotten"), row("lime").mark("dry")]),
        ])]);
        assert_eq!(model.mark(0), None, "open, its children say it");
        assert_eq!(model.mark(1).as_deref(), Some("rotten"));
        model.set_open("fruits", false);
        assert_eq!(model.mark(0).as_deref(), Some("rotten, dry"));
    }
}
