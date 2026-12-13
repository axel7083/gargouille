//! The inbox's list, in the Inbox place: the engine's items in groups that fold, by care (Needs
//! me, Later, Done), as the Agents place groups its sessions; choosing one opens it in a tab
//! ([`OpenItem`]). Without a connection, its empty state offers to add one ([`AddConnection`]).
//! An item moves between the groups by hand, from its menu ([`item_menu`]) or with a key on the
//! row selected ([`MoveToNeedsMe`], [`MoveToLater`], [`ToggleDone`]).
//!
//! Several rows are chosen at once with Ctrl/Cmd+click, Shift+click or the keys (the kit's
//! multi-selection, by item key: they stay chosen as the inbox changes); while two or more are,
//! a bar over the list's foot, the menu of one of them and the row shortcuts act on them all:
//! start one session with them ([`StartWith`]), move them, mark them done.
//!
//! Its header's Filter opens a search field over the list ([`InboxView::toggle_search`]): what
//! is typed is the engine's search ([`gargouille_engine::Search`], the views' filter field
//! parses the same), free text and qualifiers such as `repo:`, `author:`, `reason:`, `is:` or
//! `from:`; the list shows what it finds, in the same groups, kept current as the inbox is.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use gargouille_engine::{BriefGroup, Engine, Origin, Search};
use gargouille_model::{Care, ItemKey, SourceIdentity};
use gargouille_ui::tokens::{ControlSize, Space, Width};
use gargouille_ui::{
    AlertVariant, Button, ButtonVariant, ChecksStatus, Empty, GroupedList, IconName, Input, InputEvent, InputState,
    ItemRow, Label, ListBox, ListGroup, Menu, MenuItem, Notification, Popover, RelativeTime, push_notification,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, ElementId, Entity, EventEmitter, FocusHandle, Role, SharedString, Subscription,
    TestSupportExt as _, Window, div,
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

mod selection;

pub use selection::StartWith;
pub(crate) use selection::{Choice, ChosenItem, Selection};

/// A group of the inbox: by care, or, when a model briefs the items, as the agent sorted them
/// ([`Group::sorted`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    /// What needs the user, not done.
    NeedsMe,
    /// Sorted by the agent, "Dismissed", not done: what a brief says needs nothing of the user
    /// ([`Care::NeedsMe`] and [`BriefGroup::Handled`]), and what the rules ruled out
    /// ([`Care::Dismissed`]). A group, not that care: by care, what the rules ruled out is in
    /// Done, and an item moved to Dismissed by hand would be [`Care::Later`].
    Dismissed,
    /// What can wait, not done; sorted by the agent, what is for the user's information.
    Later,
    /// What is done; without a model, what is not for the user too.
    Done,
}

/// How many groups there are, at most.
pub(crate) const GROUPS: usize = 4;

