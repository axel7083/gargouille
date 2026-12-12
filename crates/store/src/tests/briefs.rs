//! Briefs and their outcomes: each item's latest brief, the earlier ones kept, a model's brief
//! replaced with nothing done recorded as ignored, what the user did recorded and told.

use gargouille_model::{ItemKey, Timestamp};

use super::{TempDir, open};
use crate::{Change, Entity, NewBrief, NewLlmCall, Store, WrittenRow};

fn key(number: u64) -> ItemKey {
    ItemKey::change("fake", "example.com", "acme/widget", number)
}

fn brief(number: u64, fingerprint: &str, written: bool, at: i64) -> NewBrief {
    NewBrief {
        item: key(number),
        version: Timestamp(100),
        fingerprint: fingerprint.into(),
        rule: Some("checks_failed".into()),
        group: Some("needs_you".into()),
        actions: "[]".into(),
        written: written.then(|| WrittenRow {
            title: "Checks failed".into(),
            body: "The lint fails.".into(),
            why: "Why it is here: your change.".into(),
            prompt_version: "brief-1".into(),
            provider: "company".into(),
            model: "claude-haiku-5-5".into(),
        }),
        call: None,
        failure: None,
        rejected: None,
        call_failures: 0,
        at: Timestamp(at),
    }
}

fn put(store: &Store, brief: &NewBrief) -> i64 {
    store.write(|w| w.put_brief(brief)).unwrap().0
}

#[test]
fn the_latest_brief_of_each_item_is_its_brief_and_its_item_is_told() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    put(&store, &brief(1, "a", false, 1));
    let (second, commit) = store.write(|w| w.put_brief(&brief(1, "b", true, 2))).unwrap();
    put(&store, &brief(2, "c", false, 3));
    assert_eq!(
        commit.changes,
        [Change {
            entity: Entity::ItemState,
            key: key(1).to_string(),
            from_seq: None
        }]
    );

    let latest = store.read(|r| r.latest_briefs()).unwrap();
    assert_eq!(latest.len(), 2);
    let one = &latest[&key(1)];
    assert_eq!((one.id, one.fingerprint.as_str()), (second, "b"));
    assert_eq!(one.written.as_ref().unwrap().model, "claude-haiku-5-5");
    assert_eq!(latest[&key(2)].written, None);
    assert_eq!(store.read(|r| r.brief(&key(1))).unwrap().unwrap().id, second);
    assert_eq!(store.read(|r| r.brief(&key(3))).unwrap(), None);
}

#[test]
fn a_written_brief_replaced_with_nothing_done_was_ignored() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let rules = put(&store, &brief(1, "a", false, 1));
    let rated = put(&store, &brief(1, "b", true, 2));
    store
        .write(|w| w.record_outcome(rated, "up", None, Timestamp(3)))
        .unwrap();
    let left = put(&store, &brief(1, "c", true, 4));
    put(&store, &brief(1, "d", true, 5));

    let kinds = |brief| -> Vec<String> {
        store
            .read(|r| r.outcomes(brief))
            .unwrap()
            .into_iter()
            .map(|outcome| outcome.kind)
            .collect()
    };
    assert!(kinds(rules).is_empty(), "the rules wrote nothing to ignore");
    assert_eq!(kinds(rated), ["up"], "rated: not ignored");
    assert_eq!(kinds(left), ["ignored"]);
}

#[test]
fn an_outcome_is_recorded_with_its_detail_and_needs_a_brief() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let id = put(&store, &brief(1, "a", true, 1));
    let ((), commit) = store
        .write(|w| w.record_outcome(id, "accepted", Some("rerun_failed"), Timestamp(2)))
        .unwrap();
    assert_eq!(commit.changes[0].key, key(1).to_string());
    let outcomes = store.read(|r| r.outcomes(id)).unwrap();
    assert_eq!(outcomes[0].detail.as_deref(), Some("rerun_failed"));
    assert_eq!(outcomes[0].at, Timestamp(2));
    assert!(
        store
            .write(|w| w.record_outcome(id + 1, "up", None, Timestamp(3)))
            .is_err()
    );
}

