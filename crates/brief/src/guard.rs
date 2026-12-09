//! The guard: what a model answered, made safe to show and to click. It is checked against the
//! schema again (whatever the provider promised), its texts made plain (no control character, no
//! line break in the title) and cut to their length, its group known, and its actions mapped
//! back to the very actions the source offered: an id that is not offered refuses the whole
//! answer, at most [`MAX_ACTIONS`] are kept, and at most one is primary.

use gargouille_llm::{Schema, validate};
use serde_json::Value;

use crate::{Group, Offered, Suggested};

/// The most characters of a brief's title kept.
pub const MAX_TITLE_CHARS: usize = 120;

/// The most characters of a brief's body kept.
pub const MAX_BODY_CHARS: usize = 600;

/// The most characters of why it is here kept.
pub const MAX_WHY_CHARS: usize = 300;

/// The most actions a brief suggests.
pub const MAX_ACTIONS: usize = 3;

/// What the model wrote, once guarded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    /// One line.
    pub title: String,
    /// A sentence or two.
    pub body: String,
    /// Why it is here.
    pub why: String,
    /// Where it puts the item.
    pub group: Group,
    /// What it suggests: actions the source offered.
    pub actions: Vec<Suggested>,
}

/// Why the guard refused an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rejected {
    /// It does not match the schema: where and why.
    Schema(String),
    /// Its title is empty.
    NoTitle,
    /// It suggests an action that is not offered (its id).
    NotOffered(String),
}

impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Schema(why) => write!(f, "the answer does not match the schema: {why}"),
            Self::NoTitle => f.write_str("the answer has no title"),
            Self::NotOffered(id) => write!(f, "the answer suggests {id:?}, which is not offered"),
        }
    }
}

/// `value`, the model's answer to `schema` with `offered` actions, guarded.
///
/// # Errors
///
/// When it does not match the schema, has no title, or suggests an action not offered.
pub fn guard(value: &Value, schema: &Schema, offered: &[Offered]) -> Result<Written, Rejected> {
    validate(schema.schema(), value).map_err(Rejected::Schema)?;
    let text = |name: &str| value.get(name).and_then(Value::as_str).unwrap_or_default();
    let title = plain(text("title"), MAX_TITLE_CHARS);
    if title.is_empty() {
        return Err(Rejected::NoTitle);
    }
    let group = Group::parse(text("group")).ok_or_else(|| Rejected::Schema("$.group: not a group".into()))?;
    let mut actions: Vec<Suggested> = Vec::new();
    let mut taken: Vec<&str> = Vec::new();
    let mut primary_given = false;
    for suggested in value.get("actions").and_then(Value::as_array).into_iter().flatten() {
        let id = suggested.get("id").and_then(Value::as_str).unwrap_or_default();
        if offered.is_empty() && id == "none" {
            continue;
        }
        let offer = offered
            .iter()
            .find(|offer| offer.id == id)
            .ok_or_else(|| Rejected::NotOffered(id.to_owned()))?;
        if taken.contains(&id) || actions.len() == MAX_ACTIONS {
            continue;
        }
        taken.push(id);
        let primary = !primary_given && suggested.get("primary").and_then(Value::as_bool) == Some(true);
        primary_given |= primary;
        actions.push(Suggested {
            actions: offer.actions.clone(),
            primary,
        });
    }
    Ok(Written {
        title,
        body: plain(text("body"), MAX_BODY_CHARS),
        why: plain(text("why"), MAX_WHY_CHARS),
        group,
        actions,
    })
}

/// `text` on one line (every run of whitespace or control characters one space, trimmed), cut to
/// `max` characters with an ellipsis.
fn plain(text: &str, max: usize) -> String {
    let words: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect();
    let line = words.join(" ");
    if line.chars().count() <= max {
        return line;
    }
    let mut cut: String = line.chars().take(max.saturating_sub(1)).collect();
    cut.push('…');
    cut
}

#[cfg(test)]
mod tests {
    use gargouille_model::{Action, MergeMethod};
    use serde_json::json;

    use super::*;
    use crate::{offered, schema};

    fn offer() -> Vec<Offered> {
        offered(
            &[
                Action::MarkDone,
                Action::Merge {
                    method: MergeMethod::Squash,
                    head_sha: "abc".into(),
                    message: None,
                    delete_branch: None,
                },
                Action::RerunFailed { run_id: "1".into() },
            ],
            &[],
        )
    }

