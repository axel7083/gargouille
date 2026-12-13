//! People to mention in a comment (what follows an `@`): one GraphQL request, the repository's
//! mentionable users first (as GitHub's own `@` offers them), then GitHub's users.

use gargouille_model::ItemKey;
use gargouille_source::http::{Method, Request};
use gargouille_source::{Error, Person, Result};
use serde::Deserialize;

use crate::GitHubConnector;

/// One page (20) of each: the repository's, then GitHub's.
const QUERY: &str = "query($owner: String!, $name: String!, $text: String!, $users: String!) {
  repository(owner: $owner, name: $name) {
    mentionableUsers(first: 20, query: $text) { nodes { login name avatarUrl } }
  }
  search(type: USER, query: $users, first: 20) {
    nodes { __typename ... on User { login name avatarUrl } }
  }
}";

#[derive(Debug, Deserialize)]
struct Answer {
    data: Option<Data>,
    #[serde(default)]
    errors: Vec<GraphQlError>,
}

#[derive(Debug, Deserialize)]
struct GraphQlError {
    message: String,
    #[serde(rename = "type")]
    kind: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Data {
    repository: Option<Repository>,
    search: Option<Nodes>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Repository {
    mentionable_users: Nodes,
}

#[derive(Debug, Deserialize)]
struct Nodes {
    #[serde(default)]
    nodes: Vec<Option<Node>>,
}

/// A user, or what a user search also lists (an organisation: left out).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Node {
    #[serde(rename = "__typename")]
    typename: Option<String>,
    login: Option<String>,
    name: Option<String>,
    avatar_url: Option<String>,
}

/// [`Connector::people`](gargouille_source::Connector::people): `item`'s repository's mentionable
/// users matching `text`, then GitHub's users (`type:user`), each once. A repository GitHub does
/// not show (gone, or out of the token's reach) leaves GitHub's users. Nothing is asked for a
/// blank text.
pub(crate) async fn people(connector: &GitHubConnector, item: &ItemKey, text: &str) -> Result<Vec<Person>> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(Vec::new());
    }
    let (owner, name) = item.path().split_once('/').ok_or(Error::Unsupported)?;
    let request = Request::new(Method::Post, connector.graphql()).json(serde_json::json!({
        "query": QUERY,
        "variables": { "owner": owner, "name": name, "text": text, "users": format!("{text} type:user") },
    }));
    let answer: Answer = connector.read.send(request).await?.json()?;
    let Some(data) = answer.data else {
        let message = answer
            .errors
            .first()
            .map_or_else(|| "answered without data".to_owned(), |error| error.message.clone());
        return Err(Error::Other(format!("GitHub: {message}")));
    };
    // The repository alone may be refused (`NOT_FOUND`): the users' search stands.
    if let Some(error) = answer
        .errors
        .iter()
        .find(|error| error.kind.as_deref() != Some("NOT_FOUND"))
    {
        return Err(Error::Other(format!("GitHub: {}", error.message)));
    }
    let repository = data.repository.map(|repository| repository.mentionable_users.nodes);
    let users = data.search.map(|search| search.nodes);
    let mut people: Vec<Person> = Vec::new();
    for node in repository
        .into_iter()
        .flatten()
        .chain(users.into_iter().flatten())
        .flatten()
    {
        if node.typename.as_deref().is_some_and(|typename| typename != "User") {
            continue;
        }
        let Some(login) = node.login.filter(|login| !login.is_empty()) else {
            continue;
        };
        if people.iter().any(|known| known.handle == login) {
            continue;
        }
        people.push(Person {
            handle: login,
            name: node.name.filter(|name| !name.trim().is_empty()),
            avatar: node.avatar_url,
        });
    }
    Ok(people)
}
