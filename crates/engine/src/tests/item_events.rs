//! What the user does on an item, told in the sessions about it: an entry of the item's own
//! session and of those linking it, kept across a restart, and a note to the agent with the
//! user's next prompt, once. A write that fails tells nothing.

use std::sync::Arc;

use futures::executor::block_on;
use gargouille_model::agent::{Entry, MessageRole, SessionAbout, SessionKey, StartOptions, Transcript};
use gargouille_model::{Action, ItemEvent, MergeMethod, Reason, Timestamp, UserAction, Verdict};
use gargouille_source::Error as SourceError;

use super::{Script, TempDir, entry, eventually, inbox, key, poll, start_with_fake_agent_for};
use crate::{Engine, InboxQuery, Origin};

/// An engine with the fake agent (started with `args`), its source listing changes 1 and 2.
fn engine_with(dir: &TempDir, script: &Arc<Script>, args: &[&str]) -> Engine {
    script.polls.lock().unwrap().push_back(Ok(poll(
        vec![
            entry(1, Reason::ReviewRequested, Timestamp(100)),
            entry(2, Reason::ReviewRequested, Timestamp(100)),
        ],
        "e1",
    )));
    let engine = start_with_fake_agent_for(dir, args, script, None);
    eventually(|| inbox(&engine, InboxQuery::default()).len() == 2);
    engine
}

fn start(engine: &Engine, dir: &TempDir, options: StartOptions) -> SessionKey {
    block_on(engine.start_session("fake".into(), dir.0.clone(), options)).unwrap()
}

fn about(number: u64) -> StartOptions {
    StartOptions {
        about: Some(SessionAbout::Item(key(number))),
        ..StartOptions::default()
    }
}

fn transcript(engine: &Engine, key: SessionKey) -> Transcript {
    block_on(engine.session(key)).unwrap().unwrap()
}

/// The item events of session `key`, in order.
fn events(engine: &Engine, key: SessionKey) -> Vec<ItemEvent> {
    transcript(engine, key)
        .entries
        .into_iter()
        .filter_map(|entry| match entry.entry {
            Entry::ItemEvent(event) => Some(event),
            _ => None,
        })
        .collect()
}

/// The prompts the fake agent was sent, this one ("prompts") last.
fn prompts(engine: &Engine, key: SessionKey) -> Vec<String> {
    block_on(engine.prompt_text(key, "prompts".into())).unwrap();
    let said = transcript(engine, key)
        .entries
        .into_iter()
        .rev()
        .find_map(|entry| match entry.entry {
            Entry::Message {
                role: MessageRole::Agent,
                text,
                ..
            } => Some(text),
            _ => None,
        })
        .unwrap();
    serde_json::from_str(&said).unwrap()
}

fn approved(number: u64) -> ItemEvent {
    ItemEvent {
        item: key(number),
        action: UserAction::Approved,
    }
}

/// An approval from the review tab goes to the change's own session and to a session started
/// with it among other items; not to a session about something else.
#[test]
fn an_approval_is_told_in_the_items_session_and_in_a_session_linking_it() {
    let dir = TempDir::new();
    let script = Arc::new(Script::default());
    let engine = engine_with(&dir, &script, &[]);
    let own = start(&engine, &dir, about(1));
    let linking = start(
        &engine,
        &dir,
        StartOptions {
            links: vec![key(2), key(1)],
            ..StartOptions::default()
        },
    );
    let elsewhere = start(&engine, &dir, about(2));

    block_on(engine.submit_review(key(1), Verdict::Approve, String::new(), None)).unwrap();

    assert_eq!(events(&engine, own), [approved(1)]);
    assert_eq!(events(&engine, linking), [approved(1)]);
    assert_eq!(events(&engine, elsewhere), []);
}

