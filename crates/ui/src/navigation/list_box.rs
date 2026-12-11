use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::component::{StyledExt as _, ThemeStyled as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ElementId, FocusHandle, KeyDownEvent, ListAlignment, ListOffset, ListState, MouseButton, Pixels,
    Role, SharedString, TestSupportExt as _, WeakFocusHandle, Window, div, px,
};

use gpui_kit::component::menu::ShowContextMenu;
use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};

use crate::keyboard::{self, Along, Move};
use crate::tokens::{Radius, Space};

type SelectHandler = Rc<dyn Fn(&usize, &mut Window, &mut App)>;
type ChooseHandler = Rc<dyn Fn(&[usize], &mut Window, &mut App)>;
type KeyHandler = Rc<dyn Fn(&KeyDownEvent, &mut Window, &mut App) -> bool>;
type RowBuilder = Rc<dyn Fn(usize, &mut Window, &mut App) -> AnyElement>;

/// How far past what shows a virtual list measures its rows, before and after: about a screen,
/// so that the rows the keys go to next are measured.
#[expect(
    clippy::disallowed_methods,
    reason = "how far the engine measures ahead, not a size drawn: no token for it"
)]
const OVERDRAW: Pixels = px(1000.);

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

/// The handle the menu of the list's selected option `id` is reached through, kept with it, and
/// offered to the list drawing it ([`offer_menu`]): its trigger tracks it.
pub(crate) fn offered_menu_keys(id: &ElementId, window: &mut Window, cx: &mut App) -> FocusHandle {
    let keys = window.use_keyed_state((id.clone(), "menu-keys"), cx, |_, cx| cx.focus_handle());
    let keys = keys.read(cx).clone();
    offer_menu(&keys, cx);
    keys
}

/// Offers the menu of the selected option of the list drawing it (`focus`, its
/// [`ContextMenu`](crate::ContextMenu)'s keys): Shift+F10 in the list opens it.
fn offer_menu(focus: &FocusHandle, cx: &mut App) {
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
/// It holds what draws the options and knows only how many there are: its children, all drawn,
/// or, with [`ListBox::rows`], rows it draws itself, only those in view (a virtual list), some of
/// them maybe not options ([`ListBox::options`]: a group's title). Its owner keeps the selection
/// and the focus handle ([`ListBox::focus`]; without one, the list takes no keys): the option
/// selected is the one the keys are on, highlighted while [`ListBox::shows_focus`]
/// ([`Item::highlighted`](crate::Item::highlighted)). When the keys move the selection, a virtual
/// list scrolls the row selected into view.
#[derive(IntoElement)]
pub struct ListBox {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    focus: Option<FocusHandle>,
    count: usize,
    selected: Option<usize>,
    on_select: Option<SelectHandler>,
    on_key: Option<KeyHandler>,
    children: Vec<AnyElement>,
    rows: Option<(usize, RowBuilder)>,
    keys: Option<Rc<[u64]>>,
    options: Option<Rc<[usize]>>,
    scroll: Option<ListScroll>,
    row_height: Option<Pixels>,
    scrollbar: Option<ScrollbarMode>,
    tree: bool,
    multi: Option<Multi>,
    cursor: Option<gpui_kit::Entity<Cursor>>,
    scroll_padding: Option<gpui_kit::Rems>,
}

/// The options chosen in a list where several can be ([`ListBox::multi_select`]): its owner's.
struct Multi {
    chosen: Rc<[usize]>,
    on_change: ChooseHandler,
}

/// Where the keys are in a list where several options can be chosen: the option focused, apart
/// from the one selected, and where a range starts. The list's own, kept between frames.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Cursor {
    focus: Option<usize>,
    anchor: Option<usize>,
    /// The option selected as the list last drew: when its owner selects another (a click), the
    /// focus goes there.
    selected: Option<usize>,
}

impl Cursor {
    /// The option focused: the one selected until the keys move apart from it.
    pub(crate) fn focus(&self) -> Option<usize> {
        self.focus.or(self.selected)
    }

    /// Where a range starts: the last option toggled or reached without Shift.
    fn anchor(&self) -> Option<usize> {
        self.anchor.or_else(|| self.focus())
    }
}

