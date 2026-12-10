//! Whether an item needs the user: deterministic rules, before any model. The user's own verdict
//! always wins; a brief (later) refines what the rules leave open.
//!
//! The feed's reason decides first; an item's reviews, when they were read since it last changed,
//! correct it (#301): a review asked of the user (directly or through a team of theirs) needs
//! them; a review request they answered (or that was withdrawn) no longer does; their own change,
//! pushed past a review asking for changes, waits on its reviewers; their approval of someone
//! else's change, made out of date by a push, needs them again until they approve again (or mark
//! it done, or move it).

use gargouille_model::{Care, ItemState, Reason, ReviewState, Reviews};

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
    /// The user opened it: a feed says so, or its author is the connection's account.
    pub by_me: bool,
    /// What its reviews say, when they were read since it last changed; `None` otherwise: the
    /// feed's reason alone decides.
    pub reviews: Option<ReviewFacts>,
}

/// What an item's reviews say of the user.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools, reason = "independent facts, each one a rule reads")]
pub struct ReviewFacts {
    /// A review is asked of the user, directly, through a team of theirs or as an approver of a
    /// rule not met, and not given yet.
    pub pending_on_me: bool,
    /// Another reviewer asks for changes on the head commit: the author's move.
    pub changes_requested: bool,
    /// Another reviewer's review was made out of date by a push or asked again: a review that
    /// asked for changes, pushed past, or a reviewer asked again.
    pub pushed_past: bool,
    /// The user approved, and a push since made their approval out of date.
    pub approval_reset: bool,
}

impl ReviewFacts {
    /// What `reviews` (each reviewer's latest, [`gargouille_model::Section::Reviews`]) say.
    #[must_use]
    pub fn of(reviews: &Reviews) -> Self {
        let pending_on_me = reviews.pending_on_me();
        let reviews = reviews.reviewers.as_slice();
        let others = || reviews.iter().filter(|review| !review.mine);
        Self {
            pending_on_me,
            changes_requested: others().any(|review| review.state == ReviewState::ChangesRequested && !review.outdated),
            pushed_past: others().any(|review| {
                review.outdated && matches!(review.state, ReviewState::ChangesRequested | ReviewState::Requested)
            }),
            approval_reset: reviews
                .iter()
                .any(|review| review.mine && review.state == ReviewState::Approved && review.outdated),
        }
    }
}

/// Why the rules gave an item its care, when its reviews decided rather than its feed's reason;
/// shown in place of the reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Why {
    /// A review is asked of the user, directly or through a team of theirs.
    ReviewRequested,
    /// The review once asked of the user was given, or the request withdrawn.
    ReviewNoLongerPending,
    /// The user's change was pushed past the reviews asking for changes: the reviewers' move.
    WaitingOnReviewers,
    /// The user approved someone else's change; a push since made their approval out of date.
    ApprovalReset,
}

impl Why {
    /// Its name, as the reasons have theirs ([`Reason::as_str`]): `review_requested` is the
    /// reason's own.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReviewRequested => "review_requested",
            Self::ReviewNoLongerPending => "review_no_longer_pending",
            Self::WaitingOnReviewers => "waiting_on_reviewers",
            Self::ApprovalReset => "approval_reset",
        }
    }
}

/// The care the rules give an item, and why when its reviews decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Attention {
    /// Whether it needs the user.
    pub care: Care,
    /// Why, when not its feed's reason.
    pub why: Option<Why>,
}

/// The care the rules give an item.
#[must_use]
pub fn care(facts: Facts) -> Care {
    attention(facts).care
}

/// The care the rules give an item, and why when its reviews decided.
#[must_use]
pub fn attention(facts: Facts) -> Attention {
    let by_reason = |facts| Attention {
        care: by_reason(facts),
        why: None,
    };
    let open = matches!(facts.state, ItemState::Open | ItemState::Draft | ItemState::Unknown);
    let Some(reviews) = facts.reviews.filter(|_| open) else {
        return by_reason(facts);
    };
    let decided = |care, why| Attention {
        care: facts.user_care.unwrap_or(care),
        why: Some(why),
    };
    // The author is never asked to review their own change (their team or an approval rule they
    // may approve under can be).
    if reviews.pending_on_me && !facts.by_me {
        // As direct as a review request a feed reports: a bot's change asks it too.
        return decided(Care::NeedsMe, Why::ReviewRequested);
    }
    // What the user approved is no longer what would be merged: theirs to look at again (and to
    // be briefed). Approving again, marking it done or moving it ends it.
    if reviews.approval_reset && !facts.by_me {
        return decided(Care::NeedsMe, Why::ApprovalReset);
    }
    // Failing checks and security alerts are the author's move, whoever reviews.
    let reviewers_move = !matches!(facts.reason, Some(Reason::CiFailed | Reason::SecurityAlert));
    if facts.by_me && reviews.pushed_past && !reviews.changes_requested && reviewers_move {
        return decided(Care::Later, Why::WaitingOnReviewers);
    }
    if facts.reason == Some(Reason::ReviewRequested) {
        // Answered, or withdrawn: what is left of it can wait, unless a bot asked (noise now).
        let care = if facts.author_is_bot {
            Care::Dismissed
        } else {
            Care::Later
        };
        return decided(care, Why::ReviewNoLongerPending);
    }
    by_reason(facts)
}

