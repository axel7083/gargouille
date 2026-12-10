//! Views: queries over what the feeds bring, each kept by the app in its own tab.
//!
//! The built-in views keep the items by why a feed brought them ([`Reason`]): the reviews asked
//! of the user, what they wrote, what is assigned to them; open (or draft) and not marked done.
//! Each list feed the user configured (a feed whose kind says it is no event,
//! [`FeedKind::event`](gargouille_source::FeedKind::event): a search, an assigned list, a board)
//! is a view of its own: its items, the newest first; a board's
//! ([`FeedKind::board`](gargouille_source::FeedKind::board)) its cards in the board's order, each
//! with its column. A list feed's items are in views only, never in the inbox (#418).

use std::collections::HashMap;

use gargouille_model::{ItemKey, ItemState, Reason};
use gargouille_source::FeedConfig;
use gargouille_store::EntryRow;

use crate::inbox::{self, InboxRow, merge};
use crate::{Result, Shared};

/// Which view.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ViewId {
    /// The open changes whose review is asked of the user.
    ReviewRequests,
    /// What the user wrote, still open.
    Authored,
    /// What is assigned to the user, still open.
    Assigned,
    /// A list feed's items, by its id (a search, an assigned list).
    List(String),
    /// A board feed's cards, by its id.
    Board(String),
}

impl ViewId {
    /// The built-in views, in the order they are listed.
    pub const BUILT_IN: [Self; 3] = [Self::ReviewRequests, Self::Authored, Self::Assigned];

    /// The reason a feed gives an item that a built-in view keeps; `None` for a feed's view.
    #[must_use]
    pub fn reason(&self) -> Option<Reason> {
        match self {
            Self::ReviewRequests => Some(Reason::ReviewRequested),
            Self::Authored => Some(Reason::Author),
            Self::Assigned => Some(Reason::Assigned),
            Self::List(_) | Self::Board(_) => None,
        }
    }

    /// The feed whose view it is, by its id; `None` for a built-in view.
    #[must_use]
    pub fn feed(&self) -> Option<&str> {
        match self {
            Self::List(feed) | Self::Board(feed) => Some(feed),
            Self::ReviewRequests | Self::Authored | Self::Assigned => None,
        }
    }
}

/// A view, as the Views place lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct ViewInfo {
    /// Which.
    pub id: ViewId,
    /// For a list or a board, its feed: what it reads, through which connection, under which
    /// name.
    pub feed: Option<FeedConfig>,
    /// How many items it keeps now.
    pub count: usize,
}

/// Where an item is on a board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardCard {
    /// Its column, when the board placed it in one.
    pub status: Option<String>,
    /// That column's colour, as the source names it.
    pub color: Option<String>,
    /// Its place in the board's order.
    pub position: Option<u32>,
}

/// An item a view keeps.
#[derive(Debug, Clone, PartialEq)]
pub struct ViewRow {
    /// The item, as the inbox has it (merged across its feeds).
    pub row: InboxRow,
    /// Its card, in a board's view.
    pub card: Option<BoardCard>,
}

/// The list feeds of the configuration, in its order, each as its view: a board's, or a list's.
fn lists(shared: &Shared) -> Vec<(ViewId, FeedConfig)> {
    shared
        .sources
        .feeds
        .iter()
        .filter_map(|feed| {
            let kind = shared.feed_kind(feed)?;
            if kind.event {
                return None;
            }
            let id = if kind.board {
                ViewId::Board(feed.id.clone())
            } else {
                ViewId::List(feed.id.clone())
            };
            Some((id, feed.clone()))
        })
        .collect()
}

/// Why each item is in the feeds: every reason any of its entries gives.
fn reasons(entries: &[EntryRow]) -> HashMap<&ItemKey, Vec<Reason>> {
    let mut reasons: HashMap<&ItemKey, Vec<Reason>> = HashMap::new();
    for entry in entries {
        if let Some(reason) = entry.row.reason {
            reasons.entry(&entry.row.item.key).or_default().push(reason);
        }
    }
    reasons
}

