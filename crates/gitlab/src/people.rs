//! People to mention in a comment (what follows an `@`): the project's members (inherited ones
//! too) first, then the instance's users.

use gargouille_model::ItemKey;
use gargouille_source::http::Request;
use gargouille_source::{Error, Person, Result};
use serde::Deserialize;

use crate::{GitLabConnector, project_id};

/// How many people each list reads: one page.
const PER_PAGE: &str = "20";

/// A member or a user, as GitLab lists them.
#[derive(Debug, Deserialize)]
struct Member {
    username: String,
    #[serde(default)]
    name: Option<String>,
    /// `active`, `blocked`, `deactivated`…; members of a project keep their row once blocked.
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    avatar_url: Option<String>,
    /// A project's or group's access token acts through it.
    #[serde(default)]
    bot: bool,
}

/// [`Connector::people`](gargouille_source::Connector::people): `item`'s project members matching
/// `text` (`/members/all`, inherited from its groups too), then the instance's users
/// (`/users?search=`), asked together; each once, blocked accounts and bots left out. An instance
/// that keeps its users to admins (401, 403 or 404 there) leaves the members. Nothing is asked for a blank text.
pub(crate) async fn people(connector: &GitLabConnector, item: &ItemKey, text: &str) -> Result<Vec<Person>> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(Vec::new());
    }
    // Both at once: the list fills as the user types.
    let (members, users) = futures::join!(
        connector.read.send(
            Request::get(format!("/projects/{}/members/all", project_id(item.path())))
                .query("query", text)
                .query("per_page", PER_PAGE),
        ),
        connector
            .read
            .send(Request::get("/users").query("search", text).query("per_page", PER_PAGE),),
    );
    let members: Vec<Member> = members?.json()?;
    let users: Vec<Member> = match users {
        Ok(response) => response.json()?,
        // Kept to admins: the members stand.
        Err(Error::Unauthorized(_) | Error::NotFound) => Vec::new(),
        Err(error) => return Err(error),
    };
    let mut people: Vec<Person> = Vec::new();
    for member in members.into_iter().chain(users) {
        if member.bot
            || member.state.as_deref().is_some_and(|state| state != "active")
            || people.iter().any(|known| known.handle == member.username)
        {
            continue;
        }
        people.push(Person {
            mention: format!("@{}", member.username),
            shown: Some(member.username.clone()),
            handle: member.username,
            name: member.name.filter(|name| !name.trim().is_empty()),
            avatar: member.avatar_url,
        });
    }
    Ok(people)
}
