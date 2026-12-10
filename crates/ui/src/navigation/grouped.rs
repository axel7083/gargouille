use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Entity, FocusHandle, SharedString, Window, div};

use crate::tokens::Space;
use crate::{Collapsible, ListBox, ListOption};

type ToggleHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;
type SelectHandler = Rc<dyn Fn(&(usize, usize), &mut Window, &mut App)>;
/// Builds a group's row at a place, given its place among the list's options and their count.
type RowBuilder = Rc<dyn Fn(usize, (usize, usize), &mut Window, &mut App) -> AnyElement>;
type TrailingBuilder = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// What a [`GroupedList`] needs to move a selection by the keyboard.
struct Keys {
    focus: FocusHandle,
    selected: Option<(usize, usize)>,
    on_select: SelectHandler,
}

/// A group of a [`GroupedList`]: a title that folds what is under it.
pub struct ListGroup {
    id: ElementId,
    title: SharedString,
    count: Option<usize>,
    open: bool,
    trailing: Option<TrailingBuilder>,
    rows: usize,
    build: Option<RowBuilder>,
    on_toggle: Option<ToggleHandler>,
}

impl ListGroup {
    /// A closed group titled `title`.
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            count: None,
            open: false,
            trailing: None,
            rows: 0,
            build: None,
            on_toggle: None,
        }
    }

    /// How many rows it holds, after its title (they may not all be drawn).
    #[must_use]
    pub fn count(mut self, count: usize) -> Self {
        self.count = Some(count);
        self
    }

    /// Whether it is open.
    #[must_use]
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// Something at the end of its title ("rules: 1"), built as the title shows.
    #[must_use]
    pub fn trailing<E: IntoElement>(mut self, build: impl Fn(&mut Window, &mut App) -> E + 'static) -> Self {
        self.trailing = Some(Rc::new(move |window, cx| build(window, cx).into_any_element()));
        self
    }

    /// Its `count` rows: an [`ItemRow`](crate::ItemRow), a [`SessionRow`](crate::SessionRow), a
    /// [`SidebarItem`](crate::SidebarItem). The list draws only those in view: `build` makes
    /// the one at a place as it shows, maybe several times a frame, and the list tells it where
    /// it is among all the options ([`ListOption::position`]).
    #[must_use]
    pub fn rows<R: ListOption + 'static>(
        mut self,
        count: usize,
        build: impl Fn(usize, &mut Window, &mut App) -> R + 'static,
    ) -> Self {
        self.rows = count;
        self.build = Some(Rc::new(move |at, (position, of), window, cx| {
            build(at, window, cx).position(position, of).into_any_element()
        }));
        self
    }

    /// What opening or closing does, given the new state.
    #[must_use]
    pub fn on_toggle(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }

    /// Its title, folding it: the row before its own.
    fn header(&self, window: &mut Window, cx: &mut App) -> Collapsible {
        let mut part = Collapsible::new(self.id.clone(), self.title.clone()).open(self.open);
        if let Some(count) = self.count {
            part = part.count(count);
        }
        if let Some(trailing) = &self.trailing {
            part = part.trailing(trailing(window, cx));
        }
        if let Some(handler) = self.on_toggle.clone() {
            part = part.on_toggle(move |open, window, cx| handler(open, window, cx));
        }
        part
    }

    /// The rows it shows: none when folded.
    fn shown(&self) -> usize {
        if self.open && self.build.is_some() {
            self.rows
        } else {
            0
        }
    }
}

impl std::fmt::Debug for ListGroup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ListGroup")
            .field("id", &self.id)
            .field("title", &self.title)
            .field("rows", &self.rows)
            .finish_non_exhaustive()
    }
}

/// A list in groups that fold: the agent's (Needs you, Handled by the agent, For your
/// information), a task's status, what a change waits on, views in Work and Personal. A
/// [`ListBox`] whose options are its rows: with [`GroupedList::keys`], the keyboard moves the
/// selection through the rows of the open groups. It fills the room it is given and draws only
/// the rows in view, however many there are; the keys scroll the one selected into view.
#[derive(IntoElement)]
pub struct GroupedList {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    groups: Vec<ListGroup>,
    keys: Option<Keys>,
}

impl GroupedList {
    /// An empty list; `label` names it.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
            groups: Vec::new(),
            keys: None,
        }
    }

    /// Adds a group; repeat for several.
    #[must_use]
    pub fn group(mut self, group: ListGroup) -> Self {
        self.groups.push(group);
        self
    }

    /// Makes the keyboard move the selection: `selected` is the row selected (its group's place,
    /// then its own), and `on_select` what selecting a row does (what a click on it does). The
    /// owner keeps `focus`, and highlights the selected row while [`ListBox::shows_focus`].
    #[must_use]
    pub fn keys(
        mut self,
        focus: &FocusHandle,
        selected: Option<(usize, usize)>,
        on_select: impl Fn(&(usize, usize), &mut Window, &mut App) + 'static,
    ) -> Self {
        self.keys = Some(Keys {
            focus: focus.clone(),
            selected,
            on_select: Rc::new(on_select),
        });
        self
    }
}

/// A row of a [`GroupedList`], its groups flattened: a group's title, or one of its rows (an
/// option).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Line {
    /// The title of the group at this place.
    Title(usize),
    /// A row of a group: the group's place, the row's in it, and its place among the options.
    Row { group: usize, at: usize, option: usize },
}