/// The care the feed's reason gives.
fn by_reason(facts: Facts) -> Care {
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
    use gargouille_model::{ApprovalRule, ApprovalRuleKind, Review};

    use super::*;

    fn facts(reason: Reason) -> Facts {
        Facts {
            reason: Some(reason),
            state: ItemState::Open,
            author_is_bot: false,
            user_care: None,
            by_me: false,
            reviews: None,
        }
    }

    /// `reason`, with reviews read since the item last changed.
    fn reviewed(reason: Reason, reviews: ReviewFacts) -> Facts {
        Facts {
            reviews: Some(reviews),
            ..facts(reason)
        }
    }

    const PENDING_ON_ME: ReviewFacts = ReviewFacts {
        pending_on_me: true,
        changes_requested: false,
        pushed_past: false,
        approval_reset: false,
    };

    const NOT_PENDING: ReviewFacts = ReviewFacts {
        pending_on_me: false,
        changes_requested: false,
        pushed_past: false,
        approval_reset: false,
    };

    const PUSHED_PAST_CHANGES: ReviewFacts = ReviewFacts {
        pending_on_me: false,
        changes_requested: false,
        pushed_past: true,
        approval_reset: false,
    };

    fn review(reviewer: &str, state: ReviewState, mine: bool, outdated: bool) -> Review {
        Review {
            reviewer: reviewer.into(),
            state,
            body: None,
            at: None,
            mine,
            outdated,
            avatar: None,
        }
    }

    fn reviews<const N: usize>(people: [Review; N]) -> Reviews {
        Vec::from(people).into()
    }

    #[test]
    fn an_approval_rule_i_may_approve_for_is_pending_on_me_until_met() {
        let rule = |met| ApprovalRule {
            kind: ApprovalRuleKind::AnyApprover,
            required: 1,
            approved: u32::from(met),
            met,
            asked_of_me: true,
        };
        let waiting = Reviews {
            reviewers: Vec::new(),
            rules: vec![rule(false)],
        };
        assert!(ReviewFacts::of(&waiting).pending_on_me);
        let met = Reviews {
            reviewers: Vec::new(),
            rules: vec![rule(true)],
        };
        assert!(!ReviewFacts::of(&met).pending_on_me);
    }

    #[test]
    fn reviews_say_what_is_asked_of_me_and_what_i_pushed_past() {
        assert_eq!(ReviewFacts::of(&Reviews::default()), NOT_PENDING);
        let asked = ReviewFacts::of(&reviews([
            review("alice", ReviewState::Approved, false, false),
            review("@core", ReviewState::Requested, true, false),
        ]));
        assert!(asked.pending_on_me, "asked of a team of mine");
        let given = ReviewFacts::of(&reviews([
            review("me", ReviewState::Approved, true, false),
            review("@other", ReviewState::Requested, false, false),
        ]));
        assert!(!given.pending_on_me, "given, and asked of a team not mine");

        let pushed = ReviewFacts::of(&reviews([
            review("bob", ReviewState::ChangesRequested, false, true),
            review("alice", ReviewState::Approved, false, true),
        ]));
        assert_eq!((pushed.changes_requested, pushed.pushed_past), (false, true));
        let asked_again = ReviewFacts::of(&reviews([review("bob", ReviewState::Requested, false, true)]));
        assert!(asked_again.pushed_past, "a reviewer asked again after their review");
        let still = ReviewFacts::of(&reviews([
            review("bob", ReviewState::ChangesRequested, false, true),
            review("carol", ReviewState::ChangesRequested, false, false),
        ]));
        assert!(still.changes_requested, "carol asks for changes on the head");
        let approved_only = ReviewFacts::of(&reviews([review("alice", ReviewState::Approved, false, true)]));
        assert!(!approved_only.pushed_past, "nothing asked changes");
        assert!(!approved_only.approval_reset, "alice's approval, not mine");

        let reset = ReviewFacts::of(&reviews([review("me", ReviewState::Approved, true, true)]));
        assert!(reset.approval_reset, "my approval, pushed past");
        let again = ReviewFacts::of(&reviews([review("me", ReviewState::Approved, true, false)]));
        assert!(!again.approval_reset, "approved again on the head");
    }

    #[test]
    fn my_approval_pushed_past_needs_me_until_i_approve_again() {
        let reset = ReviewFacts {
            approval_reset: true,
            ..NOT_PENDING
        };
        let needs_me = Attention {
            care: Care::NeedsMe,
            why: Some(Why::ApprovalReset),
        };
        // Whatever the feed says: the review request it came with was answered.
        for reason in [Reason::ReviewRequested, Reason::Subscribed, Reason::Comment] {
            assert_eq!(attention(reviewed(reason, reset)), needs_me, "{reason:?}");
        }
        // Approved again: no longer pending.
        assert_eq!(
            attention(reviewed(Reason::ReviewRequested, NOT_PENDING)).why,
            Some(Why::ReviewNoLongerPending)
        );
        // Asked again outright: the request says it.
        let asked = ReviewFacts {
            pending_on_me: true,
            ..reset
        };
        assert_eq!(
            attention(reviewed(Reason::ReviewRequested, asked)).why,
            Some(Why::ReviewRequested)
        );
        // My verdict wins; a finished change needs nothing; my own change is never mine to approve.
        let moved = Facts {
            user_care: Some(Care::Later),
            ..reviewed(Reason::ReviewRequested, reset)
        };
        assert_eq!(care(moved), Care::Later);
        let merged = Facts {
            state: ItemState::Merged,
            ..reviewed(Reason::ReviewRequested, reset)
        };
        assert_eq!(care(merged), Care::Dismissed);
        let mine = Facts {
            by_me: true,
            ..reviewed(Reason::Author, reset)
        };
        assert_eq!(attention(mine).why, None);
    }

    #[test]
    fn a_review_asked_of_me_or_my_team_needs_me_whatever_the_feed_says() {
        for reason in [Reason::Subscribed, Reason::TeamMention, Reason::ReviewRequested] {
            assert_eq!(
                attention(reviewed(reason, PENDING_ON_ME)),
                Attention {
                    care: Care::NeedsMe,
                    why: Some(Why::ReviewRequested),
                },
                "{reason:?}"
            );
        }
        let bot = Facts {
            author_is_bot: true,
            ..reviewed(Reason::Subscribed, PENDING_ON_ME)
        };
        assert_eq!(care(bot), Care::NeedsMe, "a bot's change asks me directly");
    }

    #[test]
    fn i_am_never_pending_on_my_own_change() {
        // My team, or an approval rule I may approve under, asked on my own change.
        let mine = |reviews| Facts {
            by_me: true,
            ..reviewed(Reason::Author, reviews)
        };
        assert_eq!(
            attention(mine(PENDING_ON_ME)),
            Attention {
                care: Care::Later,
                why: None,
            }
        );
        let pushed = ReviewFacts {
            pending_on_me: true,
            ..PUSHED_PAST_CHANGES
        };
        assert_eq!(attention(mine(pushed)).why, Some(Why::WaitingOnReviewers));
    }

    #[test]
    fn a_review_request_i_answered_is_no_longer_pending() {
        assert_eq!(
            attention(reviewed(Reason::ReviewRequested, NOT_PENDING)),
            Attention {
                care: Care::Later,
                why: Some(Why::ReviewNoLongerPending),
            }
        );
        assert_eq!(
            attention(facts(Reason::ReviewRequested)),
            Attention {
                care: Care::NeedsMe,
                why: None,
            },
            "reviews not read since it changed: the reason decides"
        );
        assert_eq!(
            attention(reviewed(Reason::Mention, NOT_PENDING)),
            Attention {
                care: Care::NeedsMe,
                why: None,
            },
            "a mention still needs me"
        );
        let bot = Facts {
            author_is_bot: true,
            ..reviewed(Reason::ReviewRequested, NOT_PENDING)
        };
        assert_eq!(
            care(bot),
            Care::Dismissed,
            "a bot's change no longer asking me is noise"
        );
    }

    #[test]
    fn my_change_pushed_past_a_request_for_changes_waits_on_its_reviewers() {
        let mine = |reason, reviews| Facts {
            by_me: true,
            ..reviewed(reason, reviews)
        };
        let waiting = Attention {
            care: Care::Later,
            why: Some(Why::WaitingOnReviewers),
        };
        assert_eq!(attention(mine(Reason::Mention, PUSHED_PAST_CHANGES)), waiting);
        assert_eq!(attention(mine(Reason::Author, PUSHED_PAST_CHANGES)), waiting);

        // A reviewer answered on the head commit: the other rules again.
        let answered = ReviewFacts {
            changes_requested: true,
            ..PUSHED_PAST_CHANGES
        };
        assert_eq!(
            attention(mine(Reason::Mention, answered)),
            Attention {
                care: Care::NeedsMe,
                why: None,
            }
        );
        assert_eq!(
            attention(mine(Reason::Mention, NOT_PENDING)),
            Attention {
                care: Care::NeedsMe,
                why: None,
            },
            "nothing pushed past"
        );
        // Someone else's change: not mine to wait on.
        assert_eq!(care(reviewed(Reason::Mention, PUSHED_PAST_CHANGES)), Care::NeedsMe);
        // Failing checks are the author's move, whoever reviews.
        assert_eq!(care(mine(Reason::CiFailed, PUSHED_PAST_CHANGES)), Care::NeedsMe);
    }

    #[test]
    fn a_finished_change_and_my_verdict_win_over_reviews() {
        let merged = Facts {
            state: ItemState::Merged,
            ..reviewed(Reason::ReviewRequested, PENDING_ON_ME)
        };
        assert_eq!(attention(merged).care, Care::Dismissed);
        let corrected = Facts {
            user_care: Some(Care::Later),
            ..reviewed(Reason::Subscribed, PENDING_ON_ME)
        };
        assert_eq!(care(corrected), Care::Later);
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