#[test]
fn what_was_wrong_is_kept_with_the_latest_down() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let id = put(&store, &brief(1, "a", true, 1));
    store
        .write(|w| w.record_outcome(id, "down", None, Timestamp(2)))
        .unwrap();
    store.write(|w| w.record_outcome(id, "up", None, Timestamp(3))).unwrap();
    store
        .write(|w| w.record_outcome(id, "down", None, Timestamp(4)))
        .unwrap();
    let ((), commit) = store
        .write(|w| w.explain_down(id, "It missed the failed checks"))
        .unwrap();
    assert_eq!(commit.changes[0].key, key(1).to_string());
    let outcomes: Vec<(String, Option<String>)> = store
        .read(|r| r.outcomes(id))
        .unwrap()
        .into_iter()
        .map(|outcome| (outcome.kind, outcome.detail))
        .collect();
    assert_eq!(
        outcomes,
        [
            ("down".to_owned(), None),
            ("up".to_owned(), None),
            ("down".to_owned(), Some("It missed the failed checks".to_owned())),
        ],
        "the latest 👎 says what was wrong; no outcome is added"
    );
    // Nothing to explain without a 👎: the app sends the answer once its 👎 is written.
    let other = put(&store, &brief(2, "b", true, 1));
    assert!(
        store.write(|w| w.explain_down(other, "Wrong item")).is_err(),
        "no 👎 to explain"
    );
    assert!(store.read(|r| r.outcomes(other)).unwrap().is_empty(), "nothing stored");
    assert!(
        store.write(|w| w.explain_down(other + 1, "x")).is_err(),
        "no such brief"
    );
}

#[test]
fn the_calls_of_a_role_are_counted_since_a_time() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let attempt = |at, role: &str| NewLlmCall {
        at: Timestamp(at),
        role: role.into(),
        provider: "company".into(),
        form: "anthropic".into(),
        model: "m".into(),
        mode: "schema".into(),
        input_tokens: None,
        output_tokens: None,
        duration_ms: 1,
        outcome: "ok".into(),
        error: None,
    };
    for attempts in [
        vec![attempt(10, "brief"), attempt(11, "brief")],
        vec![attempt(20, "brief")],
        vec![attempt(30, "suggestion")],
        vec![attempt(5, "brief")],
    ] {
        store.write(|w| w.record_llm_call(&attempts)).unwrap();
    }
    assert_eq!(store.read(|r| r.llm_calls_since("brief", Timestamp(10))).unwrap(), 2);
}

#[test]
fn pruning_keeps_what_the_user_did_something_with_and_each_items_latest() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let oldest = put(&store, &brief(1, "a", true, 1));
    let rated = put(&store, &brief(1, "b", true, 2));
    store
        .write(|w| w.record_outcome(rated, "down", None, Timestamp(3)))
        .unwrap();
    let accepted = put(&store, &brief(1, "c", true, 4));
    store
        .write(|w| w.record_outcome(accepted, "accepted", Some("merge"), Timestamp(5)))
        .unwrap();
    let ignored = put(&store, &brief(1, "d", true, 6));
    let rules = put(&store, &brief(1, "e", false, 7));
    let before = put(&store, &brief(1, "f", true, 8));
    let latest = put(&store, &brief(1, "g", true, 9));
    let other = put(&store, &brief(2, "h", false, 10));

    let (removed, commit) = store.write(|w| w.prune_briefs(2)).unwrap();
    assert_eq!(removed, 3, "the oldest, the ignored one and the rules' one");
    assert!(commit.changes.is_empty(), "no item's brief changed");
    let ids = |table: &str, column: &str| -> Vec<i64> {
        store
            .read(|r| {
                let mut statement = r
                    .connection
                    .prepare(&format!("SELECT DISTINCT {column} FROM {table} ORDER BY {column}"))?;
                let ids = statement.query_map([], |row| row.get(0))?;
                Ok(ids.collect::<rusqlite::Result<Vec<i64>>>()?)
            })
            .unwrap()
    };
    let kept = ids("briefs", "id");
    assert_eq!(kept, [rated, accepted, before, latest, other]);
    for gone in [oldest, ignored, rules] {
        assert!(!kept.contains(&gone), "brief {gone} pruned");
    }
    // The outcomes of the briefs gone went with them: `before` ignored, the others rated.
    assert_eq!(ids("outcomes", "brief"), [rated, accepted, before]);
    assert_eq!(store.read(|r| r.brief(&key(1))).unwrap().unwrap().id, latest);
    assert_eq!(store.read(|r| r.brief(&key(2))).unwrap().unwrap().id, other);
    // Still there: an outcome can be recorded for a kept brief, not for a pruned one.
    store
        .write(|w| w.record_outcome(rated, "up", None, Timestamp(11)))
        .unwrap();
    assert!(
        store
            .write(|w| w.record_outcome(oldest, "up", None, Timestamp(11)))
            .is_err()
    );
    assert!(
        store
            .write(|w| w.record_outcome(ignored, "up", None, Timestamp(11)))
            .is_err()
    );
    // Again: nothing more to prune.
    assert_eq!(store.write(|w| w.prune_briefs(2)).unwrap().0, 0);
}

