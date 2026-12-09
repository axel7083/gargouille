//! Code review: a pull or merge request's changes, read from its source when the review asks;
//! the line comments the user is writing and the files they marked viewed, kept in the store.

use std::sync::Arc;

use gargouille_model::{ChangeRange, Changes, ItemKey, NewReviewDraft, Timestamp};
use gargouille_store::Writer;

use crate::{Error, Result, Shared};

/// `key`'s changes over `range`, through the connection that read it.
pub(crate) async fn changes(shared: &Arc<Shared>, key: ItemKey, range: ChangeRange) -> Result<Changes> {
    let lookup = key.clone();
    let item = shared
        .store(move |store| store.read(|r| r.item(&lookup)))
        .await?
        .ok_or_else(|| Error::UnknownItem(key.clone()))?;
    crate::ready(shared).await?;
    let connector = shared.connector(&item.connection)?;
    Ok(connector.changes(&key, &range).await?)
}

/// Keeps `draft`; refused without text.
pub(crate) async fn add_draft(shared: &Arc<Shared>, draft: NewReviewDraft) -> Result<i64> {
    if draft.body.trim().is_empty() {
        return Err(Error::EmptyDraft);
    }
    write(shared, move |w| w.add_review_draft(&draft, Timestamp::now())).await
}

/// Changes draft `id`'s text; refused without text.
pub(crate) async fn edit_draft(shared: &Arc<Shared>, id: i64, body: String) -> Result<bool> {
    if body.trim().is_empty() {
        return Err(Error::EmptyDraft);
    }
    write(shared, move |w| w.edit_review_draft(id, &body, Timestamp::now())).await
}

/// Runs `call` in a write transaction and publishes what it changed.
pub(crate) async fn write<T: Send + 'static>(
    shared: &Arc<Shared>,
    call: impl FnOnce(&mut Writer<'_>) -> gargouille_store::Result<T> + Send + 'static,
) -> Result<T> {
    let (value, commit) = shared.store(move |store| store.write(call)).await?;
    shared.publish(commit);
    Ok(value)
}
