//! GitHub and GitHub Enterprise as a source kind: the notifications feed, pull request and issue
//! details as sections, and marking a notification done.
//!
//! Everything goes through the REST API with the shared HTTP client of `gargouille-source`, so
//! conditional requests, rate limits and errors behave like every other kind.

mod api;
mod details;
mod notifications;
mod projects;
#[cfg(test)]
mod tests;

mod references;

use std::sync::Arc;
use std::time::Duration;

use futures::future::BoxFuture;
use gargouille_model::{Action, CheckStatus, Item, ItemKey, ItemRef, Section};
use gargouille_source::http::{Authorization, Http, Method, Request, Transport};
use gargouille_source::{
    Account, Auth, ConnectionConfig, Connector, Error, FeedConfig, FeedKind, FeedState, Fetched, LiveSpec, Poll,
    Receipt, Result, Secrets, SourceKind, Target, TokenUse, Validator,
};

/// The kind's id, in `sources.toml` and in item keys.
pub const KIND: &str = "github";

/// How often running checks are re-read while a panel shows them.
const LIVE_EVERY: Duration = Duration::from_secs(10);

/// How GitHub's items are shown: its mark ([Simple Icons](https://simpleicons.org) 15.22.0, CC0,
/// `assets/mark.svg`) and its colours.
pub const IDENTITY: gargouille_model::SourceIdentity = gargouille_model::SourceIdentity {
    id: "github",
    name: "GitHub",
    mark: include_bytes!("../assets/mark.svg"),
    color_light: 0x18_17_17,
    color_dark: 0xF0_F6_FC,
};

/// The GitHub source kind.
#[derive(Debug, Clone, Copy, Default)]
pub struct GitHub;

impl SourceKind for GitHub {
    fn id(&self) -> &'static str {
        KIND
    }

    fn identity(&self) -> gargouille_model::SourceIdentity {
        IDENTITY
    }

    fn find_references(
        &self,
        text: &str,
        context: &gargouille_source::ReferenceContext,
    ) -> Vec<gargouille_source::Found> {
        references::find(self, text, context)
    }

    fn feed_kinds(&self) -> &'static [FeedKind] {
        &[
            FeedKind {
                id: notifications::FEED,
                label: "Notifications",
            },
            FeedKind {
                id: projects::FEED,
                label: "A project's board",
            },
        ]
    }

    fn connect(&self, connection: &ConnectionConfig, secrets: &dyn Secrets) -> Result<Arc<dyn Connector>> {
        let host = host(&connection.url).ok_or_else(|| {
            Error::Other(format!(
                "not an https:// GitHub URL: {:?} (tokens are only sent over HTTPS)",
                connection.url
            ))
        })?;
        let base = api_base(&host);
        let token = |usage| match connection.auth {
            Auth::None => Ok(None),
            Auth::Token => secrets
                .token(&connection.id, usage)
                .map(|token| Some(Authorization::Bearer(token)))
                .ok_or_else(|| Error::Unauthorized(format!("no token stored for {:?}", connection.id))),
        };
        let read = Http::new(&base, token(TokenUse::Read)?)?;
        let write = Http::new(&base, token(TokenUse::Write)?)?;
        Ok(Arc::new(GitHubConnector::new(
            &connection.id,
            &host,
            Arc::new(read),
            Arc::new(write),
        )))
    }

    fn feed_options(&self, feed: &str) -> &'static [&'static str] {
        match feed {
            notifications::FEED => &["days"],
            projects::FEED => &["owner", "number", "status_field"],
            _ => &[],
        }
    }

    fn parse_link(&self, text: &str) -> Option<ItemKey> {
        // https://<host>/<owner>/<repo>/pull/<n>, …/issues/<n>, with anything after the number.
        // Only hosts that are GitHub whatever the configuration: github.com and GitHub Enterprise
        // Cloud (`*.ghe.com`). A GitLab or Gitea link has the same shape and is not ours.
        let rest = text.trim().strip_prefix("https://")?;
        let mut parts = rest.split(['/', '#', '?']);
        let (host, owner, repo, kind, number) = (
            parts.next()?,
            parts.next()?,
            parts.next()?,
            parts.next()?,
            parts.next()?,
        );
        let host = host.to_ascii_lowercase();
        if !is_github_host(&host) || owner.is_empty() || repo.is_empty() {
            return None;
        }
        let host = host.as_str();
        let number = number.parse().ok()?;
        let path = format!("{owner}/{repo}");
        match kind {
            "pull" => Some(ItemKey::change(KIND, host, &path, number)),
            "issues" => Some(ItemKey::issue(KIND, host, &path, number)),
            _ => None,
        }
    }
}

/// One GitHub connection: github.com or an Enterprise server.
pub struct GitHubConnector {
    connection: String,
    host: String,
    read: Arc<dyn Transport>,
    write: Arc<dyn Transport>,
}

impl std::fmt::Debug for GitHubConnector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GitHubConnector")
            .field("connection", &self.connection)
            .field("host", &self.host)
            .finish_non_exhaustive()
    }
}

