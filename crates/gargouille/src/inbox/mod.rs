//! The inbox's list, in the Inbox place: the engine's items in groups that fold, by care (Needs
//! me, Later, Done), as the Agents place groups its sessions; choosing one opens it in a tab
//! ([`OpenItem`]). Without a connection, its empty state offers to add one ([`AddConnection`]).
//! An item moves between the groups by hand, from its menu ([`item_menu`]) or with a key on the
//! row selected ([`MoveToNeedsMe`], [`MoveToLater`], [`ToggleDone`]).
//!
//! Its header's Filter opens a search field over the list ([`InboxView::toggle_search`]): what
//! is typed is the engine's search ([`gargouille_engine::Search`], the views' filter field
//! parses the same), free text and qualifiers such as `repo:`, `author:`, `reason:`, `is:` or
//! `from:`; the list shows what it finds, in the same groups, kept current as the inbox is.

use std::sync::Arc;

use gargouille_engine::{Engine, Origin, Search};
use gargouille_model::{Care, ItemKey, SourceIdentity};
use gargouille_ui::tokens::{ControlSize, Space};
use gargouille_ui::{
    AlertVariant, Button, ButtonVariant, Empty, GroupedList, IconName, Input, InputEvent, InputState, ItemRow, Label,
    ListBox, ListGroup, Menu, MenuItem, Notification, push_notification,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, ElementId, Entity, EventEmitter, FocusHandle, SharedString, Subscription, Window, div,
};

gpui_kit::actions!(
    inbox,
    [
        /// Moves the row selected to Needs me, out of done.
        MoveToNeedsMe,
        /// Moves the row selected to Later, out of done.
        MoveToLater,
        /// Marks the row selected done, or not done when it is.
        ToggleDone
    ]
);

/// The key context of the inbox's list, where its row shortcuts apply.
pub const KEY_CONTEXT: &str = "Inbox";

use crate::state::{Bridge, LiveQuery, Row};
use crate::text;

/// A group of the inbox, by care.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    /// What needs the user, not done.
    NeedsMe,
    /// What can wait, not done.
    Later,
    /// What is done, and what is not for the user.
    Done,
}

impl Group {
    /// The groups, in the list's order.
    pub const ALL: [Self; 3] = [Self::NeedsMe, Self::Later, Self::Done];

    /// The group `row` is in.
    #[must_use]
    pub fn of(row: &Row) -> Self {
        match row.care {
            _ if row.done => Self::Done,
            Care::NeedsMe => Self::NeedsMe,
            Care::Later => Self::Later,
            // Not for the user: out of the way, with what is done.
            Care::Dismissed => Self::Done,
        }
    }

    /// The care that puts an item not done in it; none for Done (done is marked, not a care).
    fn care(self) -> Option<Care> {
        match self {
            Self::NeedsMe => Some(Care::NeedsMe),
            Self::Later => Some(Care::Later),
            Self::Done => None,
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::NeedsMe => "needs-me",
            Self::Later => "later",
            Self::Done => "done",
        }
    }

    /// Whether it starts open: what is not done does, Done is folded.
    fn opens(self) -> bool {
        self != Self::Done
    }
}

/// Whether `row` is drawn quieter: what is marked done. What is not for the user
/// ([`Care::Dismissed`]) is in Done too but keeps its colour, so the two stay apart.
fn muted(row: &Row) -> bool {
    row.done
}

/// How many rows of a group are drawn at first, and how many more each "Show more" draws: the
/// list draws every row it holds, so a long group is drawn a page at a time.
pub const PAGE: usize = 100;

/// An item chosen in the list, to open in its tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenItem(pub ItemKey);

/// The user asked to add a connection, from an inbox that has none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AddConnection;

/// The inbox searched: the field, and what it finds.
struct Searching {
    field: Entity<InputState>,
    /// What the field says, parsed.
    search: Search,
    /// What the list shows: the search's rows, or the inbox's while nothing is typed.
    shown: Option<Entity<LiveQuery>>,
    /// A search typed since, until its first read: the list keeps the last one meanwhile.
    pending: Option<Entity<LiveQuery>>,
    _field: Subscription,
    /// Following `shown`, and `pending`.
    following_shown: Option<Subscription>,
    following_pending: Option<Subscription>,
}

