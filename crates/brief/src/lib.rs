//! Gargouille's briefs (#30 §10): what an item that needs the user is about, in a line and a few
//! sentences, why it is the user's business, the actions worth a click, and where in the inbox it
//! belongs. Three steps, each its own module:
//!
//! 1. **The rules** ([`rules()`]): deterministic and free, from what the source said (checks,
//!    reviews, the merge box). They run for every item, with or without a model: without one,
//!    their finding is all there is (a reason on the inbox's row), and no text is written.
//! 2. **The model call** ([`prompt()`], [`schema()`]): the item's text as the source gave it,
//!    every piece the forge's users wrote fenced as untrusted data, the rules' finding, and the
//!    actions its source offers; one JSON value back, matching a schema whose action ids are the
//!    offered ones only. Gargouille's own call to the `brief` role's model, never over ACP (an
//!    agent has tools and the user's credentials, and ACP has no structured output).
//! 3. **The guard** ([`guard()`]): the answer checked against the schema again, its texts made
//!    one plain line or paragraph and cut to their length, its actions mapped back to the very
//!    [`Action`]s the source offered (none it did not), at most [`MAX_ACTIONS`], one primary.
//!
//! What the user then does with a brief is an [`Outcome`]. The crate does no I/O: the engine
//! reads the item, calls the model, stores the brief and its outcomes.

mod guard;
mod prompt;
mod rules;

pub use guard::{MAX_ACTIONS, MAX_BODY_CHARS, MAX_TITLE_CHARS, MAX_WHY_CHARS, Rejected, Written, guard};
pub use prompt::{Offered, fingerprint, offered, prompt, schema};
pub use rules::{Facts, Found, Rule, rules};

use gargouille_model::Action;
use serde::{Deserialize, Serialize};

/// The version of the brief's prompt and schema, stored with each brief: what a brief was written
/// with, for comparing and rolling back.
pub const PROMPT_VERSION: &str = "brief-1";

/// Where a brief puts its item in the inbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    /// The user has something to do.
    NeedsYou,
    /// Nothing for the user to do: it is taken care of, or waits on someone else.
    Handled,
    /// Worth knowing, nothing to do.
    Fyi,
}

impl Group {
    /// Every group, in the inbox's order.
    pub const ALL: [Self; 3] = [Self::NeedsYou, Self::Handled, Self::Fyi];

    /// How the store and the schema write it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NeedsYou => "needs_you",
            Self::Handled => "handled",
            Self::Fyi => "fyi",
        }
    }

    /// The group `name` names.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|group| group.as_str() == name)
    }
}

/// An action a brief suggests: what one click performs, in order (several failed runs rerun
/// together), and whether it is the one it recommends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Suggested {
    /// What a click performs, in order: actions the source offered, as it offered them.
    pub actions: Vec<Action>,
    /// The one it recommends.
    pub primary: bool,
}

/// What the user did with a brief.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Clicked one of its suggested actions (its name: `merge`, `rerun_failed`…).
    Accepted(String),
    /// Changed a suggestion before using it.
    Edited(String),
    /// Let it be: a newer brief replaced it with nothing done.
    Ignored,
    /// Moved the item to another group than the brief's (the group moved to).
    Corrected(String),
    /// 👍.
    Up,
    /// 👎.
    Down,
}

impl Outcome {
    /// How the store writes its kind.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Accepted(_) => "accepted",
            Self::Edited(_) => "edited",
            Self::Ignored => "ignored",
            Self::Corrected(_) => "corrected",
            Self::Up => "up",
            Self::Down => "down",
        }
    }

    /// What it says besides its kind: the action, the group.
    #[must_use]
    pub fn detail(&self) -> Option<&str> {
        match self {
            Self::Accepted(detail) | Self::Edited(detail) | Self::Corrected(detail) => Some(detail),
            Self::Ignored | Self::Up | Self::Down => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_are_named_as_the_store_and_the_schema_write_them() {
        for group in Group::ALL {
            assert_eq!(Group::parse(group.as_str()), Some(group));
            assert_eq!(
                serde_json::to_value(group).unwrap(),
                serde_json::Value::String(group.as_str().into())
            );
        }
        assert_eq!(Group::parse("later"), None);
    }

    #[test]
    fn an_outcome_has_its_kind_and_detail() {
        assert_eq!(Outcome::Accepted("merge".into()).kind(), "accepted");
        assert_eq!(Outcome::Accepted("merge".into()).detail(), Some("merge"));
        assert_eq!(Outcome::Corrected("fyi".into()).detail(), Some("fyi"));
        assert_eq!(Outcome::Down.detail(), None);
    }
}
