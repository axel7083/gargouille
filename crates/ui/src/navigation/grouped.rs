use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash as _, Hasher as _};
use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Entity, FocusHandle, SharedString, Window, div};

use crate::tokens::Space;
use crate::{Choice, ChosenChange, Collapsible, ListBox, ListOption, OptionFocus, SelectionBar};

type ToggleHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;
type SelectHandler = Rc<dyn Fn(&(usize, usize), &mut Window, &mut App)>;
type ChooseHandler = Rc<dyn Fn(&[SharedString], &mut Window, &mut App)>;
/// Builds a group's row at a place, given its place among the list's options and their count,
/// and, where several can be chosen, whether it is chosen and focused ([`ListOption::choice`]).
type RowBuilder = Rc<dyn Fn(usize, (usize, usize), Option<Choice>, &mut Window, &mut App) -> AnyElement>;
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
    show_focus: bool,
    after_count: Option<TrailingBuilder>,
    trailing: Option<TrailingBuilder>,
    rows: usize,
    build: Option<RowBuilder>,
    keys: Option<Rc<[SharedString]>>,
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
            show_focus: false,
            after_count: None,
            trailing: None,
            rows: 0,
            build: None,
            keys: None,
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

    /// Shows its title's focus ring without the focus: for a story.
    #[must_use]
    pub fn show_focus(mut self, show: bool) -> Self {
        self.show_focus = show;
        self
    }

    /// Something right after its count, built as the title shows: an [`InfoTip`](crate::InfoTip)
    /// on what the count leaves out ("1 of them ruled out by your rules"). A click or a key on it
    /// does not fold the group.
    #[must_use]
    pub fn after_count<E: IntoElement>(mut self, build: impl Fn(&mut Window, &mut App) -> E + 'static) -> Self {
        self.after_count = Some(Rc::new(move |window, cx| build(window, cx).into_any_element()));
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
        self.build = Some(Rc::new(move |at, (position, of), choice, window, cx| {
            let row = build(at, window, cx).position(position, of);
            match choice {
                Some(choice) => row.choice(choice),
                None => row,
            }
            .into_any_element()
        }));
        self
    }

    /// What each of its rows is, by place: what a multi-selection holds
    /// ([`GroupedList::multi_select`]), the same key for the same row from one frame to the next
    /// (an item's), so that it stays chosen as rows come, go or move.
    #[must_use]
    pub fn row_keys(mut self, keys: impl Into<Rc<[SharedString]>>) -> Self {
        self.keys = Some(keys.into());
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
        let mut part = Collapsible::new(self.id.clone(), self.title.clone())
            .open(self.open)
            .show_focus(self.show_focus);
        if let Some(count) = self.count {
            part = part.count(count);
        }
        if let Some(after) = &self.after_count {
            part = part.after_count(after(window, cx));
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

/// A list in groups that fold: the agent's (Needs you, For your information, Dismissed,
/// Done), a task's status, what a change waits on, views in Work and Personal. A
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
    multi: Option<(Rc<[SharedString]>, ChooseHandler)>,
    bar: Option<SelectionBar>,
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
            multi: None,
            bar: None,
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

    /// Lets several rows be chosen at once ([`ListBox::multi_select`], with [`keys`](Self::keys)):
    /// `chosen` are their keys ([`ListGroup::row_keys`]), its owner's; `on_change` is given the
    /// keys chosen once a click or a key changes them, in the list's order. A key chosen in a
    /// folded group stays chosen; clearing clears it too. The row selected ([`keys`](Self::keys))
    /// stays the one open, and counts as chosen while none is. While some are, the rows show
    /// which ([`ListOption::choice`]), and the focus apart from them.
    #[must_use]
    pub fn multi_select(
        mut self,
        chosen: impl Into<Rc<[SharedString]>>,
        on_change: impl Fn(&[SharedString], &mut Window, &mut App) + 'static,
    ) -> Self {
        self.multi = Some((chosen.into(), Rc::new(on_change)));
        self
    }

    /// What to do with the rows chosen ([`GroupedList::multi_select`]): floating over its foot
    /// while two or more are, with room under its last row to scroll it above the bar.
    #[must_use]
    pub fn selection_bar(mut self, bar: SelectionBar) -> Self {
        self.bar = Some(bar);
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
    /// The room under the last row for a [`SelectionBar`] over the list's foot.
    Room,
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
/// its place; a row by its own key when its group gives them (`row_keys`, by group), so that it
/// keeps it as rows come, go or move, else by its group's place and its own.
fn keys(lines: &[Line], row_keys: &[Option<Rc<[SharedString]>>]) -> Rc<[u64]> {
    lines
        .iter()
        .map(|line| match *line {
            Line::Title(group) => (group as u64) << 32,
            Line::Row { group, at, .. } => match row_keys
                .get(group)
                .and_then(Option::as_ref)
                .and_then(|keys| keys.get(at))
            {
                Some(key) => row_key(key),
                None => ((group as u64) << 32) | (at as u64 + 1),
            },
            Line::Room => u64::MAX,
        })
        .collect()
}

/// The line key of a row keyed `key` by its group: apart from the places, which keep the top bit
/// clear.
fn row_key(key: &SharedString) -> u64 {
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    hasher.finish() | (1 << 63)
}

/// The rows the keyboard goes through, in order (those of the open groups): their places in the
/// list, and in their groups.
fn options(lines: &[Line]) -> (Vec<usize>, Vec<(usize, usize)>) {
    lines
        .iter()
        .enumerate()
        .filter_map(|(line, row)| match *row {
            Line::Row { group, at, .. } => Some((line, (group, at))),
            Line::Title(_) | Line::Room => None,
        })
        .unzip()
}

impl GroupedList {
    /// A group its owner does not open or close keeps its state here, not in its header: the
    /// keys then go through what is open on screen.
    fn keep_opened(&mut self, window: &mut Window, cx: &mut App) {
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
    }
}

impl RenderOnce for GroupedList {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        self.keep_opened(window, cx);
        let shape: Vec<(bool, usize)> = self.groups.iter().map(|group| (group.open, group.shown())).collect();
        let mut lines = lines(&shape);
        let (rows, places) = options(&lines);
        let total = places.len();
        // The selected row's place among the options: past the rows of the open groups before it.
        let selected = self.keys.as_ref().and_then(|keys| {
            let (group, at) = keys.selected?;
            let (open, rows) = *shape.get(group)?;
            (open && at < rows).then(|| shape[..group].iter().map(|(_, rows)| rows).sum::<usize>() + at)
        });
        let row_keys: Vec<Option<Rc<[SharedString]>>> = self.groups.iter().map(|group| group.keys.clone()).collect();
        // Several can be chosen: those chosen that are rows of the list, and where the keys are,
        // read as the rows draw, after the list has drawn.
        let chosen = match (self.multi.take(), &self.keys) {
            (Some((chosen, on_change)), Some(keys)) => Some(RowsChosen::new(
                &chosen,
                on_change,
                &places,
                &row_keys,
                super::choosing::cursor(&self.id, window, cx),
                keys.focus.clone(),
            )),
            _ => None,
        };
        if let Some(chosen) = &chosen {
            chosen.drop_gone(window, cx);
        }
        // The bar while two or more are chosen, and room for it under the last row.
        let bar = shown_bar(
            self.bar.take(),
            self.keys.as_ref(),
            chosen.as_ref(),
            &self.id,
            window,
            cx,
        );
        let room = SelectionBar::room();
        if bar.is_some() {
            lines.push(Line::Room);
        }
        let line_keys = keys(&lines, &row_keys);
        let lines: Rc<[Line]> = lines.into();
        let groups: Rc<[ListGroup]> = self.groups.into();
        let draw = {
            let (lines, chosen) = (lines.clone(), chosen.clone());
            move |line: usize, window: &mut Window, cx: &mut App| match lines[line] {
                // The room between groups, and between rows, the list's own; its sides in each
                // line, so that a row's focus ring is not cut at the list's edge.
                Line::Title(group) => div()
                    .px(Space::Xs)
                    .when(group > 0, |title| title.pt(Space::Xs))
                    .child(groups[group].header(window, cx))
                    .into_any_element(),
                Line::Row { group, at, option } => {
                    let choice = chosen
                        .as_ref()
                        .map(|chosen| chosen.choice(option, selected, window, cx));
                    let row = groups[group]
                        .build
                        .as_ref()
                        .map(|build| build(at, (option + 1, total), choice, window, cx));
                    // Under its group's id, as when the group held its rows: what is in a row
                    // is found in its group.
                    div()
                        .id(groups[group].id.clone())
                        .px(Space::Xs)
                        .when(at > 0, |row| row.pt(Space::Xxs))
                        .children(row)
                        .into_any_element()
                }
                Line::Room => div().h(room).into_any_element(),
            }
        };
        // It fills the room it is given, drawing what shows of it.
        let mut list = ListBox::new(self.id, self.label)
            .size_full()
            .flex()
            .flex_col()
            .rows(lines.len(), draw)
            .row_keys(line_keys.clone())
            .options(rows)
            // A row the keys bring into view stays above the bar.
            .when(bar.is_some(), |list| list.scroll_padding_bottom(room));
        if let Some(keys) = self.keys {
            let on_select = keys.on_select;
            list = list
                .focus(&keys.focus)
                .selected(selected)
                .on_select(move |at, window, cx| {
                    if let Some(place) = places.get(*at) {
                        on_select(place, window, cx);
                    }
                });
            if let Some(chosen) = chosen {
                list = chosen.attach(list);
            }
        }
        over_foot(list, bar, &style)
    }
}

/// `bar`, while two or more rows are `chosen`, its focus tracked; once it is gone with the
/// focus in it (an action that ended the selection), the focus goes back to the list (`keys`).
fn shown_bar(
    bar: Option<SelectionBar>,
    keys: Option<&Keys>,
    chosen: Option<&RowsChosen>,
    id: &ElementId,
    window: &mut Window,
    cx: &mut App,
) -> Option<SelectionBar> {
    let keys = keys?;
    let within = window
        .use_keyed_state((id.clone(), "bar-focus"), cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone();
    match bar {
        Some(bar) if chosen.is_some_and(|chosen| chosen.chosen.len() >= 2) => {
            Some(bar.focus_within(&within, &keys.focus))
        }
        _ => {
            if within.contains_focused(window, cx) {
                let list = keys.focus.clone();
                window.defer(cx, move |window, cx| window.focus(&list, cx));
            }
            None
        }
    }
}

/// `list`, with `bar` over its foot if any (the list keeps its height, the bar covers what
/// scrolls under it), styled as its owner said.
fn over_foot(mut list: ListBox, bar: Option<SelectionBar>, style: &StyleRefinement) -> AnyElement {
    let Some(bar) = bar else {
        list.style().refine(style);
        return list.into_any_element();
    };
    let mut frame = div()
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .child(list.flex_1().min_h_0())
        .child({
            let inset = SelectionBar::inset();
            div().absolute().left(inset).right(inset).bottom(inset).child(bar)
        });
    frame.style().refine(style);
    frame.into_any_element()
}

/// The rows chosen in a [`GroupedList`] where several can be ([`GroupedList::multi_select`]):
/// its owner's keys that are rows of the list, in its order, each option's key, and where the
/// keys are.
#[derive(Clone)]
struct RowsChosen {
    /// The keys chosen that are rows of the list (of open groups or folded), in its order.
    chosen: Rc<[SharedString]>,
    set: Rc<HashSet<SharedString>>,
    /// Each row's place in the list's order, by key, open groups or folded.
    order: Rc<HashMap<SharedString, usize>>,
    /// Each option's key, by place among the options, if its group gave it one.
    keys: Rc<[Option<SharedString>]>,
    on_change: ChooseHandler,
    cursor: Entity<super::choosing::Cursor>,
    focus: FocusHandle,
    /// Whether some keys its owner chose are no row any more.
    dropped: bool,
}

impl RowsChosen {
    /// The keys `chosen` among the rows of the groups keyed `row_keys` (those shown at
    /// `places`): a key that is no row any more drops out. `cursor` is where the list's keys
    /// are, `focus` its focus handle.
    fn new(
        chosen: &[SharedString],
        on_change: ChooseHandler,
        places: &[(usize, usize)],
        row_keys: &[Option<Rc<[SharedString]>>],
        cursor: Entity<super::choosing::Cursor>,
        focus: FocusHandle,
    ) -> Self {
        let order: HashMap<SharedString, usize> = row_keys
            .iter()
            .flatten()
            .flat_map(|keys| keys.iter().cloned())
            .enumerate()
            .map(|(at, key)| (key, at))
            .collect();
        let dropped = chosen.iter().any(|key| !order.contains_key(key));
        let mut resolved: Vec<SharedString> = chosen.iter().filter(|key| order.contains_key(*key)).cloned().collect();
        resolved.sort_by_key(|key| order[key]);
        resolved.dedup();
        let keys = places
            .iter()
            .map(|&(group, at)| row_keys[group].as_ref().and_then(|keys| keys.get(at).cloned()))
            .collect();
        Self {
            set: Rc::new(resolved.iter().cloned().collect()),
            chosen: resolved.into(),
            order: Rc::new(order),
            keys,
            on_change,
            cursor,
            focus,
            dropped,
        }
    }

    /// Tells its owner, after this frame, of the keys chosen that are no row any more: they drop
    /// out, so that what it says of them ("3 selected") holds.
    fn drop_gone(&self, window: &mut Window, cx: &mut App) {
        if self.dropped {
            let (on_change, chosen) = (self.on_change.clone(), self.chosen.clone());
            window.defer(cx, move |window, cx| on_change(&chosen, window, cx));
        }
    }

    /// What the option at `option` is, `selected` the one selected: chosen (the one selected
    /// while none is), focused, its ring showing, open while others are chosen.
    fn choice(&self, option: usize, selected: Option<usize>, window: &Window, cx: &App) -> Choice {
        let key = self.keys.get(option).and_then(Option::as_ref);
        let chosen = if self.set.is_empty() {
            selected == Some(option)
        } else {
            key.is_some_and(|key| self.set.contains(key))
        };
        // The keys are on the row focused if it is still there, else on the one selected.
        let focus = self
            .cursor
            .read(cx)
            .focus_key()
            .and_then(|focus| self.place(focus))
            .or(selected);
        let focus = match (focus == Some(option), ListBox::shows_focus(&self.focus, window)) {
            (false, _) => OptionFocus::Elsewhere,
            (true, false) => OptionFocus::Here,
            (true, true) => OptionFocus::Shown,
        };
        Choice {
            chosen,
            focus,
            open: !self.set.is_empty() && !chosen && selected == Some(option),
        }
    }

    /// The place of the option whose row key (as the list keys its lines) is `key`.
    fn place(&self, key: u64) -> Option<usize> {
        self.keys
            .iter()
            .position(|option| option.as_ref().is_some_and(|option| row_key(option) == key))
    }

    /// Lets `list` choose its options by place, told back to its owner as keys in the list's
    /// order; those of folded groups stay unless all are cleared.
    fn attach(self, list: ListBox) -> ListBox {
        let at: Vec<usize> = self
            .keys
            .iter()
            .enumerate()
            .filter(|(_, key)| key.as_ref().is_some_and(|key| self.set.contains(key)))
            .map(|(at, _)| at)
            .collect();
        let elsewhere = self.chosen.len() - at.len();
        let shown: HashSet<SharedString> = self.keys.iter().flatten().cloned().collect();
        let (chosen, keys, order, on_change) = (self.chosen, self.keys, self.order, self.on_change);
        list.cursor(self.cursor)
            .multi_select(at, move |change, window, cx| {
                let next: Vec<SharedString> = match change {
                    ChosenChange::Cleared => Vec::new(),
                    ChosenChange::Options(at) => {
                        let mut next: Vec<SharedString> = at
                            .iter()
                            .filter_map(|at| keys.get(*at).cloned().flatten())
                            .chain(chosen.iter().filter(|key| !shown.contains(*key)).cloned())
                            .collect();
                        next.sort_by_key(|key| order.get(key).copied().unwrap_or(usize::MAX));
                        next.dedup();
                        next
                    }
                };
                on_change(&next, window, cx);
            })
            .chosen_elsewhere(elsewhere)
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
        let keys = keys(&lines, &[]);
        assert_eq!(keys.len(), lines.len());
        let mut unique = keys.to_vec();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), keys.len(), "a key per line");
        assert_eq!(places, [(0, 0), (0, 1), (2, 0)]);
    }
}
