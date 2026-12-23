//! A select whose options come once it opens: its owner told, a loading row while they come.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::IndexPath;
use gpui_kit::component::searchable_list::{SearchableListChange, SearchableListDelegate, SearchableListItem};
use gpui_kit::component::select::SelectState;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Focusable as _, FontWeight, SharedString,
    Subscription, Task, TestSupportExt as _, Window, div,
};

use super::search_list::{heading_row, waiting_status};
use crate::tokens::{Space, Typography, TypographyExt as _};
use crate::{Icon, IconName, IconSize};

/// What a [`LazySelectState`] tells its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LazySelectEvent {
    /// Its options opened (a press, Enter, an arrow): once each time.
    Opened,
    /// Its options are wanted: right after the first [`Opened`](Self::Opened), and after the
    /// next one once [`LazySelectState::reload`] asked (at once if they are open). Answer with
    /// [`LazySelectState::set_options`].
    Load,
}

/// Whether a lazy select's options are coming, and what it says while they do: one for the
/// state, its options, and its [`Select`](crate::Select).
#[derive(Clone)]
pub(crate) struct Waiting {
    text: SharedString,
    on: Rc<Cell<bool>>,
    /// What is typed in its search, so options that come are found by it too.
    query: Rc<RefCell<String>>,
}

impl Waiting {
    /// What it says while the options come, if they are coming.
    pub(crate) fn text(&self) -> Option<SharedString> {
        self.on.get().then(|| self.text.clone())
    }
}

/// A [`LazySelectState`]'s options: those its owner gave, and while more come, a loading row at
/// the head of the list. Made by the state, never by its owner.
pub struct LazyOptions<D> {
    items: D,
    waiting: Waiting,
}

impl<D> std::fmt::Debug for LazyOptions<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LazyOptions")
            .field("loading", &self.waiting.on.get())
            .finish_non_exhaustive()
    }
}

impl<D: SearchableListDelegate> SearchableListDelegate for LazyOptions<D> {
    type Item = D::Item;

    fn sections_count(&self, cx: &App) -> usize {
        self.items.sections_count(cx)
    }

    #[expect(
        deprecated,
        reason = "a group's title comes from it: SearchableVec<SelectGroup> has no other"
    )]
    fn section(&self, section: usize) -> Option<AnyElement> {
        self.items.section(section)
    }

    fn items_count(&self, section: usize) -> usize {
        self.items.items_count(section)
    }

    fn item(&self, ix: IndexPath) -> Option<&Self::Item> {
        self.items.item(ix)
    }

    fn position<V>(&self, value: &V) -> Option<IndexPath>
    where
        Self::Item: SearchableListItem<Value = V>,
        V: PartialEq,
    {
        self.items.position(value)
    }

    fn perform_search(&mut self, query: &str, window: &mut Window, cx: &mut App) -> Task<()> {
        query.clone_into(&mut self.waiting.query.borrow_mut());
        self.items.perform_search(query, window, cx)
    }

    fn render_item(
        &self,
        ix: IndexPath,
        item: &Self::Item,
        checked: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        self.items.render_item(ix, item, checked, window, cx)
    }

    /// While options come, every heading is the kit's, so they are all as tall as the first
    /// (gpui-kit sizes them all by it), and the first ends with the loading row.
    fn render_section_header(&self, section: usize, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        let Some(text) = self.waiting.text() else {
            return self.items.render_section_header(section, window, cx);
        };
        #[expect(
            deprecated,
            reason = "a group's title comes from it: SearchableVec<SelectGroup> has no other"
        )]
        let title = self
            .items
            .render_section_header(section, window, cx)
            .or_else(|| self.items.section(section));
        let row = heading_row(("lazy-heading", section).into(), cx);
        let row = match title {
            Some(title) => row
                .child(
                    div()
                        .id(("lazy-title", section))
                        .test_support()
                        .typography(Typography::Xs)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(cx.theme().muted_foreground)
                        .child(title),
                )
                .child(div().flex_1()),
            None => row,
        };
        Some(
            row.children((section == 0).then(|| loading_row(&text)))
                .test_support()
                .into_any_element(),
        )
    }

    fn is_item_enabled(&self, ix: IndexPath, item: &Self::Item, cx: &App) -> bool {
        self.items.is_item_enabled(ix, item, cx)
    }

    fn is_item_checked(
        &self,
        ix: IndexPath,
        item: &Self::Item,
        current_selection: &[(IndexPath, Self::Item)],
        cx: &App,
    ) -> bool {
        self.items.is_item_checked(ix, item, current_selection, cx)
    }

    fn on_will_change(&mut self, selection: &mut Vec<(IndexPath, Self::Item)>, changes: &[SearchableListChange]) {
        self.items.on_will_change(selection, changes);
    }

    fn on_confirm(&mut self, final_selection: &[(IndexPath, Self::Item)]) {
        self.items.on_confirm(final_selection);
    }
}

