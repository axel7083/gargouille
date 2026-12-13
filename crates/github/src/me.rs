//! Who the user is on a connection, and the teams they are in: asked once, kept while it is
//! connected (a review asked of a team is asked of its members, #301).

use std::sync::Arc;

use gargouille_source::http::{Request, Transport};
use gargouille_source::{Error, Result};

use crate::api;

/// Teams listed at most: 1 000.
const MAX_PAGES: usize = 10;

/// The user, as one connection's read token is.
#[derive(Debug)]
pub(crate) struct Me {
    /// Their login.
    pub login: String,
    /// The teams they are in, as (organisation, slug) in lower case; `None` when the token may
    /// not list them (a classic token without `read:org`).
    pub teams: Option<Vec<(String, String)>>,
}

impl Me {
    /// Whether `login` is the user's.
    pub(crate) fn is(&self, login: &str) -> bool {
        self.login.eq_ignore_ascii_case(login)
    }

    /// Whether team `slug` of `owner` is known to be the user's: one of theirs, their teams known.
    pub(crate) fn in_team(&self, owner: &str, slug: &str) -> bool {
        self.teams.is_some() && self.may_be_in(owner, slug)
    }

    /// Whether team `slug` of `owner` may be the user's: one of theirs, or any when their teams
    /// are not known.
    pub(crate) fn may_be_in(&self, owner: &str, slug: &str) -> bool {
        self.teams.as_ref().is_none_or(|teams| {
            teams
                .iter()
                .any(|(organisation, team)| organisation.eq_ignore_ascii_case(owner) && team.eq_ignore_ascii_case(slug))
        })
    }
}

/// Who the user is, asked on first use.
#[derive(Debug, Default)]
pub(crate) struct Whoami {
    known: futures::lock::Mutex<Option<Arc<Me>>>,
}

impl Whoami {
    /// The user, asked through `transport` the first time; a failure is not kept: the next use
    /// asks again.
    pub(crate) async fn get(&self, transport: &dyn Transport) -> Result<Arc<Me>> {
        let mut known = self.known.lock().await;
        if let Some(me) = known.as_ref() {
            return Ok(Arc::clone(me));
        }
        let user: api::User = transport.send(Request::get("/user")).await?.json()?;
        let teams = match teams(transport).await {
            Ok(teams) => Some(teams),
            // The token may not list them: they stay unknown.
            Err(Error::Unauthorized(_) | Error::NotFound) => None,
            Err(error) => return Err(error),
        };
        let me = Arc::new(Me {
            login: user.login,
            teams,
        });
        *known = Some(Arc::clone(&me));
        Ok(me)
    }
}

/// Every team the user is in, following `Link: rel="next"`.
async fn teams(transport: &dyn Transport) -> Result<Vec<(String, String)>> {
    let mut response = transport
        .send(Request::get("/user/teams").query("per_page", "100"))
        .await?;
    let mut all = Vec::new();
    for page in 0..MAX_PAGES {
        if page > 0 {
            let Some(next) = response.next_page() else { break };
            response = transport.send(Request::get(next)).await?;
        }
        let teams: Vec<api::MyTeam> = response.json()?;
        all.extend(teams.into_iter().map(|team| {
            (
                team.organization.login.to_ascii_lowercase(),
                team.slug.to_ascii_lowercase(),
            )
        }));
    }
    Ok(all)
}
