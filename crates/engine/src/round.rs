//! A frontend's round: everything it shows of the store, read from one state of it (#675).
//!
//! A frontend following the changes reads again, at each batch of them, the lists, the searches
//! and the items it shows. Read one at a time, a write landing between two reads would show an
//! item one way in a list and another in its tab until the next round. A round reads them all in
//! one read of the store ([`gargouille_store::Store::read`]: one transaction, one revision), then
//! builds what each shows off the blocking pool: the rules, the briefs, the pictures kept.

use gargouille_model::agent::{BackgroundWork, SessionKey, SessionSummary, Transcript, TranscriptEntry, Window};
use gargouille_model::{Item, ItemKey, Revision};
use gargouille_source::ReferenceContext;
use gargouille_store::{EntryRow, StoredView};

use crate::inbox::{self, InboxList, InboxQuery, InboxRow, ItemView, Known, StoredItem};
use crate::views::{self, ViewId, ViewInfo, ViewRow};
use crate::{Result, Shared, briefs};

/// What a round reads; what it leaves empty or `false` is not read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RoundQuery {
    /// The inbox, as it is shown.
    pub inbox: Option<InboxQuery>,
    /// Searches of the inbox, each read like it.
    pub searches: Vec<InboxQuery>,
    /// The views' list.
    pub views: bool,
    /// The items of these views.
    pub view_rows: Vec<ViewId>,
    /// These items, stored, by their key (what no list holds); never read from a source.
    pub stored_items: Vec<ItemKey>,
    /// What texts are read against ([`crate::Engine::reference_context`], with no item of their
    /// own).
    pub reference_context: bool,
    /// These items as their panels show them ([`crate::Engine::item`]).
    pub items: Vec<ItemKey>,
    /// The sessions' list ([`crate::Engine::sessions`]).
    pub sessions: bool,
    /// The sub-agents of these sessions ([`crate::Engine::subagents`]).
    pub subagents: Vec<SessionKey>,
    /// These sessions' transcripts, each over its window ([`crate::Engine::session_window`]).
    pub windows: Vec<(SessionKey, Window)>,
}

/// What a round read, all of it of the store at [`Round::revision`]; each part in its query's
/// order.
#[derive(Debug, Clone, PartialEq)]
pub struct Round {
    /// The store's revision it was read at.
    pub revision: Revision,
    /// The inbox.
    pub inbox: Option<InboxList>,
    /// Each search's list.
    pub searches: Vec<InboxList>,
    /// The views' list.
    pub views: Option<Vec<ViewInfo>>,
    /// Each view's items.
    pub view_rows: Vec<(ViewId, Vec<ViewRow>)>,
    /// The items stored among those asked for by their key.
    pub stored_items: Vec<Item>,
    /// What texts are read against.
    pub reference_context: Option<ReferenceContext>,
    /// Each item as its panel shows it; `None` when it is not stored.
    pub items: Vec<(ItemKey, Option<ItemView>)>,
    /// The sessions' list.
    pub sessions: Option<Vec<SessionSummary>>,
    /// Each session's sub-agents.
    pub subagents: Vec<(SessionKey, Vec<SessionSummary>)>,
    /// Each session's transcript over its window (`None` when it is not stored), with the
    /// entries its background list names, wherever they are in it (none when it names none).
    pub windows: Vec<SessionWindow>,
}

/// A session's transcript, as a round read it.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionWindow {
    /// The session.
    pub key: SessionKey,
    /// Its window, as asked.
    pub window: Window,
    /// Its entries in it; `None` when it is not stored.
    pub transcript: Option<Transcript>,
    /// The entries its background list names: the tool calls and terminals still running.
    pub background: Vec<TranscriptEntry>,
}

/// What the store holds of a round, read in one transaction.
struct StoreState {
    revision: Revision,
    entries: Option<(Vec<EntryRow>, Known)>,
    saved: Vec<StoredView>,
    stored_items: Vec<Item>,
    items: Vec<(ItemKey, StoredItem)>,
    sessions: Option<Vec<SessionSummary>>,
    subagents: Vec<(SessionKey, Vec<SessionSummary>)>,
    windows: Vec<SessionWindow>,
}

impl RoundQuery {
    /// Whether it reads the feeds' entries: a list, an item, what texts are read against.
    fn reads_entries(&self) -> bool {
        self.inbox.is_some()
            || !self.searches.is_empty()
            || self.views
            || !self.view_rows.is_empty()
            || self.reference_context
            || !self.items.is_empty()
    }
}