/// The inbox's list.
pub struct InboxView {
    bridge: Entity<Bridge>,
    engine: Arc<Engine>,
    inbox: Entity<LiveQuery>,
    /// The search field, while it is open.
    searching: Option<Searching>,
    /// How many items of the whole inbox are in each group, searched or not: the counts of the
    /// header and the rail.
    totals: [usize; 3],
    /// The sources' marks, by kind, for the rows.
    sources: Vec<SourceIdentity>,
    /// The rows of each group, as indices into the inbox's rows; computed when the inbox
    /// changes, never in `render`.
    groups: [Vec<usize>; 3],
    /// Which groups are open; only their rows are drawn.
    open: [bool; 3],
    /// How many rows of each group are drawn, newest first.
    shown: [usize; 3],
    selected: Option<ItemKey>,
    /// The list's: one tab stop whose arrows move the selection through the open groups.
    focus: FocusHandle,
    /// No connection is set up: the empty inbox offers to add one.
    no_connections: bool,
    _inbox: Subscription,
}

impl std::fmt::Debug for InboxView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InboxView")
            .field("groups", &self.groups.each_ref().map(Vec::len))
            .field("open", &self.open)
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}

impl EventEmitter<OpenItem> for InboxView {}
impl EventEmitter<AddConnection> for InboxView {}

impl InboxView {
    /// The inbox of `bridge`; its rows show the mark of their source among `sources`. With
    /// `no_connections`, its empty state offers to add one.
    pub fn new(
        bridge: &Entity<Bridge>,
        sources: Vec<SourceIdentity>,
        no_connections: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let (engine, inbox) = {
            let bridge = bridge.read(cx);
            (Arc::clone(bridge.engine()), bridge.inbox().clone())
        };
        let observe = cx.observe(&inbox, |view, _, cx| {
            view.regroup(cx);
            cx.notify();
        });
        let mut view = Self {
            bridge: bridge.clone(),
            engine,
            inbox,
            searching: None,
            totals: [0; 3],
            sources,
            groups: [Vec::new(), Vec::new(), Vec::new()],
            open: Group::ALL.map(Group::opens),
            shown: [PAGE; 3],
            selected: None,
            focus: cx.focus_handle(),
            no_connections,
            _inbox: observe,
        };
        view.regroup(cx);
        view
    }

    /// The list it shows: what the search finds, or the whole inbox.
    #[must_use]
    pub fn live_query(&self) -> &Entity<LiveQuery> {
        self.searching
            .as_ref()
            .and_then(|searching| searching.shown.as_ref())
            .unwrap_or(&self.inbox)
    }

    /// Whether the search field is open.
    #[must_use]
    pub fn is_searching(&self) -> bool {
        self.searching.is_some()
    }