/// The loading row: `text`, muted, after a spinner (still with reduced motion), a status said
/// to assistive technology as it shows.
fn loading_row(text: &SharedString) -> impl IntoElement {
    waiting_status("loading".into(), text)
}

/// What a lazy select's list shows with no option: the loading row while options come, else
/// what every select shows ([`no_options`]).
pub(crate) fn empty_list(waiting: &Waiting, cx: &App) -> AnyElement {
    match waiting.text() {
        // Alone, the row is centred in its line rather than heading what follows.
        Some(text) => heading_row("lazy-empty".into(), cx)
            .items_center()
            .pb_0()
            .child(loading_row(&text))
            .into_any_element(),
        None => no_options(cx),
    }
}

/// What a select's list shows when it has no option, or none matches its search: every select's.
pub(crate) fn no_options(cx: &App) -> AnyElement {
    div()
        .flex()
        .justify_center()
        .py(Space::Xl)
        .text_color(cx.theme().muted_foreground)
        .child(Icon::new(IconName::Inbox).size(IconSize::Lg))
        .into_any_element()
}

/// The state of a [`Select`](crate::Select) whose options come once it opens: a long list found
/// only when it is needed, such as the installed fonts.
///
/// It tells its owner when its options open ([`LazySelectEvent::Opened`]), and the first time
/// asks for them ([`LazySelectEvent::Load`]); its owner gives them with
/// [`set_options`](Self::set_options). Until then the list shows the options it was made with
/// (its choice at least, so the select shows it) under a loading row; the keys move through
/// them as ever. When they come, the choice stays chosen and the arrows go to it. Opening again
/// asks for nothing, unless its owner [`reload`](Self::reload)s. Options found earlier make it
/// start loaded ([`loaded`](Self::loaded)).
///
/// ```ignore
/// let fonts = cx.new(|cx| {
///     LazySelectState::new(known, "Looking for fonts…", window, cx, |options, window, cx| {
///         SelectState::new(options, Some(IndexPath::default()), window, cx).searchable(true)
///     })
/// });
/// cx.subscribe_in(&fonts, window, |this, fonts, event, window, cx| {
///     if *event == LazySelectEvent::Load {
///         // Find them off the main thread, then `fonts.update(cx, |fonts, cx| fonts.set_options(…))`.
///     }
/// })
/// .detach();
/// // In `render`:
/// Select::lazy("code-font", self.fonts.read(cx), "Code font")
/// ```
pub struct LazySelectState<D>
where
    D: SearchableListDelegate + 'static,
    <D::Item as SearchableListItem>::Value: PartialEq + Clone,
{
    select: Entity<SelectState<LazyOptions<D>>>,
    waiting: Waiting,
    /// The handle of the closed select's trigger: open, gpui-kit's select gives its list's.
    trigger: FocusHandle,
    open: bool,
    /// Whether the next opening asks for options.
    load: bool,
    /// What is typed, finding among options that came: the search its list would run.
    search: Option<Task<()>>,
    _observe: Subscription,
}

impl<D> EventEmitter<LazySelectEvent> for LazySelectState<D>
where
    D: SearchableListDelegate + 'static,
    <D::Item as SearchableListItem>::Value: PartialEq + Clone,
{
}

impl<D> std::fmt::Debug for LazySelectState<D>
where
    D: SearchableListDelegate + 'static,
    <D::Item as SearchableListItem>::Value: PartialEq + Clone,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LazySelectState")
            .field("open", &self.open)
            .field("loading", &self.waiting.on.get())
            .finish_non_exhaustive()
    }
}

