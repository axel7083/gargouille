//! People to mention in a comment (what follows an `@`): who can be assigned the ticket first,
//! then the site's users.

use gargouille_model::{ItemKey, ItemRef};
use gargouille_source::http::Request;
use gargouille_source::{Error, Person, Result};

use crate::{Api, JiraConnector, api};

/// How many people each list reads: one page.
const PER_PAGE: &str = "20";

/// [`Connector::people`](gargouille_source::Connector::people): the people who can be assigned
/// ticket `item` matching `text` (`/user/assignable/search`), then the site's users
/// (`/user/search`), each once, by their account id on Cloud and their name on Server; apps',
/// customers' and inactive accounts left out. Cloud searches by `query`, Server by `username`.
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
    let assignable: Vec<api::User> = connector
        .read
        .send(
            Request::get("/user/assignable/search")
                .query("issueKey", ticket.as_str())
                .query(by, text)
                .query("maxResults", PER_PAGE),
        )
        .await?
        .json()?;
    let users: Vec<api::User> = connector
        .read
        .send(
            Request::get("/user/search")
                .query(by, text)
                .query("maxResults", PER_PAGE),
        )
        .await?
        .json()?;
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
        people.push(Person {
            handle,
            name: Some(user.display_name).filter(|name| !name.trim().is_empty()),
            avatar,
        });
    }
    Ok(people)
}