    /// Opens the search field, focused, or closes it: the whole inbox shows again.
    pub fn toggle_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.searching.take().is_none() {
            let field = cx.new(|cx| InputState::new(window, cx).placeholder(text("inbox.search")));
            field.update(cx, |field, cx| field.focus(window, cx));
            let subscription = cx.subscribe(&field, |view, field, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let said = field.read(cx).value().to_string();
                    view.search(&said, cx);
                }
            });
            self.searching = Some(Searching {
                field,
                search: Search::default(),
                shown: None,
                pending: None,
                _field: subscription,
                following_shown: None,
                following_pending: None,
            });
        }
        self.regroup(cx);
        cx.notify();
    }

    /// Searches the inbox for `said`: the engine reads what it finds, and keeps it current.
    /// Nothing typed (or only a qualifier being typed) shows the whole inbox.
    pub fn search(&mut self, said: &str, cx: &mut Context<Self>) {
        let search = Search::parse(said);
        let Some(searching) = self.searching.as_mut() else {
            return;
        };
        if searching.search == search {
            return;
        }
        searching.search = search.clone();
        if search.is_empty() {
            (searching.shown, searching.following_shown) = (None, None);
            (searching.pending, searching.following_pending) = (None, None);
        } else {
            let found = self.bridge.update(cx, |bridge, cx| bridge.search(search, cx));
            let observed = cx.observe(&found, |view, found, cx| {
                if let Some(searching) = view.searching.as_mut()
                    && searching.pending.as_ref() == Some(&found)
                    && found.read(cx).loaded()
                {
                    // Its first read: it replaces what the list showed.
                    searching.shown = searching.pending.take();
                    searching.following_shown = searching.following_pending.take();
                }
                view.regroup(cx);
                cx.notify();
            });
            searching.pending = Some(found);
            searching.following_pending = Some(observed);
        }
        self.regroup(cx);
        cx.notify();
    }

    /// Chooses `key`: it is selected, and opened in its tab ([`OpenItem`]).
    pub fn select(&mut self, key: ItemKey, cx: &mut Context<Self>) {
        self.set_selected(Some(key.clone()), cx);
        cx.emit(OpenItem(key));
    }

    /// Selects `key` without opening it: the list follows the active tab.
    pub fn set_selected(&mut self, key: Option<ItemKey>, cx: &mut Context<Self>) {
        if self.selected != key {
            self.selected = key;
            cx.notify();
        }
    }

    /// Opens or folds `group`.
    pub fn set_open(&mut self, group: Group, open: bool, cx: &mut Context<Self>) {
        let at = group as usize;
        if self.open[at] != open {
            self.open[at] = open;
            cx.notify();
        }
    }

    /// Draws the next page of `group`'s rows.
    pub fn show_more(&mut self, group: Group, cx: &mut Context<Self>) {
        self.shown[group as usize] += PAGE;
        cx.notify();
    }

    /// How many items are not done: those that need the user, and those that can wait. The
    /// whole inbox's, whatever is searched.
    #[must_use]
    pub fn count(&self) -> usize {
        self.totals[Group::NeedsMe as usize] + self.totals[Group::Later as usize]
    }

    /// How many items need the user, in the whole inbox.
    #[must_use]
    pub fn needs_me(&self) -> usize {
        self.totals[Group::NeedsMe as usize]
    }

    fn regroup(&mut self, cx: &mut Context<Self>) {
        let mut totals = [0; 3];
        for row in self.inbox.read(cx).rows() {
            totals[Group::of(row) as usize] += 1;
        }
        self.totals = totals;
        let rows = self.live_query().read(cx).rows();
        let mut groups = [Vec::new(), Vec::new(), Vec::new()];
        for (at, row) in rows.iter().enumerate() {
            groups[Group::of(row) as usize].push(at);
        }
        self.groups = groups;
    }

    /// How many items the list shows: every group's, folded or not.
    fn shown(&self) -> usize {
        self.groups.iter().map(Vec::len).sum()
    }

    /// Where the selected item is: its group, and its place in it.
    fn selected_place(&self, rows: &[Row]) -> Option<(usize, usize)> {
        let selected = self.selected.as_ref()?;
        self.groups.iter().enumerate().find_map(|(group, members)| {
            members
                .iter()
                .position(|&at| rows.get(at).is_some_and(|row| &row.key == selected))
                .map(|place| (group, place))
        })
    }

    /// The item at `place` in `group`, as the list holds it now.
    fn key_at(&self, group: usize, place: usize, cx: &App) -> Option<ItemKey> {
        let at = *self.groups.get(group)?.get(place)?;
        self.live_query().read(cx).rows().get(at).map(|row| row.key.clone())
    }

    /// Moves the row selected to `group` (Done: marks it done, or not done when it is), through
    /// the engine; the list follows through the bridge.
    fn move_selected(&mut self, group: Group, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.selected.clone() else { return };
        let Some((from, done)) = self
            .live_query()
            .read(cx)
            .rows()
            .iter()
            .find(|row| row.key == key)
            .map(|row| (Group::of(row), row.done))
        else {
            return;
        };
        if moves(from, group, done) {
            run(move_to(&self.engine, key, group, done), window, cx);
        }
    }

    fn render_row(&self, row: &Row, keyboard: bool, cx: &mut Context<Self>) -> ItemRow {
        let key = row.key.clone();
        let id: SharedString = format!("row-{}", row.key).into();
        let selected = self.selected.as_ref() == Some(&row.key);
        let source = self.sources.iter().find(|source| source.id == row.key.kind()).copied();
        let weak = cx.entity().downgrade();
        let (engine, group, done) = (Arc::clone(&self.engine), Group::of(row), row.done);
        let menu_key = key.clone();
        ItemRow::new(ElementId::Name(id), row.item_type, row.state, row.title.clone())
            .when_some(source, ItemRow::source)
            // With a brief, it says why the item is here, after where it is.
            .map(|item| match row.brief.clone() {
                Some(brief) => item.reference(row.meta.clone()).brief(brief),
                None => item.meta(row.meta.clone()),
            })
            .selected(selected)
            .highlighted(selected && keyboard)
            .muted(muted(row))
            .on_click(cx.listener(move |view, _, _, cx| view.select(key.clone(), cx)))
            .context_menu(move |_, _| {
                let (view, open) = (weak.clone(), menu_key.clone());
                item_menu(&engine, menu_key.clone(), group, done, move |_, cx| {
                    let _ = view.update(cx, |view, cx| view.select(open.clone(), cx));
                })
            })
    }
}