/// Whether built-in view `id` keeps `row`, which its feeds bring for `reasons`: one of them is
/// the view's, and the item is still open (or a draft, or not known yet) and not marked done.
fn keeps(id: &ViewId, row: &InboxRow, reasons: Option<&Vec<Reason>>) -> bool {
    let Some(reason) = id.reason() else {
        return false;
    };
    !row.done
        && matches!(row.item.state, ItemState::Open | ItemState::Draft | ItemState::Unknown)
        && reasons.is_some_and(|reasons| reasons.contains(&reason))
}

/// The items of list feed `feed` among `entries`, each with its item merged across its feeds
/// (`rows`), the newest first.
fn listed(feed: &str, entries: &[EntryRow], rows: &HashMap<ItemKey, InboxRow>) -> Vec<ViewRow> {
    entries
        .iter()
        .filter(|entry| entry.feed == feed)
        .filter_map(|entry| {
            Some(ViewRow {
                row: rows.get(&entry.row.item.key)?.clone(),
                card: None,
            })
        })
        .collect()
}

/// The cards of board feed `feed` among `entries`, each with its item merged across its feeds
/// (`rows`), in the board's order: by position, those without one last.
fn cards(feed: &str, entries: &[EntryRow], rows: &HashMap<ItemKey, InboxRow>) -> Vec<ViewRow> {
    let mut cards: Vec<ViewRow> = entries
        .iter()
        .filter(|entry| entry.feed == feed)
        .filter_map(|entry| {
            let row = rows.get(&entry.row.item.key)?.clone();
            Some(ViewRow {
                row,
                card: Some(BoardCard {
                    status: entry.row.board_status.clone(),
                    color: entry.row.board_color.clone(),
                    position: entry.row.position,
                }),
            })
        })
        .collect();
    // Stable: cards at the same place keep the newest first.
    cards.sort_by_key(|card| card.card.as_ref().and_then(|card| card.position).unwrap_or(u32::MAX));
    cards
}

/// The views with their counts: the built-in ones, then each list feed's (a board's too).
pub(crate) async fn list(shared: &Shared) -> Result<Vec<ViewInfo>> {
    let (entries, known) = inbox::entries(shared).await?;
    let rows = merge(entries.clone(), &known);
    let why = reasons(&entries);
    let mut views: Vec<ViewInfo> = ViewId::BUILT_IN
        .into_iter()
        .map(|id| {
            let count = rows
                .iter()
                .filter(|row| keeps(&id, row, why.get(&row.item.key)))
                .count();
            ViewInfo { id, feed: None, count }
        })
        .collect();
    for (id, feed) in lists(shared) {
        let count = entries.iter().filter(|entry| entry.feed == feed.id).count();
        views.push(ViewInfo {
            id,
            feed: Some(feed),
            count,
        });
    }
    Ok(views)
}

/// What view `id` keeps, in its order: the newest first for a built-in view and a list, the
/// board's order for a board. A list or a board that is not configured as such keeps nothing.
pub(crate) async fn rows(shared: &Shared, id: ViewId) -> Result<Vec<ViewRow>> {
    let (entries, known) = inbox::entries(shared).await?;
    let merged = merge(entries.clone(), &known);
    if let Some(feed) = id.feed() {
        if !lists(shared).iter().any(|(list, _)| *list == id) {
            return Ok(Vec::new());
        }
        let rows = merged.into_iter().map(|row| (row.item.key.clone(), row)).collect();
        return Ok(match id {
            ViewId::Board(_) => cards(feed, &entries, &rows),
            _ => listed(feed, &entries, &rows),
        });
    }
    let why = reasons(&entries);
    Ok(merged
        .into_iter()
        .filter(|row| keeps(&id, row, why.get(&row.item.key)))
        .map(|row| ViewRow { row, card: None })
        .collect())
}
