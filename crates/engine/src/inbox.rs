use std::collections::HashMap;

use gargouille_model::{Action, Care, Item, ItemKey, Reason, Section, Timestamp};
use gargouille_store::EntryRow;

use crate::attention::{self, Facts};
use crate::{Result, Shared};

/// Which part of the inbox.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct InboxQuery {
    /// Include items marked done.
    pub include_done: bool,
    /// Only items with this care.
    pub care: Option<Care>,
}

/// An item of the inbox, merged across the feeds that returned it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct InboxRow {
    /// The item.
    pub item: Item,
    /// Whether it needs the user.
    pub care: Care,
    /// The strongest reason among its feeds.
    pub reason: Option<Reason>,
    /// Unread in at least one feed.
    pub unread: bool,
    /// Marked done, and not changed by its source since.
    pub done: bool,
    /// The feeds it is in.
    pub feeds: Vec<String>,
}

pub(crate) async fn query(shared: &Shared, query: InboxQuery) -> Result<Vec<InboxRow>> {
    let entries = shared.store(|store| store.read(|r| r.entries())).await?;
    Ok(merge(entries)
        .into_iter()
        .filter(|row| query.include_done || !row.done)
        .filter(|row| query.care.is_none_or(|care| care == row.care))
        .collect())
}

/// One item, as the item panel shows it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ItemView {
    /// The item, with what the inbox knows of it.
    pub row: InboxRow,
    /// Its details, if they were read; [`crate::Engine::refresh_details`] reads them.
    pub sections: Option<Vec<Section>>,
    /// When the details were read.
    pub fetched_at: Option<Timestamp>,
    /// What a click may do on it at its source.
    pub actions: Vec<Action>,
}

pub(crate) async fn item(shared: &Shared, key: ItemKey) -> Result<Option<ItemView>> {
    let lookup = key.clone();
    let (entries, details) = shared
        .store(move |store| {
            let entries = store.read(|r| r.entries())?;
            let details = store.read(|r| r.details(&lookup))?;
            Ok((entries, details))
        })
        .await?;
    let entries = entries.into_iter().filter(|entry| entry.row.item.key == key).collect();
    let Some(row) = merge(entries).into_iter().next() else {
        return Ok(None);
    };
    let sections = details.as_ref().map(|details| details.sections.clone());
    let actions = shared.connector(&row.item.connection).map_or_else(
        |_| Vec::new(),
        |connector| connector.actions(&row.item, sections.as_deref().unwrap_or_default()),
    );
    Ok(Some(ItemView {
        row,
        sections,
        fetched_at: details.map(|details| details.fetched_at),
        actions,
    }))
}

/// Merges entries per item, keeping the order of the first (newest) entry of each.
pub(crate) fn merge(entries: Vec<EntryRow>) -> Vec<InboxRow> {
    let mut rows: Vec<InboxRow> = Vec::new();
    let mut index: HashMap<gargouille_model::ItemKey, usize> = HashMap::new();
    for EntryRow { feed, row } in entries {
        let care = attention::care(Facts {
            reason: row.reason,
            state: row.item.state,
            author_is_bot: row.item.author_is_bot,
            user_care: row.state.care,
        });
        if let Some(&at) = index.get(&row.item.key) {
            let merged = &mut rows[at];
            merged.feeds.push(feed);
            merged.unread |= row.unread;
            if attention::rank(care) > attention::rank(merged.care) {
                merged.care = care;
                merged.reason = row.reason;
            }
            continue;
        }
        index.insert(row.item.key.clone(), rows.len());
        rows.push(InboxRow {
            done: row.state.is_done(row.item.updated_at),
            item: row.item,
            care,
            reason: row.reason,
            unread: row.unread,
            feeds: vec![feed],
        });
    }
    rows
}