/// The options chosen once `at` is toggled among `chosen`, or among the one `selected` when none
/// is chosen yet (the row open counts as chosen), in order.
fn toggled(chosen: &[usize], selected: Option<usize>, at: usize) -> Vec<usize> {
    let mut next: Vec<usize> = if chosen.is_empty() {
        selected.into_iter().collect()
    } else {
        chosen.to_vec()
    };
    match next.iter().position(|option| *option == at) {
        Some(found) => {
            next.remove(found);
        }
        None => next.push(at),
    }
    next.sort_unstable();
    next.dedup();
    next
}

/// The options from `from` to `to`, either way, in order.
fn range(from: usize, to: usize) -> Vec<usize> {
    (from.min(to)..=from.max(to)).collect()
}

/// The scroll of a virtual [`ListBox`]: kept by the list, or by its owner to bring a row into
/// view itself ([`ListBox::track_scroll`]), as a file selected elsewhere is.
#[derive(Clone)]
pub struct ListScroll {
    rows: ListState,
    reveal: Rc<Cell<Option<Pending>>>,
    /// The rows' keys as they last drew ([`ListBox::row_keys`]), if they have some.
    keys: Rc<RefCell<Option<Rc<[u64]>>>>,
    /// Whether the rows not measured yet count as tall as those that are, for the scrollbar, and
    /// how many frames it waited for some to be measured.
    estimate: Rc<Cell<Estimate>>,
}

/// What a virtual list brings into view as it next draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reveal {
    /// The row selected: the keys moved the selection.
    Selected,
    /// A row, by place.
    Row(usize),
}

/// A row to bring into view, and how many frames the list has waited to be laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Pending {
    reveal: Reveal,
    tries: u8,
}

/// The height the rows not measured yet count for: until it is set, the scrollbar knows only
/// the rows measured, about a screen of them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Estimate {
    /// Not set since the rows changed.
    #[default]
    Unset,
    /// Not set, after so many frames waiting for some rows to be measured.
    Waited(u8),
    /// Set.
    Set,
}

/// How many frames a list waits to be laid out, to bring a row into view or to measure some.
const TRIES: u8 = 4;

/// How many rows in view a list measures to guess the height of those it has not drawn.
const SAMPLE: usize = 64;

impl Default for ListScroll {
    fn default() -> Self {
        Self {
            rows: ListState::new(0, ListAlignment::Top, OVERDRAW),
            reveal: Rc::default(),
            keys: Rc::default(),
            estimate: Rc::default(),
        }
    }
}

impl std::fmt::Debug for ListScroll {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ListScroll")
            .field("rows", &self.rows.item_count())
            .field("reveal", &self.reveal.get())
            .field("estimate", &self.estimate.get())
            .finish_non_exhaustive()
    }
}

impl ListScroll {
    /// A list scrolled to its top.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Brings the row at `row` into view as the list next draws.
    pub fn reveal(&self, row: usize) {
        self.ask(Reveal::Row(row));
    }

    fn ask(&self, reveal: Reveal) {
        self.reveal.set(Some(Pending { reveal, tries: 0 }));
    }

    /// Before the list draws its `count` rows (`keys` what each is, if known; `height` theirs
    /// if they share one), `selected` the one selected: holds as many rows, those in view
    /// staying where they are, and brings into view what was asked. Whether it needs another
    /// frame: the list was not laid out yet.
    /// `padding` is the room at the bottom a row brought into view stays above (what covers
    /// the list's foot).
    fn prepare(
        &self,
        count: usize,
        keys: Option<&Rc<[u64]>>,
        height: Option<Pixels>,
        selected: Option<usize>,
        padding: Pixels,
    ) -> bool {
        self.follow(count, keys);
        // Before the estimate, which drops the measures `bring` reads.
        let reveal = self.bring(count, height, selected, padding);
        let measure = self.estimate(count, height);
        measure || reveal
    }

    /// Holds `count` rows. With their `keys`, the rows that came or went are spliced in or out
    /// where they did: the others keep their place on screen and their measures. Without, they are all measured
    /// again and the list keeps its place by number.
    fn follow(&self, count: usize, keys: Option<&Rc<[u64]>>) {
        let keys = keys.filter(|keys| keys.len() == count);
        let old = self.keys.replace(keys.cloned());
        let held = self.rows.item_count();
        match (old, keys) {
            (Some(old), Some(new)) if old.len() == held => {
                let changes = changes(&old, new);
                // From the last, so that the places of those before still hold.
                for (range, rows) in changes.iter().rev() {
                    self.rows.splice(range.clone(), *rows);
                }
                if !changes.is_empty() {
                    self.estimate.set(Estimate::Unset);
                }
            }
            _ if held != count => {
                let top = self.rows.logical_scroll_top();
                self.rows.reset(count);
                self.estimate.set(Estimate::Unset);
                if top.item_ix > 0 || top.offset_in_item > Pixels::ZERO {
                    self.rows.scroll_to(top);
                }
            }
            _ => {}
        }
    }