/// A merge says the branch the change went into, as its details named it; marking done from the
/// inbox is told too; a write that changes nothing an agent works from (marked read) is not, nor
/// one an agent made.
#[test]
fn a_merge_says_where_it_went_and_marking_done_is_told_but_not_a_write_that_changes_nothing() {
    let dir = TempDir::new();
    let script = Arc::new(Script::default());
    let engine = engine_with(&dir, &script, &[]);
    let own = start(&engine, &dir, about(1));
    // Its details name its base (`base: main`).
    block_on(engine.refresh_details(key(1))).unwrap();

    let merge = Action::Merge {
        method: MergeMethod::Squash,
        head_sha: "abc".into(),
        message: None,
        delete_branch: None,
    };
    block_on(engine.perform(key(1), merge, Origin::Click)).unwrap();
    block_on(engine.perform(key(1), Action::MarkRead, Origin::Click)).unwrap();
    block_on(engine.perform(key(1), Action::Comment { body: "done".into() }, Origin::Agent)).unwrap();
    block_on(engine.mark_done(key(1), Origin::Click)).unwrap();

    assert_eq!(
        events(&engine, own),
        [
            ItemEvent {
                item: key(1),
                action: UserAction::Merged {
                    into: Some("main".into())
                },
            },
            ItemEvent {
                item: key(1),
                action: UserAction::MarkedDone,
            },
        ]
    );
}

/// The source refused: nothing happened on the item, so the session says nothing and its agent
/// is told nothing (the user was told where they acted; the write log keeps the failure).
#[test]
fn a_write_that_fails_tells_nothing() {
    let dir = TempDir::new();
    let script = Arc::new(Script::default());
    let engine = engine_with(&dir, &script, &[]);
    let own = start(&engine, &dir, about(1));
    *script.perform_error.lock().unwrap() = Some(SourceError::Unsupported);

    assert!(block_on(engine.submit_review(key(1), Verdict::Approve, String::new(), None)).is_err());

    assert_eq!(events(&engine, own), []);
    assert_eq!(prompts(&engine, own), ["prompts"]);
}

/// The agent's next turn knows what the user did meanwhile: a short note before the user's
/// words, once; the transcript keeps the user's words alone.
#[test]
fn the_agents_next_prompt_carries_a_note_of_what_the_user_did_once() {
    let dir = TempDir::new();
    let script = Arc::new(Script::default());
    let engine = engine_with(&dir, &script, &[]);
    let own = start(&engine, &dir, about(1));
    block_on(engine.submit_review(key(1), Verdict::Approve, String::new(), None)).unwrap();
    let at = transcript(&engine, own).entries[0].at;

    block_on(engine.prompt_text(own, "hello".into())).unwrap();
    let sent = prompts(&engine, own);

    let reference = engine.reference(&key(1));
    let note = format!(
        "What the user did in Gargouille since their last message:\n- {}: approved {reference}",
        crate::agents::events::note_time(at)
    );
    // Told once: the next prompt goes alone.
    assert_eq!(sent, [format!("{note}\n\n---\n\nhello"), "prompts".to_owned()]);
    let messages: Vec<String> = transcript(&engine, own)
        .entries
        .into_iter()
        .filter_map(|entry| match entry.entry {
            Entry::Message {
                role: MessageRole::User,
                text,
                ..
            } => Some(text),
            _ => None,
        })
        .collect();
    assert_eq!(messages, ["hello", "prompts"]);
}

/// Told in a session not running (after a restart, detached): kept, and told to its agent once
/// it is resumed.
#[test]
fn an_item_event_survives_a_restart_and_is_told_once_the_session_resumes() {
    let dir = TempDir::new();
    let state = dir.0.join("fake-state.json").display().to_string();
    let args = ["--state", state.as_str(), "--resume"];
    let script = Arc::new(Script::default());
    let engine = engine_with(&dir, &script, &args);
    let own = start(&engine, &dir, about(1));
    block_on(engine.submit_review(key(1), Verdict::Approve, String::new(), None)).unwrap();
    drop(engine);

    let script = Arc::new(Script::default());
    let engine = engine_with(&dir, &script, &args);
    assert_eq!(events(&engine, own), [approved(1)]);
    // Told while detached too.
    block_on(engine.submit_review(key(1), Verdict::RequestChanges, String::new(), None)).unwrap();
    block_on(engine.resume_session(own)).unwrap();

    block_on(engine.prompt_text(own, "hello".into())).unwrap();

    let prompts = prompts(&engine, own);
    let [.., note, last] = &prompts[..] else {
        panic!("two prompts at least: {prompts:?}")
    };
    let reference = engine.reference(&key(1));
    assert!(
        note.contains(&format!("approved {reference}\n"))
            && note.contains(&format!("asked for changes on {reference}\n"))
            && note.ends_with("\n\n---\n\nhello"),
        "{note}"
    );
    assert_eq!(last, "prompts");
}
