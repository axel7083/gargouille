//! What the user does on an item in Gargouille (approves, merges, comments…), told in the sessions
//! about it ([`tell`]): an entry of the transcript of the item's own sessions and of those linking
//! it, in order with what their agents tell; and, with the user's next prompt in such a session, a
//! short note to its agent ([`note`]) of what they did since their last one, so that it knows
//! what changed. The note is read from the transcript (the events after the user's last message):
//! told once, also to a session resumed after a restart, with nothing more to remember.
//!
//! Only what the user did is told: a write an agent made, a follow-up, or one that failed (the
//! user was told where they acted, and the write log keeps it) is not.

use std::fmt::Write as _;
use std::sync::Arc;

use gargouille_model::{ItemEvent, ItemKey, Timestamp, UserAction};

use super::context::cut;
use crate::Shared;

/// The most of a name the source gives (a branch, a status) the note quotes.
const MAX_NAME_BYTES: usize = 100;

/// The most events a note says, the latest: it stays short whatever the user did meanwhile.
const MAX_NOTED: usize = 20;

/// Tells the sessions about `item` (its own, those linking it) that the user did `action`;
/// resolves once it is written. A merge says the branch it went into, when the item's stored
/// details name it. Nothing is told, only logged, when the store cannot be read.
pub(crate) async fn tell(shared: &Arc<Shared>, item: &ItemKey, mut action: UserAction) {
    let (lookup, merged) = (item.clone(), matches!(action, UserAction::Merged { .. }));
    let read = shared
        .store(move |store| {
            store.read(|r| {
                let sessions = r.sessions_told_of(&lookup)?;
                let base = if merged && !sessions.is_empty() {
                    r.details(&lookup)?.and_then(|details| {
                        gargouille_model::change_branches(&details.sections)
                            .1
                            .map(str::to_owned)
                    })
                } else {
                    None
                };
                Ok((sessions, base))
            })
        })
        .await;
    let (sessions, base) = match read {
        Ok(read) => read,
        Err(error) => {
            tracing::warn!(item = %item, "what the user did is not told in its sessions: {error}");
            return;
        }
    };
    if sessions.is_empty() {
        return;
    }
    if let (UserAction::Merged { into }, Some(base)) = (&mut action, base) {
        *into = Some(base);
    }
    let event = ItemEvent {
        item: item.clone(),
        action,
    };
    for session in sessions {
        shared.transcripts.item_event(session, event.clone());
    }
    shared.transcripts.flush().await;
}

/// What the agent is told of `events` (what the user did since their last prompt, each with
/// when), before the user's words; `None` when there are none. The latest [`MAX_NOTED`] only, the
/// others counted. Gargouille's words, but for the names a source gives (a branch, a status):
/// quoted, on one line, bounded.
pub(crate) fn note(shared: &Shared, events: &[(Timestamp, ItemEvent)]) -> Option<String> {
    if events.is_empty() {
        return None;
    }
    let mut note = String::from("What the user did in Gargouille since their last message:");
    let earlier = events.len().saturating_sub(MAX_NOTED);
    if earlier > 0 {
        let _ = write!(note, "\n- {earlier} earlier actions, left out");
    }
    for (at, event) in &events[earlier..] {
        let item = gargouille_source::reference(&shared.kinds, &event.item);
        let did = match &event.action {
            UserAction::Approved => format!("approved {item}"),
            UserAction::RequestedChanges => format!("asked for changes on {item}"),
            UserAction::Reviewed => format!("reviewed {item}"),
            UserAction::Commented => format!("commented on {item}"),
            UserAction::Replied => format!("replied in a review thread of {item}"),
            UserAction::Merged { into: Some(base) } => format!("merged {item} into {}", quoted(base)),
            UserAction::Merged { into: None } => format!("merged {item}"),
            UserAction::ReranChecks => format!("ran checks of {item} again"),
            UserAction::UpdatedBranch => format!("updated the branch of {item} with its base"),
            UserAction::MarkedReady => format!("marked {item} ready for review"),
            UserAction::Closed => format!("closed {item}"),
            UserAction::Moved { to } => format!("moved {item} to {}", quoted(to)),
            UserAction::MarkedDone => format!("marked {item} done"),
        };
        let _ = write!(note, "\n- {}: {did}", note_time(*at));
    }
    Some(note)
}

/// When something happened, as the note says it: "2026-12-12 14:03 UTC".
pub(crate) fn note_time(at: Timestamp) -> String {
    let rfc = at.to_rfc3339();
    match rfc.split_once('T') {
        Some((date, time)) => format!("{date} {} UTC", time.get(..5).unwrap_or(time)),
        None => rfc,
    }
}

/// `name` (a source's), cut to [`MAX_NAME_BYTES`], as a JSON string: quoted, its quotes and line
/// breaks escaped, so it stays on its line.
fn quoted(name: &str) -> String {
    serde_json::Value::from(cut(name, MAX_NAME_BYTES).0).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_from_the_source_stays_quoted_on_its_line_and_bounded() {
        assert_eq!(quoted("main"), "\"main\"");
        assert_eq!(quoted("a\"\n- merged"), "\"a\\\"\\n- merged\"");
        assert!(quoted(&"x".repeat(500)).len() <= MAX_NAME_BYTES + 2);
    }

    #[test]
    fn a_time_is_said_to_the_minute_in_utc() {
        assert_eq!(note_time(Timestamp(1_796_400_180_000)), "2026-12-04 16:03 UTC");
    }
}
