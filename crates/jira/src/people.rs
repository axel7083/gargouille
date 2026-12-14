//! People to mention in a comment (what follows an `@`): who can be assigned the ticket first,
//! then the site's users.

use gargouille_model::{ItemKey, ItemRef};
use gargouille_source::http::Request;
use gargouille_source::{Error, Person, Result};

use crate::{Api, JiraConnector, api};

/// How many people each list reads: one page.
const PER_PAGE: &str = "20";

/// [`Connector::people`](gargouille_source::Connector::people): the people who can be assigned
/// ticket `item` matching `text` (`/user/assignable/search`; none for a ticket the account cannot
/// see), then the site's users (`/user/search`), asked together; each once, by their account id on Cloud and their name on Server; apps',
/// customers' and inactive accounts left out; each mentioned as Jira writes it in text
/// (`[~accountid:…]`, `[~name]`). Cloud searches by `query`, Server by `username`.
/// Nothing is asked for a blank text.
pub(crate) async fn people(connector: &JiraConnector, item: &ItemKey, text: &str) -> Result<Vec<Person>> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(Vec::new());
    }
    let ItemRef::Ticket(ticket) = item.item() else {
        return Err(Error::Unsupported);
    };
    let by = match connector.api {
        Api::Cloud => "query",
        Api::Server => "username",
    };
    // Both at once: the list fills as the user types.
    let (assignable, users) = futures::join!(
        connector.read.send(
            Request::get("/user/assignable/search")
                .query("issueKey", ticket.as_str())
                .query(by, text)
                .query("maxResults", PER_PAGE),
        ),
        connector.read.send(
            Request::get("/user/search")
                .query(by, text)
                .query("maxResults", PER_PAGE),
        ),
    );
    let assignable: Vec<api::User> = match assignable {
        Ok(response) => response.json()?,
        // A ticket the account cannot see: the site's users stand.
        Err(Error::NotFound) => Vec::new(),
        Err(error) => return Err(error),
    };
    let users: Vec<api::User> = users?.json()?;
    let mut people: Vec<Person> = Vec::new();
    for user in assignable.into_iter().chain(users) {
        let person = user.account_type.as_deref().is_none_or(|kind| kind == "atlassian");
        if !person || user.active == Some(false) {
            continue;
        }
        let Some(handle) = user.id().map(str::to_owned) else {
            continue;
        };
        if people.iter().any(|known| known.handle == handle) {
            continue;
        }
        let avatar = user.avatar();
        let (mention, shown) = match connector.api {
            // An account id nobody reads: shown by name.
            Api::Cloud => (format!("[~accountid:{handle}]"), None),
            Api::Server => (format!("[~{handle}]"), Some(handle.clone())),
        };
        people.push(Person {
            handle,
            shown,
            mention,
            name: Some(user.display_name).filter(|name| !name.trim().is_empty()),
            avatar,
        });
    }
    Ok(people)
}