    fn answer(actions: &Value) -> Value {
        json!({
            "title": "Your approval was reset by a new commit",
            "body": "The commit moves the release tag.",
            "why": "Why it is here: you approved it.",
            "group": "needs_you",
            "actions": actions
        })
    }

    fn guarded(value: &Value) -> Result<Written, Rejected> {
        let offer = offer();
        guard(value, &schema(&offer), &offer)
    }

    #[test]
    fn a_good_answer_maps_its_ids_to_the_offered_actions() {
        let written = guarded(&answer(&json!([
            {"id": "rerun_failed", "primary": false},
            {"id": "merge_squash", "primary": true}
        ])))
        .unwrap();
        assert_eq!(written.title, "Your approval was reset by a new commit");
        assert_eq!(written.group, Group::NeedsYou);
        assert_eq!(
            written.actions,
            [
                Suggested {
                    actions: vec![Action::RerunFailed { run_id: "1".into() }],
                    primary: false
                },
                Suggested {
                    actions: vec![Action::Merge {
                        method: MergeMethod::Squash,
                        head_sha: "abc".into(),
                        message: None,
                        delete_branch: None,
                    }],
                    primary: true
                },
            ]
        );
    }

    #[test]
    fn an_answer_off_the_schema_is_refused() {
        let missing = json!({"title": "t", "body": "b", "why": "w", "actions": []});
        assert_eq!(guarded(&missing), Err(Rejected::Schema("$: `group` is missing".into())));
        let unknown = answer(&json!([{"id": "merge_merge", "primary": true}]));
        assert!(matches!(guarded(&unknown), Err(Rejected::Schema(_))), "not in the enum");
    }

    #[test]
    fn an_id_not_offered_is_refused_even_past_a_lax_schema() {
        let offer = offer();
        // A schema that lets any id through: the guard still knows what is offered.
        let lax = gargouille_llm::Schema::new("lax", json!({"type": "object"})).unwrap();
        let answer = answer(&json!([{"id": "delete_branch", "primary": true}]));
        assert_eq!(
            guard(&answer, &lax, &offer),
            Err(Rejected::NotOffered("delete_branch".into()))
        );
    }

    #[test]
    fn texts_are_made_plain_and_cut_and_an_empty_title_is_refused() {
        let mut long = answer(&json!([]));
        long["title"] = json!(format!("  Line one\nline\ttwo{}  ", "x".repeat(200)));
        long["body"] = json!("a\u{7}b\n\nc".to_owned() + &"y".repeat(1000));
        let written = guarded(&long).unwrap();
        assert!(written.title.starts_with("Line one line two"), "{}", written.title);
        assert_eq!(written.title.chars().count(), MAX_TITLE_CHARS);
        assert!(written.title.ends_with('…'));
        assert!(written.body.starts_with("a b c"), "{}", written.body);
        assert_eq!(written.body.chars().count(), MAX_BODY_CHARS);
        let mut blank = answer(&json!([]));
        blank["title"] = json!(" \n ");
        assert_eq!(guarded(&blank), Err(Rejected::NoTitle));
    }

    #[test]
    fn at_most_three_actions_once_each_and_one_primary() {
        let written = guarded(&answer(&json!([
            {"id": "merge_squash", "primary": true},
            {"id": "merge_squash", "primary": true},
            {"id": "rerun_failed", "primary": true},
            {"id": "mark_done", "primary": false},
        ])))
        .unwrap();
        let primaries: Vec<bool> = written.actions.iter().map(|action| action.primary).collect();
        assert_eq!(primaries, [true, false, false]);
        let many = guarded(&answer(&json!([
            {"id": "merge_squash", "primary": false},
            {"id": "rerun_failed", "primary": false},
            {"id": "mark_done", "primary": false},
        ])));
        assert_eq!(many.unwrap().actions.len(), MAX_ACTIONS);
    }

    #[test]
    fn with_nothing_offered_the_placeholder_id_is_dropped() {
        let schema = schema(&[]);
        let written = guard(&answer(&json!([{"id": "none", "primary": true}])), &schema, &[]).unwrap();
        assert_eq!(written.actions, []);
    }
}