/// What can be done with `key`, in `group` and marked done or not (`done`), wherever it is
/// shown: the inbox's row, and the item in a text ([`crate::live`]). Open does `open`; the moves
/// to the other groups, Mark done and Mark not done go through the engine, their result shown
/// through the bridge.
pub fn item_menu(
    engine: &Arc<Engine>,
    key: ItemKey,
    group: Group,
    done: bool,
    open: impl Fn(&mut Window, &mut App) + 'static,
) -> Menu {
    let mut menu = Menu::new()
        .item(
            MenuItem::new(text("inbox.open"))
                .icon(IconName::PanelRight)
                .on_click(move |_, window, cx| open(window, cx)),
        )
        .separator();
    for (to, label, icon) in [
        (Group::NeedsMe, "inbox.move.needs-me", IconName::Bell),
        (Group::Later, "inbox.move.later", IconName::Clock),
    ] {
        if moves(group, to, done) {
            let (engine, key) = (Arc::clone(engine), key.clone());
            menu = menu.item(MenuItem::new(text(label)).icon(icon).on_click(move |_, window, cx| {
                run(move_to(&engine, key.clone(), to, done), window, cx);
            }));
        }
    }
    let engine = Arc::clone(engine);
    menu.item(
        MenuItem::new(text(if done { "inbox.not_done" } else { "inbox.done" }))
            .icon(IconName::Check)
            .on_click(move |_, window, cx| run(move_to(&engine, key.clone(), Group::Done, done), window, cx)),
    )
}

/// Whether moving an item from `from` (marked done or not: `done`) to `to` changes anything:
/// Done always does (it marks done, or not done); a group it is in already does not, unless it
/// is marked done (then it is in no other group).
fn moves(from: Group, to: Group, done: bool) -> bool {
    to == Group::Done || to != from || done
}

/// Moves `key` (marked done or not: `done`) to `group` by hand: Needs me and Later take it out of
/// done; Done marks it done, or not done when it is.
fn move_to(engine: &Engine, key: ItemKey, group: Group, done: bool) -> gargouille_engine::Handle<()> {
    match group.care() {
        Some(care) => engine.move_to(key, care),
        None if done => engine.reopen(key),
        None => engine.mark_done(key, Origin::Click),
    }
}

/// Waits for `call`; tells what went wrong. What it changes shows through the bridge.
fn run(call: gargouille_engine::Handle<()>, window: &mut Window, cx: &mut App) {
    // One-shot: it ends with the engine's answer, which the bridge shows; only a failure is told.
    #[allow(
        clippy::disallowed_methods,
        reason = "one-shot engine call; its result shows through the bridge"
    )]
    window
        .spawn(cx, async move |cx| {
            if let Err(error) = call.await {
                let said: SharedString = error.to_string().into();
                let _ = cx.update(|window, cx| {
                    push_notification(window, cx, Notification::new(AlertVariant::Destructive, said));
                });
            }
        })
        .detach();
}

impl Render for InboxView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let list = self.render_list(window, cx);
        let Some(searching) = &self.searching else {
            return list.into_any_element();
        };
        let field = Input::new("inbox-search-input", &searching.field, text("inbox.search"))
            .leading_icon(IconName::Search)
            .trailing(Label::secondary(self.shown().to_string()).id("inbox-search-count"));
        div()
            .id("inbox-searching")
            .size_full()
            .flex()
            .flex_col()
            .child(div().flex_shrink_0().px(Space::Sm).pb(Space::Xs).child(field))
            .child(div().flex_1().min_h_0().child(list))
            .into_any_element()
    }
}