pub(crate) async fn read(shared: &Shared, query: RoundQuery) -> Result<Round> {
    // What the store does not hold, read before it: how the inbox is sorted.
    let sorting = if query.inbox.is_some() || !query.searches.is_empty() {
        Some(briefs::Sorting::read(shared).await)
    } else {
        None
    };
    let logins = shared.logins.all();
    let asked = query.clone();
    let stored = shared
        .store(move |store| store.read(|r| read_stored(r, &asked, logins)))
        .await?;
    let StoreState {
        revision,
        entries,
        saved,
        stored_items,
        items: stored_of_items,
        sessions,
        subagents,
        windows,
    } = stored;
    let (entries, known) = entries.unwrap_or_default();
    let saved = views::definitions(saved);

    let event_entries = if sorting.is_some() {
        inbox::events_only(entries.clone(), &shared.event_feeds())
    } else {
        Vec::new()
    };
    let list = |query: &InboxQuery, sorting: &briefs::Sorting| {
        inbox::list(shared, query, sorting, event_entries.clone(), &known)
    };
    let mut inbox_list = match (&query.inbox, &sorting) {
        (Some(query), Some(sorting)) => Some(list(query, sorting)),
        _ => None,
    };
    let mut searches: Vec<InboxList> = match &sorting {
        Some(sorting) => query.searches.iter().map(|query| list(query, sorting)).collect(),
        None => Vec::new(),
    };
    let merged = if query.views || !query.view_rows.is_empty() {
        inbox::merge(entries.clone(), &known)
    } else {
        Vec::new()
    };
    let views = query.views.then(|| views::list_of(shared, &entries, &merged, &saved));
    let mut view_rows: Vec<(ViewId, Vec<ViewRow>)> = query
        .view_rows
        .iter()
        .map(|id| (id.clone(), views::rows_of(shared, id, &entries, merged.clone(), &saved)))
        .collect();
    // The pictures kept, for every row of every list at once.
    let mut rows: Vec<&mut InboxRow> = inbox_list
        .iter_mut()
        .chain(searches.iter_mut())
        .flat_map(|list| list.rows.iter_mut())
        .collect();
    for (_, view) in &mut view_rows {
        rows.extend(view.iter_mut().map(|row| &mut row.row));
    }
    inbox::with_pictures(shared, rows.into_iter()).await;
    let reference_context = query.reference_context.then(|| reference_context(shared, &entries));
    let mut items = Vec::with_capacity(stored_of_items.len());
    for (key, stored) in stored_of_items {
        let view = inbox::item_view(shared, &key, &entries, &known, stored).await;
        items.push((key, view));
    }
    Ok(Round {
        revision,
        inbox: inbox_list,
        searches,
        views,
        view_rows,
        stored_items,
        reference_context,
        items,
        sessions,
        subagents,
        windows,
    })
}

/// What `r` reads of what `query` asks: everything a round shows of the store, in one read.
fn read_stored(
    r: &gargouille_store::Reader<'_>,
    query: &RoundQuery,
    logins: std::collections::HashMap<String, String>,
) -> gargouille_store::Result<StoreState> {
    let revision = r.revision()?;
    let entries = if query.reads_entries() {
        Some(Known::read_in(r, logins)?)
    } else {
        None
    };
    let saved = if query.views || query.view_rows.iter().any(|id| matches!(id, ViewId::Saved(_))) {
        r.views()?
    } else {
        Vec::new()
    };
    let mut stored_items = Vec::with_capacity(query.stored_items.len());
    for key in &query.stored_items {
        if let Some(item) = r.item(key)? {
            stored_items.push(item);
        }
    }
    let feeds: &[EntryRow] = entries.as_ref().map_or(&[], |(entries, _)| entries);
    let mut items = Vec::with_capacity(query.items.len());
    for key in &query.items {
        items.push((key.clone(), StoredItem::read_in(r, key, feeds)?));
    }
    let sessions = if query.sessions { Some(r.sessions()?) } else { None };
    let mut subagents = Vec::with_capacity(query.subagents.len());
    for parent in &query.subagents {
        subagents.push((*parent, r.subagents(*parent)?));
    }
    let mut windows = Vec::with_capacity(query.windows.len());
    for (key, window) in &query.windows {
        let transcript = r.transcript_window(*key, *window)?;
        let names = transcript
            .as_ref()
            .is_some_and(|transcript| names_entries(transcript.summary.background.as_deref()));
        let background = if names { r.background_entries(*key)? } else { Vec::new() };
        windows.push(SessionWindow {
            key: *key,
            window: *window,
            transcript,
            background,
        });
    }
    Ok(StoreState {
        revision,
        entries,
        saved,
        stored_items,
        items,
        sessions,
        subagents,
        windows,
    })
}

/// Whether `listed` names a tool call or a terminal, whose entries are read with it.
fn names_entries(listed: Option<&[BackgroundWork]>) -> bool {
    listed.is_some_and(|listed| {
        listed
            .iter()
            .any(|work| matches!(work, BackgroundWork::ToolCall(_) | BackgroundWork::Terminal(_)))
    })
}

/// What texts are read against, of the feeds' `entries`: the configured connections' hosts, the
/// containers of the items they hold.
pub(crate) fn reference_context(shared: &Shared, entries: &[EntryRow]) -> ReferenceContext {
    let mut containers: Vec<_> = entries
        .iter()
        .map(|entry| crate::container(&entry.row.item.key))
        .collect();
    containers.sort();
    containers.dedup();
    ReferenceContext {
        home: None,
        hosts: shared.source_hosts(),
        containers,
    }
}