    /// Makes the rows not measured count as tall as `height`, or as those measured in view on
    /// average, so that the scrollbar is as long as the whole list. Whether it needs another
    /// frame to measure some.
    fn estimate(&self, count: usize, height: Option<Pixels>) -> bool {
        let waited = match self.estimate.get() {
            Estimate::Set => return false,
            _ if count == 0 => return false,
            Estimate::Unset => 0,
            Estimate::Waited(frames) => frames,
        };
        match height.or_else(|| self.average(count)) {
            Some(height) => {
                // The rows with neither a measure nor an estimate take it; those measured keep
                // their height as an estimate, measured again as they show.
                let _ = self.rows.clone().with_uniform_item_height(height);
                self.estimate.set(Estimate::Set);
                false
            }
            None if waited < TRIES => {
                self.estimate.set(Estimate::Waited(waited + 1));
                true
            }
            None => false,
        }
    }

    /// The average height of the rows measured from the top of what shows, if any are.
    fn average(&self, count: usize) -> Option<Pixels> {
        if self.rows.viewport_bounds().size.height <= Pixels::ZERO {
            return None;
        }
        let top = self.rows.logical_scroll_top().item_ix;
        let heights: Vec<Pixels> = (top..count.min(top + SAMPLE))
            .map_while(|row| self.rows.bounds_for_item(row).map(|bounds| bounds.size.height))
            .collect();
        #[expect(clippy::cast_precision_loss, reason = "at most SAMPLE rows")]
        let rows = heights.len() as f32;
        (!heights.is_empty()).then(|| heights.into_iter().fold(Pixels::ZERO, |sum, height| sum + height) / rows)
    }

    /// Brings into view the row asked for, if any. Once the list is laid out, where a row goes
    /// is known as it is asked: at the top when it is above or not measured yet, just enough
    /// when it is measured below. Whether it needs another frame: the list is not laid out yet.
    fn bring(&self, count: usize, height: Option<Pixels>, selected: Option<usize>, padding: Pixels) -> bool {
        let Some(pending) = self.reveal.take() else {
            return false;
        };
        let row = match pending.reveal {
            Reveal::Row(row) => Some(row),
            Reveal::Selected => selected,
        };
        let Some(row) = row.filter(|row| *row < count) else {
            return false;
        };
        let mut viewport = self.rows.viewport_bounds();
        if viewport.size.height <= Pixels::ZERO {
            // Not laid out yet: the next frame knows where it is.
            if pending.tries >= TRIES {
                return false;
            }
            self.reveal.set(Some(Pending {
                tries: pending.tries + 1,
                ..pending
            }));
            return true;
        }
        // What covers its foot is not in view.
        viewport.size.height = (viewport.size.height - padding).max(Pixels::ZERO);
        let top = self.rows.logical_scroll_top();
        if let Some(height) = height {
            // All of one height: where it is needs no measure.
            if let Some(to) = nearest(top, row, height, viewport.size.height) {
                self.rows.scroll_to(to);
            }
            return false;
        }
        let at_top = ListOffset {
            item_ix: row,
            offset_in_item: Pixels::ZERO,
        };
        let above = row < top.item_ix || (row == top.item_ix && top.offset_in_item > Pixels::ZERO);
        match self.rows.bounds_for_item(row) {
            // Above what shows: at the top.
            _ if above => self.rows.scroll_to(at_top),
            // Shown whole, or its top at the list's when it is taller.
            Some(bounds)
                if bounds.top() >= viewport.top()
                    && (bounds.bottom() <= viewport.bottom() || bounds.top() <= viewport.top()) => {}
            // Measured below, with the rows before it: just enough to show it.
            Some(bounds) => self.rows.scroll_by(if bounds.size.height > viewport.size.height {
                bounds.top() - viewport.top()
            } else {
                bounds.bottom() - viewport.bottom()
            }),
            // Not measured, far below: at the top (the last row goes to the bottom, the list not
            // scrolling past its end).
            None => self.rows.scroll_to(at_top),
        }
        false
    }
}