impl<D> LazySelectState<D>
where
    D: SearchableListDelegate + 'static,
    <D::Item as SearchableListItem>::Value: PartialEq + Clone,
{
    /// A select showing `known`, the options there are before it opens (its choice at least),
    /// saying `waiting` ("Looking for fonts…") while the others come. `select` makes its
    /// [`SelectState`] of the options it is given: its choice, whether it is searchable.
    pub fn new(
        known: D,
        waiting: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
        select: impl FnOnce(
            LazyOptions<D>,
            &mut Window,
            &mut Context<SelectState<LazyOptions<D>>>,
        ) -> SelectState<LazyOptions<D>>,
    ) -> Self {
        Self::make(known, waiting.into(), false, window, cx, select)
    }

    /// A select whose `options` are all known already (found earlier): it opens on them, asks
    /// for none, and shows no loading row, until its owner [`reload`](Self::reload)s; then it
    /// says `waiting` as one made with [`new`](Self::new) does.
    pub fn loaded(
        options: D,
        waiting: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
        select: impl FnOnce(
            LazyOptions<D>,
            &mut Window,
            &mut Context<SelectState<LazyOptions<D>>>,
        ) -> SelectState<LazyOptions<D>>,
    ) -> Self {
        Self::make(options, waiting.into(), true, window, cx, select)
    }

    fn make(
        known: D,
        waiting: SharedString,
        loaded: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
        select: impl FnOnce(
            LazyOptions<D>,
            &mut Window,
            &mut Context<SelectState<LazyOptions<D>>>,
        ) -> SelectState<LazyOptions<D>>,
    ) -> Self {
        let waiting = Waiting {
            text: waiting,
            on: Rc::new(Cell::new(!loaded)),
            query: Rc::default(),
        };
        let options = LazyOptions {
            items: known,
            waiting: waiting.clone(),
        };
        let select = cx.new(|cx| select(options, window, cx));
        // gpui-kit's select says neither when it opens nor whether it is open (#770, until it
        // does): its focus handle is its trigger's while closed and its list's while open, and it
        // tells its observers of both.
        let trigger = select.read(cx).focus_handle(cx);
        let observe = cx.observe(&select, |this, select, cx| {
            let open = select.read(cx).focus_handle(cx) != this.trigger;
            if open == this.open {
                return;
            }
            this.open = open;
            if open {
                cx.emit(LazySelectEvent::Opened);
                if std::mem::take(&mut this.load) {
                    cx.emit(LazySelectEvent::Load);
                }
            }
            cx.notify();
        });
        Self {
            select,
            waiting,
            trigger,
            open: false,
            load: !loaded,
            search: None,
            _observe: observe,
        }
    }

    /// The select's own state: its choice, its [`SelectEvent`](crate::SelectEvent)s.
    #[must_use]
    pub fn select(&self) -> &Entity<SelectState<LazyOptions<D>>> {
        &self.select
    }

    /// Whether its options are open.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Whether its options are coming: from its making until [`set_options`](Self::set_options),
    /// and from a [`reload`](Self::reload) until the next.
    #[must_use]
    pub fn is_loading(&self) -> bool {
        self.waiting.on.get()
    }

    /// Gives its options, the loading row gone, and asks for none at the next opening. What is
    /// typed still finds among them; the choice stays chosen if they have it, and the arrows go
    /// to it. Only a choice the search hides empties the search, to keep the choice
    /// ([#771](https://github.com/gargouille-dev/gargouille/issues/771)).
    pub fn set_options(&mut self, options: D, window: &mut Window, cx: &mut Context<Self>) {
        self.waiting.on.set(false);
        self.load = false;
        let mut options = LazyOptions {
            items: options,
            waiting: self.waiting.clone(),
        };
        let chosen = self.select.read(cx).selected_value().cloned();
        let query = self.waiting.query.borrow().trim().to_owned();
        self.search = (!query.is_empty()).then(|| options.items.perform_search(&query, window, cx));
        let found = chosen.as_ref().and_then(|chosen| options.items.position(chosen));
        self.select.update(cx, |select, cx| {
            select.set_items(options, window, cx);
            match (&chosen, found) {
                // The choice among what the search finds: kept by `set_items`, the arrows on it.
                (Some(_), Some(row)) => select.set_selected_index(Some(row), window, cx),
                // gpui-kit's `set_items` would drop it (#771): the search goes, the choice stays.
                (Some(chosen), None) => select.set_selected_value(chosen, window, cx),
                (None, _) => {}
            }
            cx.notify();
        });
        cx.notify();
    }

    /// Asks for its options again: the loading row back over those it has, and
    /// [`LazySelectEvent::Load`] now if they are open, else as they next open.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.waiting.on.set(true);
        self.select.update(cx, |_, cx| cx.notify());
        if self.open {
            self.load = false;
            cx.emit(LazySelectEvent::Load);
        } else {
            self.load = true;
        }
        cx.notify();
    }

    /// What its [`Select`](crate::Select) reads.
    pub(crate) fn waiting(&self) -> &Waiting {
        &self.waiting
    }
}
