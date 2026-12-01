//! GitHub and GitHub Enterprise as a source kind: the notifications feed, pull request and issue
//! details as sections, and marking a notification done.
//!
//! Everything goes through the REST API with the shared HTTP client of `gargouille-source`, so
//! conditional requests, rate limits and errors behave like every other kind.

mod api;
mod details;
mod notifications;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures::future::BoxFuture;
use gargouille_model::{Action, CheckStatus, Item, ItemKey, ItemRef, Section};
use gargouille_source::http::{Authorization, Http, Method, Request, Transport};
use gargouille_source::{
    Account, Auth, ConnectionConfig, Connector, Error, FeedConfig, FeedKind, FeedState, Fetched, LiveSpec, Poll,
    Receipt, Result, Secrets, SourceKind, TokenUse, Validator,
};

/// The kind's id, in `sources.toml` and in item keys.
pub const KIND: &str = "github";

/// How often running checks are re-read while a panel shows them.
const LIVE_EVERY: Duration = Duration::from_secs(10);

/// The GitHub source kind.
#[derive(Debug, Clone, Copy, Default)]
pub struct GitHub;

impl SourceKind for GitHub {
    fn id(&self) -> &'static str {
        KIND
    }

    fn feed_kinds(&self) -> &'static [FeedKind] {
        &[FeedKind {
            id: notifications::FEED,
            label: "Notifications",
        }]
    }

    fn connect(&self, connection: &ConnectionConfig, secrets: &dyn Secrets) -> Result<Arc<dyn Connector>> {
        let host =
            host(&connection.url).ok_or_else(|| Error::Other(format!("not a GitHub URL: {:?}", connection.url)))?;
        let base = api_base(&connection.url, host);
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
            host,
            Arc::new(read),
            Arc::new(write),
        )))
    }

    fn parse_link(&self, text: &str) -> Option<ItemKey> {
        // https://<host>/<owner>/<repo>/pull/<n>, …/issues/<n>, with anything after the number.
        let rest = text.trim().strip_prefix("https://")?;
        let mut parts = rest.split(['/', '#', '?']);
        let (host, owner, repo, kind, number) = (
            parts.next()?,
            parts.next()?,
            parts.next()?,
            parts.next()?,
            parts.next()?,
        );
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
    /// The item each notification thread was last read as, with the thread's `updated_at`: an
    /// unchanged thread is not read again.
    subjects: Mutex<HashMap<String, notifications::Cached>>,
    /// The notification thread of each item, to mark it done.
    threads: Mutex<HashMap<ItemKey, String>>,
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
            subjects: Mutex::default(),
            threads: Mutex::default(),
        }
    }

    fn thread(&self, key: &ItemKey) -> Option<String> {
        self.threads
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(key)
            .cloned()
    }
}

impl Connector for GitHubConnector {
    fn account(&self) -> BoxFuture<'_, Result<Account>> {
        Box::pin(async move {
            let response = self.read.send(Request::get("/user")).await?;
            let user: api::User = response.json()?;
            // Classic tokens list their scopes; fine-grained tokens do not say, so we assume they
            // can do what they were given.
            let scopes: Vec<String> = response
                .header("x-oauth-scopes")
                .unwrap_or_default()
                .split(',')
                .map(str::trim)
                .filter(|scope| !scope.is_empty())
                .map(str::to_owned)
                .collect();
            let can_write = scopes.is_empty() || scopes.iter().any(|scope| scope == "repo" || scope == "public_repo");
            Ok(Account {
                login: user.login,
                scopes,
                can_write,
            })
        })
    }

    fn poll<'a>(&'a self, feed: &'a FeedConfig, state: &'a FeedState) -> BoxFuture<'a, Result<Poll>> {
        Box::pin(async move {
            match feed.kind.as_str() {
                notifications::FEED => notifications::poll(self, feed, state).await,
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

    fn actions(&self, item: &Item, _sections: &[Section]) -> Vec<Action> {
        if self.thread(&item.key).is_some() {
            vec![Action::MarkDone]
        } else {
            Vec::new()
        }
    }

    fn perform<'a>(&'a self, key: &'a ItemKey, action: &'a Action) -> BoxFuture<'a, Result<Receipt>> {
        Box::pin(async move {
            match action {
                Action::MarkDone => {
                    let thread = self.thread(key).ok_or(Error::NotFound)?;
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

/// The host of a connection URL: `https://github.com` gives `github.com`.
fn host(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let host = rest.split('/').next()?;
    (!host.is_empty()).then_some(host)
}

/// The REST API of a connection: `api.github.com` for github.com, `/api/v3` on Enterprise.
fn api_base(url: &str, host: &str) -> String {
    if host == "github.com" {
        "https://api.github.com".to_owned()
    } else {
        let scheme = if url.starts_with("http://") { "http" } else { "https" };
        format!("{scheme}://{host}/api/v3")
    }
}