/// What changed from the rows keyed `old` to those keyed `new`: the ranges of `old` each
/// replaced by so many rows, in order, between the rows found in both (in the same order). A row
/// whose key is found further on in `new` stays, the rows before it in `new` inserted; one not
/// found goes. Keys found twice in `new` count as not found. Empty when nothing changed.
fn changes(old: &[u64], new: &[u64]) -> Vec<(std::ops::Range<usize>, usize)> {
    if old == new {
        return Vec::new();
    }
    let mut places: HashMap<u64, Option<usize>> = HashMap::with_capacity(new.len());
    for (at, key) in new.iter().enumerate() {
        places.entry(*key).and_modify(|place| *place = None).or_insert(Some(at));
    }
    let mut changes = Vec::new();
    // The next row of `new` not matched yet, and the first of `old` since the last match.
    let (mut next, mut from) = (0, 0);
    for (at, key) in old.iter().enumerate() {
        let Some(&Some(place)) = places.get(key) else {
            continue;
        };
        if place < next {
            continue;
        }
        if at > from || place > next {
            changes.push((from..at, place - next));
        }
        (next, from) = (place + 1, at + 1);
    }
    if old.len() > from || new.len() > next {
        changes.push((from..old.len(), new.len() - next));
    }
    changes
}

/// Where a list of rows of one `height`, at `top` in a `viewport` that tall, scrolls to show the
/// row at `row` (just enough), if it must.
fn nearest(top: ListOffset, row: usize, height: Pixels, viewport: Pixels) -> Option<ListOffset> {
    #[expect(clippy::cast_precision_loss, reason = "rows far below 2^23")]
    let at = |row: usize| height * row as f32;
    let shown = at(top.item_ix) + top.offset_in_item;
    let (row_top, row_bottom) = (at(row), at(row) + height);
    let y = if row_top < shown {
        row_top
    } else if row_bottom > shown + viewport {
        (row_bottom - viewport).max(Pixels::ZERO)
    } else {
        return None;
    };
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a row's place")]
    let item_ix = (y / height).floor() as usize;
    Some(ListOffset {
        item_ix,
        offset_in_item: y - at(item_ix),
    })
}

/// An option of a [`ListBox`] that says where it is among them all, drawn or not: a virtual list
/// draws only some, and assistive technology counts those it is given.
pub trait ListOption: IntoElement {
    /// Its place among the list's options, from 1, of `count`.
    #[must_use]
    fn position(self, position: usize, count: usize) -> Self;

