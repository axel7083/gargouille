//! People to mention in a comment (what follows an `@`), searched at the item's source as the user
//! types, paced as a search ([`fetch::Asking::Search`]): a rate limit met passes the connection's
//! searches by until it resets, and a search's limit holds for it too.

use gargouille_model::ItemKey;
use gargouille_source::Person;

use crate::{Result, Shared, fetch};

/// [`crate::Engine::people`].
pub(crate) async fn people(shared: &Shared, item: ItemKey, text: String) -> Result<Vec<Person>> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(Vec::new());
    }
    crate::ready(shared).await?;
    let connection = fetch::searching(shared, &item)?;
    let connector = shared.connector(&connection)?;
    let found = {
        let _slot = shared.fetches.slot().await?;
        connector.people(&item, text).await
    };
    found.map_err(|error| {
        fetch::pass_by(shared, &connection, fetch::Asking::Search, &error);
        error.into()
    })
}
