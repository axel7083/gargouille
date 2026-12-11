//! What a list's row says of an item besides its title, in words: why it is here, how its checks
//! stand, how many comments it has.

use gargouille_engine::{BriefRule, InboxRow, Why};
use gargouille_model::{ChecksSummary, Reason};
use gargouille_ui::{CheckState, Tone};
use gpui_kit::SharedString;

use crate::text;

/// Every reason a feed gives, each with its word (`reason.<name>`).
#[cfg(test)]
pub(super) const REASONS: [Reason; 14] = [
    Reason::ReviewRequested,
    Reason::Mention,
    Reason::TeamMention,
    Reason::Assigned,
    Reason::Author,
    Reason::Comment,
    Reason::StateChange,
    Reason::CiFailed,
    Reason::SecurityAlert,
    Reason::ApprovalRequired,
    Reason::Unmergeable,
    Reason::Subscribed,
    Reason::Watching,
    Reason::Other,
];

/// Why `row` is here, in a word and its tone: what its brief's rules found, else what its reviews
/// say, else its feeds' strongest reason.
pub(super) fn reason(row: &InboxRow) -> Option<(SharedString, Tone)> {
    if let Some(rule) = row.brief.as_ref().and_then(|brief| brief.rule) {
        return Some((text(&format!("reason.rule.{}", rule.as_str())), rule_tone(rule)));
    }
    let tone = match (row.why, row.reason) {
        (Some(why), _) => why_tone(why),
        (None, Some(reason)) => reason_tone(reason),
        (None, None) => return None,
    };
    Some((text(&format!("reason.{}", row.why_name()?)), tone))
}

/// How what the rules found reads: what is the user's to do stands out.
fn rule_tone(rule: BriefRule) -> Tone {
    match rule {
        BriefRule::ReviewRequested => Tone::Info,
        BriefRule::ApprovalReset | BriefRule::ChangesRequested => Tone::Warning,
        BriefRule::ChecksFailed | BriefRule::Conflicts => Tone::Danger,
        BriefRule::ReadyToMerge => Tone::Success,
        BriefRule::WaitingOnReviewers => Tone::Muted,
    }
}

/// How what an item's reviews say reads.
fn why_tone(why: Why) -> Tone {
    match why {
        Why::ReviewRequested => Tone::Info,
        Why::ApprovalReset => Tone::Warning,
        Why::ReviewNoLongerPending | Why::WaitingOnReviewers => Tone::Muted,
    }
}

/// How a feed's reason reads: asked of the user, informative; something broken, in danger; what
/// the user only follows, quiet.
fn reason_tone(reason: Reason) -> Tone {
    match reason {
        Reason::ReviewRequested | Reason::Mention | Reason::TeamMention => Tone::Info,
        Reason::CiFailed | Reason::SecurityAlert => Tone::Danger,
        Reason::ApprovalRequired | Reason::Unmergeable => Tone::Warning,
        Reason::Assigned
        | Reason::Author
        | Reason::Comment
        | Reason::StateChange
        | Reason::Subscribed
        | Reason::Watching
        | Reason::Other => Tone::Muted,
    }
}

/// How `checks` stand, how many failed (none shown at zero), and in words: failing first, then
/// running, else passing.
pub(super) fn checks(checks: ChecksSummary) -> (CheckState, u32, SharedString) {
    match checks {
        ChecksSummary { failed: 1, .. } => (CheckState::Failure, 1, text("row.checks.failing.one")),
        ChecksSummary { failed, .. } if failed > 1 => (
            CheckState::Failure,
            failed,
            rust_i18n::t!("row.checks.failing.other", count = failed)
                .into_owned()
                .into(),
        ),
        ChecksSummary { running, .. } if running > 0 => (CheckState::Pending, 0, text("row.checks.running")),
        ChecksSummary { .. } => (CheckState::Success, 0, text("row.checks.passing")),
    }
}

/// `count` comments, in words.
pub(super) fn comments(count: u32) -> SharedString {
    if count == 1 {
        text("row.comments.one")
    } else {
        rust_i18n::t!("row.comments.other", count = count).into_owned().into()
    }
}