    /// In a list where several can be chosen ([`ListBox::multi_select`]): whether it is among
    /// those chosen (selected), and whether the keys are on it (highlighted, without the tint
    /// when not chosen); over what its owner said. An option that cannot show it keeps its look.
    #[must_use]
    fn choice(self, chosen: bool, focused: bool) -> Self
    where
        Self: Sized,
    {
        let _ = (chosen, focused);
        self
    }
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
            on_key: None,
            children: Vec::new(),
            rows: None,
            keys: None,
            options: None,
            scroll: None,
            row_height: None,
            scrollbar: None,
            tree: false,
            multi: None,
            cursor: None,
            scroll_padding: None,
        }
    }

    /// Its owner's focus handle: the list is a tab stop and takes the keys.
    #[must_use]
    pub fn focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    /// How many options it has, when its children draw them ([`ListBox::rows`] counts its own).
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

    /// Keys its owner handles before the list does, given the key: whether it took it (a tree's
    /// Left and Right). A key taken, by it or by the list, brings the selection into view.
    #[must_use]
    pub fn on_key(mut self, handler: impl Fn(&KeyDownEvent, &mut Window, &mut App) -> bool + 'static) -> Self {
        self.on_key = Some(Rc::new(handler));
        self
    }

    /// Draws `count` rows itself instead of its children, only those in view as it scrolls (a
    /// virtual list); `build` makes the one at a place when it shows, maybe several times a
    /// frame. Without [`ListBox::options`], each row is an option. A virtual list fills the room
    /// its owner gives it (`flex_1`, `size_full`): it is not as tall as its rows.
    #[must_use]
    pub fn rows<E: IntoElement>(
        mut self,
        count: usize,
        build: impl Fn(usize, &mut Window, &mut App) -> E + 'static,
    ) -> Self {
        self.rows = Some((
            count,
            Rc::new(move |row, window, cx| build(row, window, cx).into_any_element()),
        ));
        self
    }

    /// What each of its [`rows`](ListBox::rows) is, by place: a key per row, the same for the
    /// same row from one frame to the next. When rows come or go (a group folds), the rows in
    /// view then stay where they are, and the others keep their measures. Keys of another
    /// number than the rows' are left out.
    #[must_use]
    pub fn row_keys(mut self, keys: impl Into<Rc<[u64]>>) -> Self {
        self.keys = Some(keys.into());
        self
    }

    /// The height its [`rows`](ListBox::rows) share, if they do: a row far from what shows is
    /// brought into view at once, and the list need not measure them.
    #[must_use]
    pub fn row_height(mut self, height: impl Into<Pixels>) -> Self {
        self.row_height = Some(height.into());
        self
    }

    /// When the scrollbar of its [`rows`](ListBox::rows) shows: by default as the theme says
    /// (as they scroll), as every scroll area of the kit.
    #[must_use]
    pub fn scrollbar_mode(mut self, mode: ScrollbarMode) -> Self {
        self.scrollbar = Some(mode);
        self
    }

    /// Of its [`rows`](ListBox::rows), those that are options, by place, in order: the keys pass
    /// the others (a group's title, which has keys of its own). The options' count is theirs.
    #[must_use]
    pub fn options(mut self, rows: impl Into<Rc<[usize]>>) -> Self {
        self.options = Some(rows.into());
        self
    }

    /// The scroll of its [`rows`](ListBox::rows), kept by its owner to bring a row into view
    /// itself ([`ListScroll::reveal`]).
    #[must_use]
    pub fn track_scroll(mut self, scroll: &ListScroll) -> Self {
        self.scroll = Some(scroll.clone());
        self
    }

    /// A tree (the WAI-ARIA [tree view](https://www.w3.org/WAI/ARIA/apg/patterns/treeview/))
    /// rather than a list: the same keys, Left and Right its owner's ([`ListBox::on_key`]); its
    /// rows are tree items.
    #[must_use]
    pub fn tree(mut self) -> Self {
        self.tree = true;
        self
    }

    /// Lets several of its options be chosen at once, as the WAI-ARIA listbox's
    /// multi-selection: `chosen` are their places, its owner's; `on_change` is given those chosen
    /// once a click or a key changes them, in order. The option [`selected`](ListBox::selected)
    /// stays the one the plain keys and clicks select (the item open), and counts as chosen while
    /// none is.
    ///
    /// The list then keeps a focus of its own, apart from the option selected: Shift with Up, Down, Home or End chooses the options from
    /// where it started to where it goes, Ctrl/Cmd with them moves the focus alone, Ctrl/Cmd+Space
    /// toggles the option focused, Escape clears; Ctrl/Cmd+click toggles an option, Shift+click
    /// chooses a range. A plain key or click selects an option as usual and clears those chosen.
    /// For a virtual list ([`ListBox::rows`]).
    #[must_use]
    pub fn multi_select(
        mut self,
        chosen: impl Into<Rc<[usize]>>,
        on_change: impl Fn(&[usize], &mut Window, &mut App) + 'static,
    ) -> Self {
        self.multi = Some(Multi {
            chosen: chosen.into(),
            on_change: Rc::new(on_change),
        });
        self
    }

    /// Keeps where the keys are in `cursor`, its owner's, rather than in its own
    /// state: for an owner that draws its rows to read it as they draw.
    #[must_use]
    pub(crate) fn cursor(mut self, cursor: gpui_kit::Entity<Cursor>) -> Self {
        self.cursor = Some(cursor);
        self
    }

    /// The room at its foot that something covers (a [`SelectionBar`](crate::SelectionBar)): a
    /// row the keys bring into view stays above it.
    #[must_use]
    pub(crate) fn scroll_padding_bottom(mut self, padding: gpui_kit::Rems) -> Self {
        self.scroll_padding = Some(padding);
        self
    }

    /// Whether the option selected shows the focus ring: the list has the focus, from the
    /// keyboard.
    #[must_use]
    pub fn shows_focus(focus: &FocusHandle, window: &Window) -> bool {
        focus.is_focused(window) && window.last_input_was_keyboard()
    }
}

/// The keys' place in the list `id` where several options can be chosen, kept by whoever calls
/// it, in their element's scope.
pub(crate) fn cursor(id: &ElementId, window: &mut Window, cx: &mut App) -> gpui_kit::Entity<Cursor> {
    window.use_keyed_state((id.clone(), "cursor"), cx, |_, _| Cursor::default())
}