impl GitHubConnector {
    /// A connector for `connection` on `host` (`github.com`), reading through `read` and writing
    /// through `write`.
    #[must_use]
    pub fn new(connection: &str, host: &str, read: Arc<dyn Transport>, write: Arc<dyn Transport>) -> Self {
        Self {
            connection: connection.to_owned(),
            host: host.to_owned(),
            read,
            write,
        }
    }

    /// Where GraphQL is: next to REST on github.com and Enterprise Cloud, at `/api/graphql` on
    /// an Enterprise Server (same origin as REST, so credentials go nowhere else).
    fn graphql(&self) -> String {
        if is_github_host(&self.host) {
            "/graphql".to_owned()
        } else {
            format!("https://{}/api/graphql", self.host)
        }
    }
}

impl Connector for GitHubConnector {
    fn account(&self) -> BoxFuture<'_, Result<Account>> {
        Box::pin(async move {
            let response = self.read.send(Request::get("/user")).await?;
            let user: api::User = response.json()?;
            let listed = scopes(&response);
            // Writes use the write token (the read one when there is no other): check that one.
            let written = self.write.send(Request::get("/user")).await?;
            let can_write = match written.header("x-oauth-scopes") {
                // A classic token lists its scopes, possibly none.
                Some(_) => scopes(&written)
                    .iter()
                    .any(|scope| scope == "repo" || scope == "public_repo"),
                // A fine-grained token does not say; it can do what it was given.
                None => true,
            };
            Ok(Account {
                login: user.login,
                scopes: listed,
                can_write,
            })
        })
    }

    fn poll<'a>(&'a self, feed: &'a FeedConfig, state: &'a FeedState) -> BoxFuture<'a, Result<Poll>> {
        Box::pin(async move {
            match feed.kind.as_str() {
                notifications::FEED => notifications::poll(self, feed, state).await,
                projects::FEED => projects::poll(self, feed, state).await,
                other => Err(Error::Other(format!("GitHub has no {other:?} feed"))),
            }
        })
    }

    fn details<'a>(
        &'a self,
        key: &'a ItemKey,
        _cached: Option<&'a Validator>,
    ) -> BoxFuture<'a, Result<Fetched<Vec<Section>>>> {
        Box::pin(async move {
            let sections = match key.item() {
                ItemRef::Change(number) => details::pull_request(self.read.as_ref(), key.path(), *number).await?,
                ItemRef::Issue(number) => details::issue(self.read.as_ref(), key.path(), *number).await?,
                ItemRef::Ticket(_) => return Err(Error::Unsupported),
            };
            Ok(Fetched::Fresh {
                value: sections,
                validator: None,
            })
        })
    }

    fn live(&self, _key: &ItemKey, sections: &[Section]) -> Option<LiveSpec> {
        let running = sections.iter().any(|section| {
            matches!(section, Section::Checks(checks) if checks.iter().any(|check| check.status != CheckStatus::Completed))
        });
        running.then_some(LiveSpec { every: LIVE_EVERY })
    }

    fn actions(&self, _item: &Item, _sections: &[Section]) -> Vec<Action> {
        vec![Action::MarkDone]
    }

    fn perform<'a>(&'a self, target: &'a Target, action: &'a Action) -> BoxFuture<'a, Result<Receipt>> {
        Box::pin(async move {
            match action {
                Action::MarkDone => {
                    // Done on GitHub is a notification's: without a thread there is none.
                    let thread = target.thread.as_deref().ok_or(Error::NotFound)?;
                    let response = self
                        .write
                        .send(Request::new(Method::Delete, format!("/notifications/threads/{thread}")))
                        .await?;
                    Ok(Receipt {
                        quota: response.quota(),
                        ..Receipt::default()
                    })
                }
                _ => Err(Error::Unsupported),
            }
        })
    }
}

/// The host of an `https://` connection URL, in lower case: `https://GitHub.com` gives
/// `github.com`.
fn host(url: &str) -> Option<String> {
    let rest = url.trim().strip_prefix("https://")?;
    let host = rest.split('/').next()?.to_ascii_lowercase();
    (!host.is_empty()).then_some(host)
}

/// Whether `host` is GitHub whatever the configuration: github.com, or GitHub Enterprise Cloud.
fn is_github_host(host: &str) -> bool {
    host == "github.com" || host.ends_with(".ghe.com")
}

/// The REST API of a host: `api.github.com`, `api.<tenant>.ghe.com` for Enterprise Cloud with
/// data residency, `/api/v3` on an Enterprise Server.
fn api_base(host: &str) -> String {
    if host == "github.com" || host.ends_with(".ghe.com") {
        format!("https://api.{host}")
    } else {
        format!("https://{host}/api/v3")
    }
}

/// The scopes a classic token lists (none for a fine-grained token).
fn scopes(response: &gargouille_source::http::Response) -> Vec<String> {
    response
        .header("x-oauth-scopes")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|scope| !scope.is_empty())
        .map(str::to_owned)
        .collect()
}
