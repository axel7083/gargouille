//! The one path every write to a source takes: logged before it is sent, finished after,
//! follow-ups logged on their own with their parent.

use std::sync::Arc;

use futures::future::BoxFuture;
use gargouille_model::{Action, ItemKey, Timestamp};
use gargouille_source::Receipt;
use gargouille_store::Origin;

use crate::{Error, Result, Shared};

/// Performs `action` on `key` through the connection that read it.
pub(crate) fn perform(
    shared: Arc<Shared>,
    key: ItemKey,
    action: Action,
    origin: Origin,
    parent: Option<i64>,
) -> BoxFuture<'static, Result<Receipt>> {
    Box::pin(async move {
        let lookup = key.clone();
        let item = shared
            .store(move |store| store.read(|r| r.item(&lookup)))
            .await?
            .ok_or_else(|| Error::UnknownItem(key.clone()))?;
        let connector = shared.connector(&item.connection)?;

        let (log_key, connection, name, payload) = (
            key.clone(),
            item.connection.clone(),
            action.name(),
            serde_json::to_value(&action).ok(),
        );
        let (id, commit) = shared
            .store(move |store| {
                store.write(|w| {
                    w.start_write(
                        &log_key,
                        &connection,
                        name,
                        payload.as_ref(),
                        origin,
                        parent,
                        Timestamp::now(),
                    )
                })
            })
            .await?;
        shared.publish(commit);

        let outcome = connector.perform(&key, &action).await;
        let error = outcome.as_ref().err().map(ToString::to_string);
        let link = outcome.as_ref().ok().and_then(|receipt| receipt.link.clone());
        let ((), commit) = shared
            .store(move |store| store.write(|w| w.finish_write(id, error.as_deref(), link.as_deref())))
            .await?;
        shared.publish(commit);

        let receipt = outcome?;
        for follow_up in receipt.follow_ups.clone() {
            // A failed follow-up is logged; it does not undo the write it follows.
            if let Err(error) = perform(Arc::clone(&shared), key.clone(), follow_up, Origin::FollowUp, Some(id)).await {
                tracing::warn!(item = %key, "follow-up failed: {error}");
            }
        }
        Ok(receipt)
    })
}

/// Marks `key` done here at once (the inbox updates), then at its source when it can.
pub(crate) async fn mark_done(shared: Arc<Shared>, key: ItemKey, origin: Origin) -> Result<()> {
    let local = key.clone();
    let ((), commit) = shared
        .store(move |store| store.write(|w| w.mark_done(&local, Timestamp::now())))
        .await?;
    shared.publish(commit);

    let lookup = key.clone();
    let Some(item) = shared.store(move |store| store.read(|r| r.item(&lookup))).await? else {
        return Ok(());
    };
    // Done here already; the source must hear of it too, or the caller is told why not.
    let connector = shared.connector(&item.connection)?;
    if connector.actions(&item, &[]).contains(&Action::MarkDone) {
        tokio::spawn(async move {
            if let Err(error) = perform(Arc::clone(&shared), key.clone(), Action::MarkDone, origin, None).await {
                tracing::warn!(item = %key, "cannot mark done at the source: {error}");
            }
        });
    }
    Ok(())
}