#[test]
fn a_brief_keeps_how_many_calls_failed_in_a_row() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    put(
        &store,
        &NewBrief {
            failure: Some("call".into()),
            call_failures: 2,
            ..brief(1, "a", false, 1)
        },
    );
    let stored = store.read(|r| r.brief(&key(1))).unwrap().unwrap();
    assert_eq!((stored.failure.as_deref(), stored.call_failures), (Some("call"), 2));
    assert_eq!(store.read(|r| r.latest_briefs()).unwrap()[&key(1)].call_failures, 2);
}

/// `brief`, an attempt that wrote no brief: `failure` says why (`call`, `guard`, `budget`).
fn attempt(number: u64, fingerprint: &str, failure: &str, at: i64) -> NewBrief {
    NewBrief {
        failure: Some(failure.into()),
        ..brief(number, fingerprint, false, at)
    }
}

#[test]
fn an_attempt_that_wrote_no_brief_does_not_replace_the_brief_shown() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let written = put(&store, &brief(1, "a", true, 1));
    put(&store, &attempt(1, "b", "budget", 2));
    let failed = put(&store, &attempt(1, "b", "call", 3));
    // Never written by the model: its latest attempt is all it has.
    let only = put(&store, &attempt(2, "c", "budget", 4));

    let shown = store.read(|r| r.shown_briefs()).unwrap();
    assert_eq!(
        shown[&key(1)].id,
        written,
        "the model's brief, not the attempts after it"
    );
    assert_eq!(shown[&key(2)].id, only);
    assert_eq!(store.read(|r| r.shown_brief(&key(1))).unwrap().unwrap().id, written);
    assert_eq!(store.read(|r| r.shown_brief(&key(3))).unwrap(), None);
    // What the next call is asked from and how it failed stay on the latest attempt.
    assert_eq!(store.read(|r| r.brief(&key(1))).unwrap().unwrap().id, failed);
    assert_eq!(store.read(|r| r.latest_briefs()).unwrap()[&key(1)].id, failed);
    assert!(
        store.read(|r| r.outcomes(written)).unwrap().is_empty(),
        "not ignored: nothing replaced it"
    );

    // A brief again (the model's, or the rules' alone once no model is asked): it is shown.
    let rules = put(&store, &brief(1, "d", false, 5));
    assert_eq!(store.read(|r| r.shown_brief(&key(1))).unwrap().unwrap().id, rules);
    let kinds: Vec<String> = store
        .read(|r| r.outcomes(written))
        .unwrap()
        .into_iter()
        .map(|outcome| outcome.kind)
        .collect();
    assert_eq!(kinds, ["ignored"], "replaced with nothing done");
}

#[test]
fn pruning_keeps_the_brief_shown_behind_newer_attempts() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let written = put(&store, &brief(1, "a", true, 1));
    for at in 2..6 {
        put(&store, &attempt(1, "b", "call", at));
    }
    let (removed, _) = store.write(|w| w.prune_briefs(2)).unwrap();
    assert_eq!(removed, 2, "the two older attempts");
    assert_eq!(store.read(|r| r.shown_brief(&key(1))).unwrap().unwrap().id, written);
}