/// The groups' rows, in order: each group's title, then its rows when it is open.
fn lines(groups: &[(bool, usize)]) -> Vec<Line> {
    let mut lines = Vec::with_capacity(
        groups.len()
            + groups
                .iter()
                .map(|(open, rows)| if *open { *rows } else { 0 })
                .sum::<usize>(),
    );
    let mut option = 0;
    for (group, &(open, rows)) in groups.iter().enumerate() {
        lines.push(Line::Title(group));
        if open {
            lines.extend((0..rows).map(|at| Line::Row {
                group,
                at,
                option: option + at,
            }));
            option += rows;
        }
    }
    lines
}

/// A key per line, the same for the same line from one frame to the next: a group's title by
/// its place, a row by its group's and its own.
fn keys(lines: &[Line]) -> Rc<[u64]> {
    lines
        .iter()
        .map(|line| match *line {
            Line::Title(group) => (group as u64) << 32,
            Line::Row { group, at, .. } => ((group as u64) << 32) | (at as u64 + 1),
        })
        .collect()
}

/// The rows the keyboard goes through, in order (those of the open groups): their places in the
/// list, and in their groups.
fn options(lines: &[Line]) -> (Vec<usize>, Vec<(usize, usize)>) {
    lines
        .iter()
        .enumerate()
        .filter_map(|(line, row)| match *row {
            Line::Row { group, at, .. } => Some((line, (group, at))),
            Line::Title(_) => None,
        })
        .unzip()
}

impl RenderOnce for GroupedList {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        // A group its owner does not open or close keeps its state here, not in its header: the
        // keys then go through what is open on screen.
        let opened: Entity<Vec<Option<bool>>> =
            window.use_keyed_state((self.id.clone(), "opened"), cx, |_, _| Vec::new());
        for (at, group) in self.groups.iter_mut().enumerate() {
            if group.on_toggle.is_some() {
                continue;
            }
            group.open = opened.read(cx).get(at).copied().flatten().unwrap_or(group.open);
            let opened = opened.clone();
            group.on_toggle = Some(Rc::new(move |open, _, cx| {
                opened.update(cx, |opened, cx| {
                    if opened.len() <= at {
                        opened.resize(at + 1, None);
                    }
                    opened[at] = Some(*open);
                    cx.notify();
                });
            }));
        }
        let shape: Vec<(bool, usize)> = self.groups.iter().map(|group| (group.open, group.shown())).collect();
        let lines: Rc<[Line]> = lines(&shape).into();
        let (rows, places) = options(&lines);
        let total = places.len();
        let groups: Rc<[ListGroup]> = self.groups.into();
        let draw = {
            let lines = lines.clone();
            move |line: usize, window: &mut Window, cx: &mut App| match lines[line] {
                // The room between groups, and between rows, the list's own; its sides in each
                // line, so that a row's focus ring is not cut at the list's edge.
                Line::Title(group) => div()
                    .px(Space::Xs)
                    .when(group > 0, |title| title.pt(Space::Xs))
                    .child(groups[group].header(window, cx))
                    .into_any_element(),
                Line::Row { group, at, option } => {
                    let row = groups[group]
                        .build
                        .as_ref()
                        .map(|build| build(at, (option + 1, total), window, cx));
                    // Under its group's id, as when the group held its rows: what is in a row
                    // is found in its group.
                    div()
                        .id(groups[group].id.clone())
                        .px(Space::Xs)
                        .when(at > 0, |row| row.pt(Space::Xxs))
                        .children(row)
                        .into_any_element()
                }
            }
        };
        // It fills the room it is given, drawing what shows of it.
        let mut list = ListBox::new(self.id, self.label)
            .size_full()
            .flex()
            .flex_col()
            .rows(lines.len(), draw)
            .row_keys(keys(&lines))
            .options(rows);
        if let Some(keys) = self.keys {
            let on_select = keys.on_select;
            // The selected row's place among the options: past the rows of the open groups
            // before it.
            let selected = keys.selected.and_then(|(group, at)| {
                let (open, rows) = *shape.get(group)?;
                (open && at < rows).then(|| shape[..group].iter().map(|(_, rows)| rows).sum::<usize>() + at)
            });
            list = list
                .focus(&keys.focus)
                .selected(selected)
                .on_select(move |at, window, cx| {
                    if let Some(place) = places.get(*at) {
                        on_select(place, window, cx);
                    }
                });
        }
        list.style().refine(&style);
        list
    }
}

impl Styled for GroupedList {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for GroupedList {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GroupedList")
            .field("id", &self.id)
            .field("groups", &self.groups.len())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_groups_flatten_into_titles_and_the_open_ones_rows() {
        let lines = lines(&[(true, 2), (false, 0), (true, 1)]);
        assert_eq!(
            lines,
            [
                Line::Title(0),
                Line::Row {
                    group: 0,
                    at: 0,
                    option: 0
                },
                Line::Row {
                    group: 0,
                    at: 1,
                    option: 1
                },
                Line::Title(1),
                Line::Title(2),
                Line::Row {
                    group: 2,
                    at: 0,
                    option: 2
                },
            ]
        );
        let (rows, places) = options(&lines);
        assert_eq!(rows, [1, 2, 5], "the titles are not options");
        let keys = keys(&lines);
        assert_eq!(keys.len(), lines.len());
        let mut unique = keys.to_vec();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), keys.len(), "a key per line");
        assert_eq!(places, [(0, 0), (0, 1), (2, 0)]);
    }
}