impl InboxView {
    /// What the list says when it has nothing to show: no connection, nothing yet, loading, or
    /// nothing the search finds; `None` when it has rows.
    fn render_empty(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let inbox = self.inbox.read(cx);
        if inbox.rows().is_empty() && self.no_connections {
            return Some(
                div()
                    .id("inbox")
                    .size_full()
                    .child(
                        Empty::new(
                            "inbox-no-connections",
                            IconName::Inbox,
                            text("inbox.no_connections.title"),
                        )
                        .description(text("inbox.no_connections.description"))
                        .action(
                            Button::new("inbox-add-connection", text("settings.add.open"))
                                .variant(ButtonVariant::Primary)
                                .leading_icon(IconName::Plus)
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(AddConnection))),
                        ),
                    )
                    .into_any_element(),
            );
        }
        if inbox.rows().is_empty() {
            let (id, title, description) = if inbox.loaded() {
                (
                    "inbox-empty",
                    text("inbox.empty.title"),
                    text("inbox.empty.description"),
                )
            } else {
                ("inbox-loading", text("inbox.loading"), SharedString::default())
            };
            return Some(
                div()
                    .id("inbox")
                    .size_full()
                    .child(Empty::new(id, IconName::Inbox, title).description(description))
                    .into_any_element(),
            );
        }
        let inbox = self.live_query().read(cx);
        if inbox.rows().is_empty() {
            return Some(
                div()
                    .id("inbox")
                    .size_full()
                    .child(
                        Empty::new("inbox-no-match", IconName::Search, text("inbox.no_match.title"))
                            .description(text("inbox.no_match.description")),
                    )
                    .into_any_element(),
            );
        }
        None
    }

    /// The list, or what it says when it has nothing to show.
    fn render_list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(empty) = self.render_empty(cx) {
            return empty;
        }
        let inbox = self.live_query().read(cx);
        let keyboard = ListBox::shows_focus(&self.focus, window);
        let selected = self.selected_place(inbox.rows());
        // Only the rows drawn are copied out of the list: the open groups', up to their page.
        let drawn: [Vec<Row>; 3] = Group::ALL.map(|group| {
            let at = group as usize;
            if self.open[at] {
                self.groups[at]
                    .iter()
                    .take(self.shown[at])
                    .filter_map(|&row| inbox.rows().get(row).cloned())
                    .collect()
            } else {
                Vec::new()
            }
        });
        let mut grouped = GroupedList::new("inbox-rows", text("inbox.list"));
        for (group, rows) in Group::ALL.into_iter().zip(drawn) {
            let at = group as usize;
            let count = self.groups[at].len();
            let open = self.open[at];
            // A folded group's rows are neither drawn nor built.
            let views: Vec<_> = rows.iter().map(|row| self.render_row(row, keyboard, cx)).collect();
            let hidden = count.saturating_sub(self.shown[at]);
            let more = (open && hidden > 0).then(|| {
                let label = rust_i18n::t!("inbox.more", count = hidden.min(PAGE)).into_owned();
                Button::new(
                    ElementId::Name(format!("inbox-group-{}-more", group.id()).into()),
                    label,
                )
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Sm)
                .on_click(cx.listener(move |view, _, _, cx| view.show_more(group, cx)))
            });
            let mut part = ListGroup::new(
                ElementId::Name(format!("inbox-group-{}", group.id()).into()),
                text(&format!("inbox.group.{}", group.id())),
            )
            .count(count)
            .open(open)
            .on_toggle(cx.listener(move |view, open: &bool, _, cx| view.set_open(group, *open, cx)))
            .rows(views);
            if let Some(more) = more {
                part = part.trailing(more);
            }
            grouped = grouped.group(part);
        }
        div()
            .id("inbox")
            .size_full()
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(|view, _: &MoveToNeedsMe, window, cx| {
                view.move_selected(Group::NeedsMe, window, cx);
            }))
            .on_action(cx.listener(|view, _: &MoveToLater, window, cx| {
                view.move_selected(Group::Later, window, cx);
            }))
            .on_action(cx.listener(|view, _: &ToggleDone, window, cx| {
                view.move_selected(Group::Done, window, cx);
            }))
            .child(grouped.keys(
                &self.focus,
                selected,
                cx.listener(|view, &(group, place): &(usize, usize), _, cx| {
                    if let Some(key) = view.key_at(group, place, cx) {
                        view.select(key, cx);
                    }
                }),
            ))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use gargouille_model::{ItemState, ItemType};

    use super::*;

    fn row(care: Care, done: bool) -> Row {
        Row {
            key: ItemKey::change("fake", "example.com", "acme/widget", 1),
            title: "Change 1".into(),
            item_type: ItemType::PullRequest,
            state: ItemState::Open,
            care,
            meta: SharedString::default(),
            brief: None,
            done,
        }
    }

    #[test]
    fn only_what_is_marked_done_is_muted() {
        let dismissed = row(Care::Dismissed, false);
        let done = row(Care::NeedsMe, true);
        assert_eq!((Group::of(&dismissed), Group::of(&done)), (Group::Done, Group::Done));
        assert!(!muted(&dismissed), "not for the user: in Done, its normal colour");
        assert!(muted(&done), "marked done: quieter");
        assert!(
            muted(&row(Care::Dismissed, true)),
            "a dismissed row marked done is muted"
        );
        assert!(!muted(&row(Care::NeedsMe, false)));
        assert!(!muted(&row(Care::Later, false)));
    }
}