/// The place a key down selects among `count` options, from `selected`, if it selects one: the
/// keys of every list and tree.
pub(crate) fn target(event: &gpui_kit::KeyDownEvent, count: usize, selected: Option<usize>) -> Option<usize> {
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

impl ListBox {
    /// The scroll of its `rows` (`options` those that are, by place), ready to draw: as many
    /// rows, and what was asked brought into view, from `at` the option the keys are on.
    fn scroll_for(
        &mut self,
        rows: usize,
        options: Option<&[usize]>,
        at: Option<usize>,
        window: &mut Window,
        cx: &mut App,
    ) -> ListScroll {
        let scroll = self.scroll.take().unwrap_or_else(|| {
            window
                .use_keyed_state((self.id.clone(), "scroll"), cx, |_, _| ListScroll::default())
                .read(cx)
                .clone()
        });
        let row = at.and_then(|at| match options {
            Some(options) => options.get(at.min(options.len().checked_sub(1)?)).copied(),
            None => Some(at.min(rows.checked_sub(1)?)),
        });
        let padding = self
            .scroll_padding
            .map_or(Pixels::ZERO, |padding| padding.to_pixels(window.rem_size()));
        if scroll.prepare(rows, self.keys.as_ref(), self.row_height, row, padding) {
            window.request_animation_frame();
        }
        scroll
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
        let options = self.options.take();
        let count = match (&options, &self.rows) {
            (Some(options), _) => options.len(),
            (None, Some((rows, _))) => *rows,
            (None, None) => self.count,
        };
        let (selected, on_select, on_key) = (self.selected, self.on_select.take(), self.on_key.take());
        let scrollbar = self.scrollbar;
        // Several can be chosen: the keys' own place.
        let own = self.cursor.take();
        let choosing = self.multi.take().map(|multi| {
            let cursor = own.unwrap_or_else(|| cursor(&self.id, window, cx));
            Choosing::new(multi, cursor, selected, cx)
        });
        // The option the keys go on from: the one focused, the one selected unless several can be
        // chosen.
        let at = choosing
            .as_ref()
            .map_or(selected, |choosing| choosing.cursor.read(cx).focus());
        let focused = self
            .focus
            .as_ref()
            .filter(|focus| focus.is_focused(window))
            .map(FocusHandle::downgrade);
        // Nothing selected, no option shows the focus: the list does.
        let ring = at.is_none() && focused.is_some() && window.last_input_was_keyboard();
        // Its selected option offers its menu again as it draws, after this.
        let menus = cx.default_global::<OptionMenus>();
        if let Some(list) = &focused {
            menus.take(list);
        }
        menus.drawing.clone_from(&focused);
        // A virtual list: its rows' scroll, which brings the one selected into view.
        let rows = self.rows.take().map(|(rows, build)| {
            let scroll = self.scroll_for(rows, options.as_deref(), at, window, cx);
            (scroll, build)
        });
        let reveal = rows.as_ref().map(|(scroll, _)| scroll.clone());
        let keyed = choosing.clone();
        let clicked = choosing.zip(self.focus.clone());
        let lines = options.clone();
        (div()
            .id(self.id)
            .test_support()
            .role(if self.tree { Role::Tree } else { Role::ListBox })
            .aria_label(self.label)
            .when_some(self.focus, |list, focus| {
                let (click, menu) = (focus.clone(), focus.clone());
                let keys = ListKeys {
                    focus: focus.clone(),
                    count,
                    selected,
                    at,
                    on_select,
                    on_key,
                    choosing: keyed,
                    reveal,
                };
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
                    .on_key_down(move |event, window, cx| keys.handle(event, window, cx))
            })
            .when(ring, |list| {
                list.rounded(Radius::Md.get(cx)).focus_ring_style(window, cx)
            })
            .map(|list| match rows {
                Some((scroll, build)) => list
                    .relative()
                    .min_h_0()
                    .child(
                        // The room its owner gives it. Not as tall as its rows (gpui's inferred
                        // size): that measures rows outside of the frame's layout, and in gpui
                        // 0.3.16 each frame then takes longer than the one before.
                        gpui_kit::list(scroll.rows.clone(), move |row, window, cx| {
                            // Its rows draw after every list's render: each offers its menu to its
                            // own list ([`offer_menu`]), not to the last one rendered.
                            cx.default_global::<OptionMenus>().drawing.clone_from(&focused);
                            let drawn = build(row, window, cx);
                            // Several can be chosen: its clicks with Shift or Ctrl/Cmd choose.
                            match &clicked {
                                Some((choosing, list)) => {
                                    let option = match &lines {
                                        Some(lines) => lines.binary_search(&row).ok(),
                                        None => Some(row),
                                    };
                                    choosing.clicks(drawn, option, selected, list)
                                }
                                None => drawn,
                            }
                        })
                        .size_full()
                        .min_h_0()
                        // The scrollbar's room: it hides nothing at the end of the rows.
                        .pr(Space::Md),
                    )
                    // At the rows' right, in the theme's colours: as the kit's scroll areas show
                    // theirs.
                    .child(
                        Scrollbar::vertical(&scroll.rows)
                            .id("scrollbar")
                            .when_some(scrollbar, Scrollbar::mode),
                    ),
                None => list.children(self.children),
            }))
        .refine_style(&style)
    }
}

/// What a [`ListBox`]'s keys do, as it drew.
struct ListKeys {
    focus: FocusHandle,
    count: usize,
    selected: Option<usize>,
    /// The option the keys go on from.
    at: Option<usize>,
    on_select: Option<SelectHandler>,
    on_key: Option<KeyHandler>,
    choosing: Option<Choosing>,
    reveal: Option<ListScroll>,
}

impl ListKeys {
    /// A key down in the list: its owner's keys, then choosing several, then the plain keys.
    fn handle(&self, event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
        // Only its own keys: a control in it (a group's header) keeps its arrows.
        if !self.focus.is_focused(window) {
            return;
        }
        let took = self.on_key.as_ref().is_some_and(|handler| handler(event, window, cx))
            || self
                .choosing
                .as_ref()
                .is_some_and(|choosing| choosing.key(event, self.count, self.selected, window, cx))
            || match (target(event, self.count, self.at), &self.on_select) {
                (Some(to), Some(handler)) => {
                    handler(&to, window, cx);
                    if let Some(choosing) = &self.choosing {
                        choosing.selected_one(to, window, cx);
                    }
                    true
                }
                _ => false,
            };
        if took {
            cx.stop_propagation();
            // The selection the key leaves, in view as the list draws again.
            if let Some(scroll) = &self.reveal {
                scroll.ask(Reveal::Selected);
            }
        }
    }
}

/// A list where several options can be chosen, as it draws: its owner's options chosen, and
/// where its keys are.
#[derive(Clone)]
struct Choosing {
    multi: Rc<Multi>,
    cursor: gpui_kit::Entity<Cursor>,
}

impl Choosing {
    /// Its owner's `multi`, the keys at `cursor`, which go to the option `selected` when its owner
    /// selects another (a click on a row).
    fn new(multi: Multi, cursor: gpui_kit::Entity<Cursor>, selected: Option<usize>, cx: &mut App) -> Self {
        cursor.update(cx, |cursor, _| {
            if cursor.selected != selected {
                *cursor = Cursor {
                    selected,
                    ..Cursor::default()
                };
            }
        });
        Self {
            multi: Rc::new(multi),
            cursor,
        }
    }

    /// Tells its owner the options now chosen.
    fn change(&self, chosen: &[usize], window: &mut Window, cx: &mut App) {
        (self.multi.on_change)(chosen, window, cx);
    }

    /// Moves the keys to `focus`, a range starting at `anchor`.
    fn go(&self, focus: usize, anchor: usize, cx: &mut App) {
        self.cursor.update(cx, |cursor, cx| {
            cursor.focus = Some(focus);
            cursor.anchor = Some(anchor);
            cx.notify();
        });
    }

    /// A key down, before the plain keys, among `count` options, `selected` the one selected:
    /// whether it took it.
    fn key(
        &self,
        event: &KeyDownEvent,
        count: usize,
        selected: Option<usize>,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let now = *self.cursor.read(cx);
        if keyboard::cancels(event) {
            if self.multi.chosen.is_empty() {
                return false;
            }
            self.change(&[], window, cx);
            return true;
        }
        if keyboard::toggles(event, cx) {
            let Some(at) = now.focus() else {
                return false;
            };
            self.go(at, at, cx);
            self.change(&toggled(&self.multi.chosen, selected, at), window, cx);
            return true;
        }
        let Some((step, along)) = keyboard::moves_along(event, cx) else {
            return false;
        };
        if count == 0 {
            return false;
        }
        let to = match (now.focus(), step) {
            (Some(at), step) => step.from(at, count),
            // Nothing focused yet: End goes to the last, the others to the first.
            (None, Move::Last) => count - 1,
            (None, _) => 0,
        };
        let anchor = now.anchor().unwrap_or(to);
        self.go(to, anchor, cx);
        if along == Along::Extend {
            self.change(&range(anchor, to), window, cx);
        }
        true
    }

    /// A plain key selected the option `at`: those chosen are cleared, and the keys go on from it.
    fn selected_one(&self, at: usize, window: &mut Window, cx: &mut App) {
        self.go(at, at, cx);
        if !self.multi.chosen.is_empty() {
            self.change(&[], window, cx);
        }
    }

    /// The row `drawn` of the option at `option`, if it is one, its mouse downs seen before its
    /// own click: Shift chooses a range, Ctrl/Cmd toggles it (and the row's click is not told,
    /// the focus going to the `list`); a plain click leaves the row's click to select it, and
    /// clears those chosen.
    fn clicks(
        &self,
        drawn: AnyElement,
        option: Option<usize>,
        selected: Option<usize>,
        list: &FocusHandle,
    ) -> AnyElement {
        let Some(option) = option else {
            return drawn;
        };
        let (choosing, list) = (self.clone(), list.clone());
        div()
            .capture_any_mouse_down(move |event, window, cx| {
                if event.button != MouseButton::Left {
                    return;
                }
                let now = *choosing.cursor.read(cx);
                let next = if event.modifiers == gpui_kit::Modifiers::shift() {
                    let anchor = now.anchor().unwrap_or(option);
                    choosing.go(option, anchor, cx);
                    range(anchor, option)
                } else if event.modifiers == gpui_kit::Modifiers::secondary_key(cx) {
                    choosing.go(option, option, cx);
                    toggled(&choosing.multi.chosen, selected, option)
                } else {
                    if !event.modifiers.modified() {
                        choosing.selected_one(option, window, cx);
                    }
                    return;
                };
                cx.stop_propagation();
                window.focus(&list, cx);
                choosing.change(&next, window, cx);
            })
            .child(drawn)
            .into_any_element()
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
            .field("rows", &self.rows.as_ref().map(|(rows, _)| *rows))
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

    #[test]
    fn rows_that_come_or_go_are_spliced_where_they_do() {
        assert_eq!(changes(&[1, 2, 3], &[1, 2, 3]), [], "nothing changed");
        assert_eq!(changes(&[1, 2, 3, 4], &[1, 4]), [(1..3, 0)], "a group folded");
        assert_eq!(changes(&[1, 4], &[1, 2, 3, 4]), [(1..1, 2)], "and opened");
        assert_eq!(changes(&[1, 2], &[1, 2, 3]), [(2..2, 1)], "a row at the end");
        assert_eq!(changes(&[1, 2, 3], &[0, 1, 2, 3]), [(0..0, 1)], "a row at the start");
        assert_eq!(changes(&[1, 2, 3], &[4, 5]), [(0..3, 2)], "all of them");
        assert_eq!(changes(&[], &[1]), [(0..0, 1)]);
        // A group of two rows gains one, the next group (title 10) loses its last.
        assert_eq!(
            changes(&[0, 1, 2, 10, 11, 12, 13, 20], &[0, 1, 2, 3, 10, 11, 12, 20]),
            [(3..3, 1), (6..7, 0)],
            "two groups, two splices"
        );
        assert_eq!(changes(&[1, 1, 2], &[1, 2]), [(1..2, 0)], "a key twice in the old rows");
        assert_eq!(
            changes(&[1, 2], &[1, 1, 2]),
            [(0..1, 2)],
            "a key twice in the new: not found"
        );
    }

    #[test]
    #[expect(clippy::disallowed_methods, reason = "plain numbers make the arithmetic plain")]
    fn rows_of_one_height_scroll_just_enough_to_show_one() {
        let at = |item_ix, offset| ListOffset {
            item_ix,
            offset_in_item: px(offset),
        };
        let (height, viewport) = (px(10.), px(35.));
        assert_eq!(nearest(at(0, 0.), 2, height, viewport), None, "in view");
        assert_eq!(
            nearest(at(0, 0.), 3, height, viewport),
            Some(at(0, 5.)),
            "at the bottom"
        );
        assert_eq!(nearest(at(0, 0.), 99, height, viewport), Some(at(96, 5.)));
        assert_eq!(
            nearest(at(96, 5.), 10, height, viewport),
            Some(at(10, 0.)),
            "at the top"
        );
    }
}
