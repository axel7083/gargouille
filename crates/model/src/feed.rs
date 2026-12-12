use serde::{Deserialize, Serialize};

use crate::Item;

/// An item as one feed returned it: notifications carry a reason per thread, boards a status.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeedEntry {
    /// The item.
    pub item: Item,
    /// The source's own id for this entry (notification thread, todo): marking done uses it.
    pub thread: Option<String>,
    /// Why the item is in the feed.
    pub reason: Option<Reason>,
    /// Whether the source considers it unread.
    pub unread: bool,
    /// Its position, when the feed has an order (boards).
    pub position: Option<u32>,
    /// Its board column, when the feed is a board.
    pub board_status: Option<String>,
    /// That column's colour.
    pub board_color: Option<String>,
    /// The source did not read the item again because the stored one is current: the store keeps
    /// its copy, and `item` only stands in when nothing is stored.
    #[serde(default)]
    pub keep_stored_item: bool,
}

/// Why an item reached the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// A review was requested from the user.
    ReviewRequested,
    /// The user was mentioned.
    Mention,
    /// A team of the user's was mentioned.
    TeamMention,
    /// The user was assigned.
    Assigned,
    /// The user wrote it.
    Author,
    /// The user commented on it.
    Comment,
    /// The user changed its state.
    StateChange,
    /// Its CI failed.
    CiFailed,
    /// A security alert.
    SecurityAlert,
    /// The user's approval is required.
    ApprovalRequired,
    /// It cannot be merged.
    Unmergeable,
    /// The user subscribed.
    Subscribed,
    /// The user watches its container.
    Watching,
    /// Anything else.
    Other,
}

impl Reason {
    /// Every reason, in the order they are declared.
    pub const ALL: [Self; 14] = [
        Self::ReviewRequested,
        Self::Mention,
        Self::TeamMention,
        Self::Assigned,
        Self::Author,
        Self::Comment,
        Self::StateChange,
        Self::CiFailed,
        Self::SecurityAlert,
        Self::ApprovalRequired,
        Self::Unmergeable,
        Self::Subscribed,
        Self::Watching,
        Self::Other,
    ];

    /// The name the store and the CLI use.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReviewRequested => "review_requested",
            Self::Mention => "mention",
            Self::TeamMention => "team_mention",
            Self::Assigned => "assigned",
            Self::Author => "author",
            Self::Comment => "comment",
            Self::StateChange => "state_change",
            Self::CiFailed => "ci_failed",
            Self::SecurityAlert => "security_alert",
            Self::ApprovalRequired => "approval_required",
            Self::Unmergeable => "unmergeable",
            Self::Subscribed => "subscribed",
            Self::Watching => "watching",
            Self::Other => "other",
        }
    }
}

impl std::str::FromStr for Reason {
    type Err = serde_json::Error;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        serde_json::from_value(serde_json::Value::String(text.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reason_names_parse_back() {
        for reason in Reason::ALL {
            assert_eq!(serde_json::to_value(reason).unwrap(), reason.as_str());
            assert_eq!(reason.as_str().parse::<Reason>().unwrap(), reason);
        }
        let names: std::collections::HashSet<_> = Reason::ALL.into_iter().map(Reason::as_str).collect();
        assert_eq!(names.len(), Reason::ALL.len(), "each reason once");
    }
}
