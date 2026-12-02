//! Whether an item needs the user: deterministic rules, before any model. The user's own verdict
//! always wins; a brief (later) refines what the rules leave open.

use gargouille_model::{Care, ItemState, Reason};

/// What the rules look at.
#[derive(Debug, Clone, Copy)]
pub struct Facts {
    /// Why the item reached the user.
    pub reason: Option<Reason>,
    /// The item's state.
    pub state: ItemState,
    /// Whether its author is a bot.
    pub author_is_bot: bool,
    /// The user's own verdict.
    pub user_care: Option<Care>,
}

/// The care the rules give an item.
#[must_use]
pub fn care(facts: Facts) -> Care {
    if let Some(care) = facts.user_care {
        return care;
    }
    let direct = matches!(
        facts.reason,
        Some(Reason::ReviewRequested | Reason::Assigned | Reason::Mention | Reason::ApprovalRequired)
    );
    let finished = matches!(facts.state, ItemState::Merged | ItemState::Closed | ItemState::Done);
    if finished {
        // Nothing left to review, approve or do on a finished item; a mention may still want an
        // answer, later.
        return match facts.reason {
            Some(Reason::Mention | Reason::TeamMention) => Care::Later,
            _ => Care::Dismissed,
        };
    }
    if facts.author_is_bot && !direct {
        return Care::Dismissed;
    }
    match facts.reason {
        Some(
            Reason::ReviewRequested
            | Reason::Assigned
            | Reason::Mention
            | Reason::TeamMention
            | Reason::ApprovalRequired
            | Reason::CiFailed
            | Reason::SecurityAlert,
        ) => Care::NeedsMe,
        // Watching: a feed you set up to follow (a JQL query, a board) lists it.
        Some(Reason::Author | Reason::Comment | Reason::StateChange | Reason::Unmergeable | Reason::Watching) => {
            Care::Later
        }
        Some(Reason::Subscribed | Reason::Other) | None => Care::Dismissed,
    }
}

/// How much a care matters, to merge an item seen through several feeds (the strongest wins).
pub(crate) fn rank(care: Care) -> u8 {
    match care {
        Care::NeedsMe => 2,
        Care::Later => 1,
        Care::Dismissed => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(reason: Reason) -> Facts {
        Facts {
            reason: Some(reason),
            state: ItemState::Open,
            author_is_bot: false,
            user_care: None,
        }
    }

    #[test]
    fn a_review_request_needs_me() {
        assert_eq!(care(facts(Reason::ReviewRequested)), Care::NeedsMe);
    }

    #[test]
    fn my_own_items_can_wait_and_subscriptions_are_noise() {
        assert_eq!(care(facts(Reason::Author)), Care::Later);
        assert_eq!(care(facts(Reason::Subscribed)), Care::Dismissed);
        assert_eq!(
            care(facts(Reason::Watching)),
            Care::Later,
            "a feed you set up to follow"
        );
    }

    #[test]
    fn a_finished_change_needs_nothing_and_a_mention_on_it_can_wait() {
        let merged = |reason| Facts {
            state: ItemState::Merged,
            ..facts(reason)
        };
        assert_eq!(care(merged(Reason::Comment)), Care::Dismissed);
        assert_eq!(care(merged(Reason::ReviewRequested)), Care::Dismissed);
        assert_eq!(care(merged(Reason::Assigned)), Care::Dismissed);
        assert_eq!(care(merged(Reason::ApprovalRequired)), Care::Dismissed);
        assert_eq!(care(merged(Reason::Mention)), Care::Later);
    }

    #[test]
    fn bots_are_dismissed_unless_they_ask_me_directly() {
        let bot = |reason| Facts {
            author_is_bot: true,
            ..facts(reason)
        };
        assert_eq!(care(bot(Reason::CiFailed)), Care::Dismissed);
        assert_eq!(care(bot(Reason::ReviewRequested)), Care::NeedsMe);
    }

    #[test]
    fn the_users_verdict_wins() {
        let corrected = Facts {
            user_care: Some(Care::Later),
            ..facts(Reason::ReviewRequested)
        };
        assert_eq!(care(corrected), Care::Later);
    }
}