impl Group {
    /// The groups, in the list's order: sorted by the agent (`agent`), or by care.
    #[must_use]
    pub fn order(agent: bool) -> &'static [Self] {
        if agent {
            &[Self::NeedsMe, Self::Later, Self::Dismissed, Self::Done]
        } else {
            &[Self::NeedsMe, Self::Later, Self::Done]
        }
    }

    /// The group `row` is in, by care.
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

    /// The group `row` is in: sorted by the agent (`agent`: a model briefs the items) or by care.
    /// Sorted by the agent, what needs the user goes where its brief says, unless the user moved
    /// it by hand; what the rules ruled out is dismissed.
    #[must_use]
    pub fn sorted(row: &Row, agent: bool) -> Self {
        if !agent || row.done {
            return Self::of(row);
        }
        match row.care {
            Care::NeedsMe => match gargouille_engine::agent_group(row.care, row.moved, row.group, agent) {
                Some(BriefGroup::Handled) => Self::Dismissed,
                Some(BriefGroup::Fyi) => Self::Later,
                Some(BriefGroup::NeedsYou) | None => Self::NeedsMe,
            },
            Care::Later => Self::Later,
            Care::Dismissed => Self::Dismissed,
        }
    }

    /// Where its items come in what `@` suggests: what needs the user, what is worth knowing,
    /// what was dismissed, what is done: the list's order.
    #[must_use]
    pub fn suggestion_rank(self) -> usize {
        match self {
            Self::NeedsMe => 0,
            Self::Later => 1,
            Self::Dismissed => 2,
            Self::Done => 3,
        }
    }

    /// The care that puts an item not done in it; none for Done (done is marked, not a care).
    /// Dismissed is what needs nothing now: later.
    fn care(self) -> Option<Care> {
        match self {
            Self::NeedsMe => Some(Care::NeedsMe),
            Self::Later | Self::Dismissed => Some(Care::Later),
            Self::Done => None,
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::NeedsMe => "needs-me",
            Self::Dismissed => "dismissed",
            Self::Later => "later",
            Self::Done => "done",
        }
    }

    /// The translation key of its name, sorted by the agent (`agent`) or by care.
    pub(crate) fn label_key(self, agent: bool) -> &'static str {
        match (self, agent) {
            (Self::NeedsMe, false) => "inbox.group.needs-me",
            (Self::NeedsMe, true) => "inbox.group.needs-you",
            (Self::Dismissed, _) => "inbox.group.dismissed",
            (Self::Later, false) => "inbox.group.later",
            (Self::Later, true) => "inbox.group.fyi",
            (Self::Done, _) => "inbox.group.done",
        }
    }

    /// What a menu says to move an item to it: "Move to" and its name, sorted by the agent
    /// (`agent`) or by care.
    pub(crate) fn move_label(self, agent: bool) -> String {
        rust_i18n::t!("inbox.move", group = text(self.label_key(agent))).into_owned()
    }

    /// Whether it starts open: what needs the user does; by care, what can wait too.
    fn opens(self, agent: bool) -> bool {
        match self {
            Self::NeedsMe => true,
            Self::Later => !agent,
            Self::Dismissed | Self::Done => false,
        }
    }
}

/// Whether `row`, in `group`, is drawn quieter: what is marked done, and what was dismissed.
/// What is not for the user ([`Care::Dismissed`]) is in Done too, by care, but keeps its colour,
/// so the two stay apart.
fn muted(row: &Row, group: Group) -> bool {
    row.done || group == Group::Dismissed
}

/// What the (i) icon on Dismissed says: how many of its items the rules ruled out, and how.
fn by_rules_text(count: usize) -> String {
    if count == 1 {
        text("inbox.by_rules.one").to_string()
    } else {
        rust_i18n::t!("inbox.by_rules.other", count = count).into_owned()
    }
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
    totals: [usize; GROUPS],
    /// The sources' marks, by kind, for the rows.
    sources: Vec<SourceIdentity>,
    /// The rows of each group, as indices into the inbox's rows; computed when the inbox
    /// changes, never in `render`.
    groups: [Vec<usize>; GROUPS],
    /// Which groups are open; only their rows are drawn.
    open: [bool; GROUPS],
    /// How many rows of each group are drawn, newest first.
    shown: [usize; GROUPS],
    /// The items are sorted by the agent: a model briefs them.
    agent: bool,
    selected: Option<ItemKey>,
    /// The rows chosen together, by item key ([`ItemKey`]'s text): resolved when the inbox or
    /// the choice changes.
    choice: Choice,
    /// What can be done with them, while two or more are: built with the choice.
    selection: Option<Selection>,
    /// Each group's rows by key, in its order (all of them, drawn or not): what the choice
    /// holds; computed when the inbox changes.
    group_keys: [Rc<[SharedString]>; GROUPS],
    /// The list's: one tab stop whose arrows move the selection through the open groups.
    focus: FocusHandle,
    /// No connection is set up: the empty inbox offers to add one.
    no_connections: bool,
    /// Where the briefs stand, as the status says: the items whose brief the model is writing
    /// (queued or being written), and those whose brief failed, listed where the rules put them
    /// (#583). Their rows say so.
    briefs: BriefMarks,
    _inbox: Subscription,
    _status: Subscription,
}

/// What the inbox's rows say of their briefs.
#[derive(Debug, Default, PartialEq, Eq)]
struct BriefMarks {
    /// Queued or being written.
    writing: HashSet<ItemKey>,
    /// Failed: the rules placed the item.
    failed: HashSet<ItemKey>,
}

impl BriefMarks {
    fn of(briefs: &gargouille_engine::BriefsStatus) -> Self {
        Self {
            writing: briefs.being_briefed().cloned().collect(),
            failed: briefs.failed.iter().cloned().collect(),
        }
    }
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
impl EventEmitter<StartWith> for InboxView {}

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
        let status = bridge.read(cx).status().clone();
        let briefs = BriefMarks::of(&status.read(cx).get().briefs);
        let status = cx.observe(&status, |view: &mut Self, status, cx| {
            let briefs = BriefMarks::of(&status.read(cx).get().briefs);
            if view.briefs != briefs {
                view.briefs = briefs;
                cx.notify();
            }
        });
        let mut view = Self {
            bridge: bridge.clone(),
            engine,
            inbox,
            searching: None,
            totals: [0; GROUPS],
            sources,
            groups: Default::default(),
            open: [Group::NeedsMe, Group::Dismissed, Group::Later, Group::Done].map(|group| group.opens(false)),
            shown: [PAGE; GROUPS],
            agent: false,
            selected: None,
            choice: Choice::default(),
            selection: None,
            group_keys: Default::default(),
            focus: cx.focus_handle(),
            no_connections,
            briefs,
            _inbox: observe,
            _status: status,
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

    /// Whether there is no connection: its empty state asks for one.
    #[must_use]
    pub fn no_connections(&self) -> bool {
        self.no_connections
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

    /// Puts the focus in the search field, opened if it was not, its text selected (#809).
    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.searching.is_none() {
            self.toggle_search(window, cx);
        }
        if let Some(searching) = &self.searching {
            searching.field.update(cx, |field, cx| {
                field.focus(window, cx);
                field.select_all(window, cx);
            });
        }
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

    /// What the place counts, in the whole inbox whatever is searched: sorted by the agent, what
    /// needs the user alone; by care, what is not done (what needs the user, and what can wait).
    #[must_use]
    pub fn count(&self) -> usize {
        if self.agent {
            self.totals[Group::NeedsMe as usize]
        } else {
            self.totals[Group::NeedsMe as usize] + self.totals[Group::Later as usize]
        }
    }

    /// How many items need the user, in the whole inbox.
    #[must_use]
    pub fn needs_me(&self) -> usize {
        self.totals[Group::NeedsMe as usize]
    }

    fn regroup(&mut self, cx: &mut Context<Self>) {
        let agent = self.inbox.read(cx).agent_sorted();
        let mut totals = [0; GROUPS];
        for row in self.inbox.read(cx).rows() {
            totals[Group::sorted(row, agent) as usize] += 1;
        }
        self.totals = totals;
        let rows = self.live_query().read(cx).rows();
        let mut groups: [Vec<usize>; GROUPS] = Default::default();
        for (at, row) in rows.iter().enumerate() {
            groups[Group::sorted(row, agent) as usize].push(at);
        }
        self.group_keys = groups.each_ref().map(|group| {
            group
                .iter()
                .filter_map(|&at| rows.get(at).map(|row| SharedString::from(row.key.to_string())))
                .collect()
        });
        self.groups = groups;
        if agent != self.agent {
            // Sorted anew: each group opens as it starts.
            self.agent = agent;
            for group in Group::order(true) {
                self.open[*group as usize] = group.opens(agent);
            }
        }
        self.rechoose(cx);
    }

    /// The items chosen together, in the list's order (those a filter hides after the others).
    #[must_use]
    pub fn chosen(&self) -> Vec<ItemKey> {
        self.choice.items().iter().map(|item| item.key.clone()).collect()
    }

    /// Chooses the rows `keys` ([`ItemKey`]'s text) among those shown, as the list says: those a
    /// filter hides stay chosen; none clears them all.
    pub fn set_chosen(&mut self, keys: &[SharedString], cx: &mut Context<Self>) {
        if self.choice.set(keys) {
            self.rechoose(cx);
            cx.notify();
        }
    }

    /// Chooses none: the selection ends.
    pub fn clear_chosen(&mut self, cx: &mut Context<Self>) {
        self.set_chosen(&[], cx);
    }

    /// Resolves the choice against the whole inbox (an item gone drops out; one the search hides
    /// stays) and builds what can be done with it.
    fn rechoose(&mut self, cx: &mut Context<Self>) {
        let agent = self.agent;
        let wanted = self.choice.wanted();
        // Each item's place in the whole inbox's list: its group's, then its own.
        let inbox = self.inbox.read(cx).rows();
        let known: HashMap<ItemKey, (usize, ChosenItem)> = inbox
            .iter()
            .enumerate()
            .filter(|(_, row)| wanted.contains(&row.key))
            .map(|(at, row)| {
                let group = Group::sorted(row, agent);
                let rank = Group::order(agent)
                    .iter()
                    .position(|shown| *shown == group)
                    .unwrap_or(GROUPS);
                let item = ChosenItem {
                    key: row.key.clone(),
                    group: Some(group),
                    done: row.done,
                };
                (row.key.clone(), (rank * inbox.len() + at, item))
            })
            .collect();
        let shown: HashSet<SharedString> = self
            .live_query()
            .read(cx)
            .rows()
            .iter()
            .filter(|row| wanted.contains(&row.key))
            .map(|row| SharedString::from(row.key.to_string()))
            .collect();
        self.choice
            .resolve(|_, item| known.get(item).cloned(), |key| shown.contains(key));
        let (clearing, starting) = (cx.entity().downgrade(), cx.entity().downgrade());
        self.selection = Selection::of(
            &self.engine,
            &self.choice,
            agent,
            move |_, cx| {
                let _ = clearing.update(cx, |view, cx| view.clear_chosen(cx));
            },
            move |items, _, cx| {
                let items = items.to_vec();
                let _ = starting.update(cx, |view, cx| view.begin_start(items, cx));
            },
        );
    }

    /// The user asked to start a session with `items`: its draft opens ([`StartWith`]), the
    /// selection ends.
    fn begin_start(&mut self, items: Vec<ItemKey>, cx: &mut Context<Self>) {
        self.clear_chosen(cx);
        cx.emit(StartWith(items));
        cx.notify();
    }

    /// How many items the list shows: every group's, folded or not.
    fn shown(&self) -> usize {
        self.groups.iter().map(Vec::len).sum()
    }

    /// Where the selected item is: its group's place in the list, and its place in it.
    fn selected_place(&self, rows: &[Row]) -> Option<(usize, usize)> {
        let selected = self.selected.as_ref()?;
        Group::order(self.agent).iter().enumerate().find_map(|(shown, group)| {
            self.groups[*group as usize]
                .iter()
                .position(|&at| rows.get(at).is_some_and(|row| &row.key == selected))
                .map(|place| (shown, place))
        })
    }

    /// The item at `place` in the group at `shown` in the list, as the list holds it now.
    fn key_at(&self, shown: usize, place: usize, cx: &App) -> Option<ItemKey> {
        let group = Group::order(self.agent).get(shown)?;
        let at = *self.groups[*group as usize].get(place)?;
        self.live_query().read(cx).rows().get(at).map(|row| row.key.clone())
    }

    /// Moves the row selected to `group` (Done: marks it done, or not done when it is), through
    /// the engine; the list follows through the bridge.
    /// While two or more rows are chosen, it moves them all instead.
    fn move_selected(&mut self, group: Group, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(selection) = self.selection.clone() {
            selection.apply(group, window, cx);
            return;
        }
        let Some(key) = self.selected.clone() else { return };
        let Some((from, done)) = self
            .live_query()
            .read(cx)
            .rows()
            .iter()
            .find(|row| row.key == key)
            .map(|row| (Group::sorted(row, self.agent), row.done))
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
        let (engine, group, done, agent) = (
            Arc::clone(&self.engine),
            Group::sorted(row, self.agent),
            row.done,
            self.agent,
        );
        let menu_key = key.clone();
        // A row chosen with others: its menu acts on them all.
        let chosen = self
            .selection
            .clone()
            .filter(|_| self.choice.contains(id.strip_prefix("row-").unwrap_or_default()));
        with_facts(
            ItemRow::new(ElementId::Name(id.clone()), row.item_type, row.state, row.title.clone()),
            row,
            &id,
        )
        .when_some(source, ItemRow::source)
        .when(self.briefs.failed.contains(&row.key), |item| {
            item.failed(text("brief.failed_row"))
        })
        .when(self.briefs.writing.contains(&row.key), |item| {
            item.pending(text("brief.pending_row"))
        })
        .selected(selected)
        .highlighted(selected && keyboard)
        .muted(muted(row, group))
        .on_click(cx.listener(move |view, _, _, cx| view.select(key.clone(), cx)))
        .context_menu(move |_, _| {
            if let Some(chosen) = &chosen {
                return chosen.menu();
            }
            let (view, open) = (weak.clone(), menu_key.clone());
            item_menu(&engine, menu_key.clone(), Some(group), done, agent, move |_, cx| {
                let _ = view.update(cx, |view, cx| view.select(open.clone(), cx));
            })
        })
    }
}

/// `item`, the row `id` of `row`, told what is known of it: its state in words, where it is, who
/// wrote it, why it is here and what the model made of it, its checks and comments, when it
/// changed. The inbox's rows and a view's say the same.
pub(crate) fn with_facts(item: ItemRow, row: &Row, id: &str) -> ItemRow {
    let (short, full) = row.time.clone();
    item.state_label(text(&format!("state.{}", row.state.as_str())))
        .reference(row.reference.clone())
        .when_some(row.author.clone(), |item, author| {
            item.author(author, row.author_picture.clone())
        })
        .when_some(row.reason.clone(), |item, (reason, tone)| item.reason(reason, tone))
        .when_some(row.brief.clone(), ItemRow::brief)
        .when_some(row.checks.clone(), |item, (state, count, label)| {
            let checks = ChecksStatus::new(ElementId::Name(format!("{id}-checks").into()), state, label);
            item.checks(if count > 0 { checks.count(count) } else { checks })
        })
        .when_some(row.comments.clone(), |item, (count, label)| item.comments(count, label))
        .time(RelativeTime::new(
            ElementId::Name(format!("{id}-time").into()),
            short,
            full,
        ))
}

/// What can be done with `key`, in inbox group `group` (`None`: the inbox does not hold it, a
/// list's item in a view) and marked done or not (`done`), wherever it is shown: the inbox's row,
/// a view's, and the item in a text ([`crate::live`]). Open does `open`; the moves to the other
/// groups, only for an item the inbox holds, named as the inbox names them (sorted by the agent: `agent`), Mark done
/// and Mark not done go through the engine, their result shown through the bridge.
pub fn item_menu(
    engine: &Arc<Engine>,
    key: ItemKey,
    group: Option<Group>,
    done: bool,
    agent: bool,
    open: impl Fn(&mut Window, &mut App) + 'static,
) -> Menu {
    let mut menu = Menu::new()
        .item(
            MenuItem::new(text("inbox.open"))
                .icon(IconName::PanelRight)
                .on_click(move |_, window, cx| open(window, cx)),
        )
        .separator();
    for (to, icon) in [(Group::NeedsMe, IconName::Bell), (Group::Later, IconName::Clock)] {
        if group.is_some_and(|group| moves(group, to, done)) {
            let (engine, key) = (Arc::clone(engine), key.clone());
            let label = to.move_label(agent);
            menu = menu.item(MenuItem::new(label).icon(icon).on_click(move |_, window, cx| {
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

impl InboxView {
    /// `group`, its `rows` drawn (none when folded), "Show more" when some are not, or an (i)
    /// icon at the end of its title whose tooltip and name are `trailing`.
    fn render_group(
        &self,
        group: Group,
        rows: Vec<Row>,
        trailing: Option<String>,
        keyboard: bool,
        cx: &mut Context<Self>,
    ) -> ListGroup {
        let at = group as usize;
        let count = self.groups[at].len();
        let open = self.open[at];
        let hidden = count.saturating_sub(self.shown[at]);
        let view = cx.entity();
        let more = (open && hidden > 0).then(|| {
            let label = rust_i18n::t!("inbox.more", count = hidden.min(PAGE)).into_owned();
            let view = view.clone();
            move |_: &mut Window, _: &mut App| {
                let view = view.clone();
                Button::new(
                    ElementId::Name(format!("inbox-group-{}-more", group.id()).into()),
                    label.clone(),
                )
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Sm)
                .on_click(move |_, _, cx| view.update(cx, |view, cx| view.show_more(group, cx)))
            }
        });
        // Only the rows in view are built, as they show; a folded group's are not.
        let part = ListGroup::new(
            ElementId::Name(format!("inbox-group-{}", group.id()).into()),
            text(group.label_key(self.agent)),
        )
        .count(count)
        .open(open)
        .on_toggle(cx.listener(move |view, open: &bool, _, cx| view.set_open(group, *open, cx)))
        .row_keys(Rc::clone(&self.group_keys[at]))
        .rows(rows.len(), move |at, _, cx| {
            view.update(cx, |view, cx| view.render_row(&rows[at], keyboard, cx))
        });
        if more.is_none() && trailing.is_none() {
            return part;
        }
        part.trailing(move |window, cx| {
            // The kit's icon button: the keyboard reaches it, its name is the text, its tooltip
            // shows it on hover; a click or Enter opens it in a popover (#480 brings the kit's
            // info tip).
            let info = trailing.clone().map(|said| {
                let id = format!("inbox-group-{}-rules", group.id());
                let button = Button::icon(
                    ElementId::Name(format!("{id}-info").into()),
                    IconName::Info,
                    said.clone(),
                )
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Sm);
                Popover::new(ElementId::Name(id.clone().into()), button, move |_, _| {
                    div()
                        .max_w(Width::Sidebar)
                        .child(Label::new(said.clone()).id(ElementId::Name(format!("{id}-text").into())))
                        .into_any_element()
                })
            });
            div()
                .flex()
                .items_center()
                .gap(Space::Xxs)
                .children(info)
                .children(more.as_ref().map(|more| more(window, cx)))
        })
    }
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
            .child(
                // A search landmark, for assistive technology.
                div()
                    .id("inbox-search")
                    .test_support()
                    .role(Role::Search)
                    .aria_label(text("inbox.search.landmark"))
                    .flex_shrink_0()
                    // Inset on every side, as the kit lays out a focused search at the top of
                    // its panel: the panel's content scrolls and cuts what passes its top edge,
                    // the field's focus ring included.
                    .px(Space::Sm)
                    .py(Space::Xs)
                    .child(field),
            )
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
        let order = Group::order(self.agent);
        let drawn: Vec<Vec<Row>> = order
            .iter()
            .map(|&group| {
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
            })
            .collect();
        // What the rules put in Dismissed, apart from what briefs did.
        let by_rules = self.groups[Group::Dismissed as usize]
            .iter()
            .filter(|&&at| inbox.rows().get(at).is_some_and(|row| row.care == Care::Dismissed))
            .count();
        let bar = self
            .selection
            .as_ref()
            .map(|selection| selection.bar("inbox-selection"));
        let mut grouped = GroupedList::new("inbox-rows", text("inbox.list"));
        for (&group, rows) in order.iter().zip(drawn) {
            let trailing = (group == Group::Dismissed && by_rules > 0).then(|| by_rules_text(by_rules));
            grouped = grouped.group(self.render_group(group, rows, trailing, keyboard, cx));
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
            .child(
                grouped
                    .keys(
                        &self.focus,
                        selected,
                        cx.listener(|view, &(group, place): &(usize, usize), _, cx| {
                            if let Some(key) = view.key_at(group, place, cx) {
                                view.select(key, cx);
                            }
                        }),
                    )
                    .multi_select(
                        self.choice.shown(),
                        cx.listener(|view, chosen: &[SharedString], _, cx| view.set_chosen(chosen, cx)),
                    )
                    .when_some(bar, |list, bar| list.selection_bar(bar)),
            )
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
            reference: SharedString::default(),
            reason: None,
            author: None,
            author_picture: None,
            brief: None,
            checks: None,
            comments: None,
            time: (SharedString::default(), SharedString::default()),
            group: None,
            moved: false,
            done,
            url: None,
        }
    }

    fn briefed(care: Care, group: Option<BriefGroup>, moved: bool) -> Row {
        Row {
            group,
            moved,
            ..row(care, false)
        }
    }

    #[test]
    fn sorted_by_the_agent_the_briefs_group_wins_unless_the_user_moved_it() {
        let sorted = |row: &Row| Group::sorted(row, true);
        assert_eq!(sorted(&briefed(Care::NeedsMe, None, false)), Group::NeedsMe);
        assert_eq!(
            sorted(&briefed(Care::NeedsMe, Some(BriefGroup::NeedsYou), false)),
            Group::NeedsMe
        );
        assert_eq!(
            sorted(&briefed(Care::NeedsMe, Some(BriefGroup::Handled), false)),
            Group::Dismissed
        );
        assert_eq!(
            sorted(&briefed(Care::NeedsMe, Some(BriefGroup::Fyi), false)),
            Group::Later,
            "for your information"
        );
        assert_eq!(
            sorted(&briefed(Care::NeedsMe, Some(BriefGroup::Handled), true)),
            Group::NeedsMe,
            "moved by hand: the user's verdict holds"
        );
        assert_eq!(sorted(&briefed(Care::Later, None, false)), Group::Later);
        assert_eq!(
            sorted(&briefed(Care::Dismissed, None, false)),
            Group::Dismissed,
            "ruled out by the rules: dismissed"
        );
        assert_eq!(sorted(&row(Care::NeedsMe, true)), Group::Done);
        assert!(muted(&briefed(Care::Dismissed, None, false), Group::Dismissed));
    }

    #[test]
    fn without_a_model_the_groups_are_the_cares() {
        let classic = |row: &Row| Group::sorted(row, false);
        assert_eq!(
            classic(&briefed(Care::NeedsMe, Some(BriefGroup::Handled), false)),
            Group::NeedsMe
        );
        assert_eq!(classic(&briefed(Care::Dismissed, None, false)), Group::Done);
        assert_eq!(
            Group::order(false),
            [Group::NeedsMe, Group::Later, Group::Done].as_slice()
        );
        assert_eq!(
            Group::order(true),
            [Group::NeedsMe, Group::Later, Group::Dismissed, Group::Done].as_slice()
        );
        for agent in [false, true] {
            for group in Group::order(agent) {
                let key = group.label_key(agent);
                assert_ne!(crate::text(key).as_ref(), key, "no text for {key}");
            }
        }
        assert_eq!(crate::text(Group::NeedsMe.label_key(true)).as_ref(), "Needs you");
        assert_eq!(crate::text(Group::Dismissed.label_key(true)).as_ref(), "Dismissed");
        assert_eq!(
            crate::text(Group::Later.label_key(true)).as_ref(),
            "For your information"
        );
    }

    #[test]
    fn the_rules_count_says_one_or_several() {
        assert_eq!(
            by_rules_text(1),
            "1 of these was ruled out automatically by Gargouille's rules (subscribed threads, bots, \
             closed items), no model asked"
        );
        assert_eq!(
            by_rules_text(3),
            "3 of these were ruled out automatically by Gargouille's rules (subscribed threads, \
             bots, closed items), no model asked"
        );
    }

    #[test]
    fn only_what_is_marked_done_is_muted() {
        let dismissed = row(Care::Dismissed, false);
        let done = row(Care::NeedsMe, true);
        assert_eq!((Group::of(&dismissed), Group::of(&done)), (Group::Done, Group::Done));
        assert!(
            !muted(&dismissed, Group::Done),
            "not for the user: in Done, its normal colour"
        );
        assert!(muted(&done, Group::Done), "marked done: quieter");
        assert!(
            muted(&row(Care::Dismissed, true), Group::Done),
            "a dismissed row marked done is muted"
        );
        assert!(!muted(&row(Care::NeedsMe, false), Group::NeedsMe));
        assert!(!muted(&row(Care::Later, false), Group::Later));
    }
}
