//! Sub-agents through the engine, against the fake agent as a process: stored under their parent
//! with their own transcript, usage and requests; an agent speaking only for its session and the
//! children it announced; nothing sent for a child but a cancel it allows; what a resume, a close
//! and a delete of the parent do to its children.

use std::path::PathBuf;
use std::sync::Arc;

use futures::executor::block_on;
use gargouille_model::agent::{
    AgentFailure, ConfigValue, Cost, Entry, MessageRole, PermissionAnswer, QuestionAnswer, SessionContent,
    SessionEvent, SessionKey, SessionStatus, SessionSummary, StartOptions, StopReason, SubagentState, SubagentStop,
    ToolContent, Update,
};
use tokio::sync::broadcast;

use super::{TempDir, start_with_fake_agent};
use crate::{Engine, Error};

fn start(engine: &Engine, dir: &TempDir) -> SessionKey {
    block_on(engine.start_session("fake".into(), dir.0.clone(), StartOptions::default())).unwrap()
}

fn summary(engine: &Engine, key: SessionKey) -> SessionSummary {
    block_on(engine.session(key)).unwrap().unwrap().summary
}

fn children(engine: &Engine, parent: SessionKey) -> Vec<SessionSummary> {
    block_on(engine.subagents(parent)).unwrap()
}

/// `parent`'s child the agent names `suffix` after the parent's own id (`s-child`…).
fn child(engine: &Engine, parent: SessionKey, suffix: &str) -> SessionSummary {
    let id = format!("{}-{suffix}", summary(engine, parent).agent_session);
    named(engine, parent, &id)
}

/// `root`'s grandchild: `s-grandchild`, a child of `s-child`.
fn grandchild(engine: &Engine, root: SessionKey) -> SessionSummary {
    let id = format!("{}-grandchild", summary(engine, root).agent_session);
    named(engine, child(engine, root, "child").key, &id)
}

/// `parent`'s child the agent names `id`.
fn named(engine: &Engine, parent: SessionKey, id: &str) -> SessionSummary {
    children(engine, parent)
        .into_iter()
        .find(|child| child.agent_session.0 == id)
        .unwrap_or_else(|| panic!("no {id} under {parent}"))
}

/// Whether `holds` holds within a few seconds: what is published is being written meanwhile.
fn eventually(holds: impl Fn() -> bool) -> bool {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        if holds() {
            return true;
        }
        if std::time::Instant::now() > deadline {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn entries(engine: &Engine, key: SessionKey) -> Vec<Entry> {
    block_on(engine.session(key))
        .unwrap()
        .unwrap()
        .entries
        .into_iter()
        .map(|entry| entry.entry)
        .collect()
}

/// The agent's messages in `key`'s transcript.
fn said(engine: &Engine, key: SessionKey) -> Vec<String> {
    entries(engine, key)
        .into_iter()
        .filter_map(|entry| match entry {
            Entry::Message {
                role: MessageRole::Agent,
                text,
                ..
            } => Some(text),
            _ => None,
        })
        .collect()
}

fn cost(engine: &Engine, key: SessionKey) -> Option<f64> {
    block_on(engine.session(key))
        .unwrap()
        .unwrap()
        .usage
        .and_then(|usage| usage.cost)
        .map(|Cost { amount, .. }| amount)
}

/// The next permission request or question `events` tell, with its session.
fn next_request(events: &mut broadcast::Receiver<SessionEvent>) -> (Option<SessionKey>, Update) {
    loop {
        let event = events.blocking_recv().unwrap();
        if matches!(*event.update, Update::PermissionRequested(_) | Update::QuestionAsked(_)) {
            return (event.session, Arc::unwrap_or_clone(event.update));
        }
    }
}

/// What the fake agent says to `prompt` (`cancels`, `misdirected`), as JSON.
fn fake_says(engine: &Engine, key: SessionKey, prompt: &str) -> Vec<String> {
    block_on(engine.prompt_text(key, prompt.into())).unwrap();
    serde_json::from_str(said(engine, key).last().unwrap()).unwrap()
}

#[test]
fn a_sub_agent_is_stored_under_its_parent_with_its_own_transcript_and_usage() {
    let dir = TempDir::new();
    let engine = start_with_fake_agent(&dir, &[]);
    let mut events = engine.agent_events();
    let root = start(&engine, &dir);

    assert_eq!(
        block_on(engine.prompt_text(root, "subagents".into())).unwrap(),
        StopReason::EndTurn
    );

    // Lists show the session, not its sub-agents: they are its own.
    let listed: Vec<SessionKey> = block_on(engine.sessions())
        .unwrap()
        .iter()
        .map(|session| session.key)
        .collect();
    assert_eq!(listed, [root]);
    let (investigator, other) = (child(&engine, root, "child"), child(&engine, root, "other"));
    assert_eq!(
        children(&engine, root)
            .iter()
            .map(|child| child.key)
            .collect::<Vec<_>>(),
        [investigator.key, other.key]
    );
    let grandchild = grandchild(&engine, root);
    assert_eq!(investigator.parent, Some(root));
    assert_eq!(grandchild.parent, Some(investigator.key));
    assert_eq!(investigator.shown_title(), Some("Test investigator"));
    let told = investigator.subagent.clone().unwrap();
    assert_eq!(told.description.as_deref(), Some("Investigates the failing tests."));
    assert!(told.capabilities.cancel);
    assert_eq!(
        told.state,
        Some(SubagentState::Idle {
            stop_reason: Some(SubagentStop::Reason(StopReason::EndTurn))
        })
    );
    assert!(matches!(
        other.subagent.unwrap().state,
        Some(SubagentState::Idle {
            stop_reason: Some(SubagentStop::Error { code: Some(-32000), .. })
        })
    ));
    // Its folder, as told; its child's, inherited.
    assert_eq!(investigator.folder, PathBuf::from("/project/.worktrees/child"));
    assert_eq!(grandchild.folder, investigator.folder);
    assert_eq!(investigator.status, SessionStatus::Open);

    // Each its own transcript: the child's, the message it received, then its work.
    let child_entries = entries(&engine, investigator.key);
    assert!(
        matches!(&child_entries[0], Entry::SessionMessage { id, sender: Some(sender), content, .. }
        if id == "from-parent" && sender.0 == summary(&engine, root).agent_session.0
            && content == &[SessionContent::Text("Find out why the tests fail.".into())])
    );
    assert_eq!(said(&engine, investigator.key), ["Looking closer"]);
    assert!(
        child_entries
            .iter()
            .any(|entry| matches!(entry, Entry::Plan { id, .. } if id == "plan-1"))
    );
    assert!(
        child_entries
            .iter()
            .any(|entry| matches!(entry, Entry::ToolCall(call) if call.id == "call-1"))
    );
    assert_eq!(said(&engine, grandchild.key), ["Deep"]);
    let root_entries = entries(&engine, root);
    assert!(
        root_entries.iter().any(|entry| matches!(entry,
        Entry::ToolCall(call) if call.content == Some(vec![ToolContent::Session(investigator.agent_session.clone())])))
    );
    assert!(
        root_entries
            .iter()
            .any(|entry| matches!(entry, Entry::SessionMessage { id, .. } if id == "from-child"))
    );
    // Its commands, for display; its usage its own, never added to its parent's.
    let transcript = block_on(engine.session(investigator.key)).unwrap().unwrap();
    assert_eq!(transcript.commands.len(), 1);
    assert_eq!(cost(&engine, investigator.key), Some(0.30));
    assert_eq!(cost(&engine, grandchild.key), Some(0.10));
    assert_eq!(cost(&engine, root), Some(1.20));

    // Published under each session's key.
    let published: Vec<SessionEvent> = std::iter::from_fn(|| events.try_recv().ok()).collect();
    let spoke = |key| {
        published.iter().any(|event| {
            event.session == Some(key)
                && matches!(&*event.update, Update::Message(chunk) if chunk.role == MessageRole::Agent)
        })
    };
    assert!(spoke(investigator.key) && spoke(grandchild.key) && spoke(root));
}

#[test]
fn a_sub_agents_requests_go_to_the_user_attributed_to_it() {
    let dir = TempDir::new();
    let engine = start_with_fake_agent(&dir, &[]);
    let mut events = engine.agent_events();
    let root = start(&engine, &dir);
    block_on(engine.mark_session_read(root)).unwrap();

    let turn = engine.prompt_text(root, "subagent-ask".into());
    let (session, update) = next_request(&mut events);
    let Update::PermissionRequested(request) = update else {
        panic!("not a permission request");
    };
    let asker = child(&engine, root, "child");
    assert_eq!(session, Some(asker.key));
    // Published as it is written: waited for.
    assert!(eventually(|| summary(&engine, root).unread), "its tree asks");
    block_on(engine.answer_permission(request.id, PermissionAnswer::Selected("allow".into()))).unwrap();
    let (session, update) = next_request(&mut events);
    let Update::QuestionAsked(question) = update else {
        panic!("not a question");
    };
    assert_eq!(session, Some(asker.key));
    block_on(engine.answer_question(question.id, QuestionAnswer::Decline)).unwrap();
    assert_eq!(block_on(turn).unwrap(), StopReason::EndTurn);

    assert_eq!(
        said(&engine, root),
        ["child permission selected allow, question declined"]
    );
    let kept = entries(&engine, asker.key);
    assert!(kept.iter().any(|entry| matches!(entry,
        Entry::Permission { answer: Some(PermissionAnswer::Selected(option)), .. } if option == "allow")));
    assert!(kept.iter().any(|entry| matches!(
        entry,
        Entry::Question {
            answer: Some(QuestionAnswer::Decline),
            ..
        }
    )));
    assert!(
        !entries(&engine, root)
            .iter()
            .any(|entry| matches!(entry, Entry::Permission { .. } | Entry::Question { .. }))
    );
}

#[test]
fn an_agent_speaks_only_for_its_session_and_the_children_it_announced() {
    let dir = TempDir::new();
    let engine = start_with_fake_agent(&dir, &[]);
    let root = start(&engine, &dir);

    // The fake waits for its request about a session it never announced: dismissed.
    assert_eq!(
        block_on(engine.prompt_text(root, "subagent-misbehave".into())).unwrap(),
        StopReason::EndTurn
    );
    assert_eq!(said(&engine, root), ["misbehaved, ghost permission cancelled"]);

    // `s-early`: what it said before its announcement is not kept, what came after is.
    let early = child(&engine, root, "early");
    assert_eq!(said(&engine, early.key), ["after"]);
    // `s-child` stays `s`'s, named as `s` named it; `s-early` announced it again: refused.
    let mine = child(&engine, root, "child");
    assert_eq!(mine.shown_title(), Some("Mine"));
    assert_eq!(said(&engine, mine.key), ["mine"]);
    assert_eq!(children(&engine, early.key), []);
    // `s` never became anyone's child, nor `s-ghost` a session.
    assert_eq!(summary(&engine, root).parent, None);
    assert_eq!(summary(&engine, root).subagent, None);
    assert_eq!(children(&engine, root).len(), 2);
    let listed = block_on(engine.sessions()).unwrap();
    assert_eq!(listed.len(), 1);
    assert!(
        !entries(&engine, root)
            .iter()
            .any(|entry| matches!(entry, Entry::Permission { .. }))
    );
}

#[test]
fn an_agent_cannot_claim_another_session_as_its_child() {
    let dir = TempDir::new();
    let engine = start_with_fake_agent(&dir, &[]);
    let (first, second) = (start(&engine, &dir), start(&engine, &dir));
    let victim = summary(&engine, second).agent_session;

    block_on(engine.prompt_text(first, format!("subagent-claim {victim}"))).unwrap();

    assert_eq!(children(&engine, first), []);
    assert_eq!(summary(&engine, second).parent, None);
    assert_eq!(entries(&engine, second), []);
}

#[test]
fn a_sub_agent_is_cancelled_only_when_it_allows_it_and_is_never_driven() {
    let dir = TempDir::new();
    let engine = start_with_fake_agent(&dir, &[]);
    let mut events = engine.agent_events();
    let root = start(&engine, &dir);

    let turn = engine.prompt_text(root, "subagent-wait".into());
    let (session, _) = next_request(&mut events);
    // The request is published once its child is stored; `other`, announced before it, is being
    // stored meanwhile.
    assert!(eventually(|| children(&engine, root).len() == 2));
    let (cancellable, other) = (child(&engine, root, "child"), child(&engine, root, "other"));
    assert_eq!(session, Some(cancellable.key));

    assert!(matches!(
        block_on(engine.cancel_subagent(other.key)),
        Err(Error::Agent(AgentFailure::Unsupported { .. }))
    ));
    assert!(matches!(block_on(engine.cancel_subagent(root)), Err(Error::Agent(_))));
    for key in [cancellable.key, other.key] {
        let refused = |result: crate::Result<()>| matches!(result, Err(Error::Subagent(refused)) if refused == key);
        assert!(refused(block_on(engine.prompt_text(key, "hello".into())).map(drop)));
        assert!(refused(block_on(engine.prompt_support(key)).map(drop)));
        assert!(refused(
            block_on(engine.set_config_option(key, "model".into(), ConfigValue::Id("fast".into()))).map(drop)
        ));
        assert!(refused(block_on(engine.cancel_turn(key))));
        assert!(refused(block_on(engine.resume_session(key))));
        assert!(refused(block_on(engine.close_session(key))));
        assert!(refused(block_on(engine.delete_session(key)).map(drop)));
    }
    block_on(engine.cancel_subagent(cancellable.key)).unwrap();

    // The child's work stopped, not its parent's turn.
    assert_eq!(block_on(turn).unwrap(), StopReason::EndTurn);
    assert_eq!(said(&engine, root), ["child cancelled, permission cancelled"]);
    assert_eq!(
        fake_says(&engine, root, "cancels"),
        [cancellable.agent_session.0.as_str()]
    );
    assert_eq!(fake_says(&engine, root, "misdirected"), Vec::<String>::new());
    let cancelled = child(&engine, root, "child");
    assert_eq!(
        cancelled.subagent.unwrap().state,
        Some(SubagentState::Idle {
            stop_reason: Some(SubagentStop::Reason(StopReason::Cancelled))
        })
    );
    assert_eq!(summary(&engine, cancelled.key).status, SessionStatus::Open);
}

/// An engine whose fake agent keeps its sessions in `dir` and resumes them, with `flags`.
fn resuming(dir: &TempDir, flags: &[&str]) -> Engine {
    let state = dir.0.join("fake-state.json").display().to_string();
    let mut args = vec!["--state", state.as_str(), "--resume"];
    args.extend_from_slice(flags);
    start_with_fake_agent(dir, &args)
}

#[test]
fn closing_or_resuming_the_parent_forgets_what_its_children_were_doing() {
    let dir = TempDir::new();
    let engine = resuming(&dir, &[]);
    let root = start(&engine, &dir);
    block_on(engine.prompt_text(root, "subagents-again".into())).unwrap();
    let before = child(&engine, root, "child");
    let told = before.subagent.clone().unwrap();
    assert!(told.capabilities.cancel);
    assert_eq!(told.state, Some(SubagentState::Running));

    // Closed: its children with it, their work no longer known.
    block_on(engine.close_session(root)).unwrap();
    let closed = child(&engine, root, "child");
    assert_eq!(closed.status, SessionStatus::Closed);
    assert_eq!(closed.subagent.clone().unwrap().state, Some(SubagentState::Unknown));
    assert!(!closed.subagent.unwrap().capabilities.cancel);

    // Resumed: nothing allowed until the agent tells again.
    block_on(engine.resume_session(root)).unwrap();
    let resumed = child(&engine, root, "child");
    assert_eq!(resumed.key, before.key);
    assert_eq!(resumed.status, SessionStatus::Open);
    assert_eq!(resumed.subagent.unwrap().state, Some(SubagentState::Unknown));
    assert!(matches!(
        block_on(engine.cancel_subagent(before.key)),
        Err(Error::Agent(AgentFailure::Unsupported { .. }))
    ));
    block_on(engine.prompt_text(root, "subagents-again".into())).unwrap();
    assert_eq!(
        child(&engine, root, "child").subagent.unwrap().state,
        Some(SubagentState::Running)
    );
    block_on(engine.cancel_subagent(before.key)).unwrap();
    assert_eq!(fake_says(&engine, root, "cancels"), [before.agent_session.0.as_str()]);
}

#[test]
fn what_an_agent_tells_of_its_children_while_resuming_is_current() {
    let dir = TempDir::new();
    let engine = resuming(&dir, &["--subagents-at-resume"]);
    let root = start(&engine, &dir);
    block_on(engine.prompt_text(root, "subagents".into())).unwrap();
    let (investigator, grandchild) = (child(&engine, root, "child"), grandchild(&engine, root));
    block_on(engine.close_session(root)).unwrap();

    block_on(engine.resume_session(root)).unwrap();
    // Announced again, ancestors first: the same sessions. Running and cancellable after the
    // answer.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let resumed = loop {
        let resumed = child(&engine, root, "child");
        if resumed.subagent.as_ref().unwrap().state == Some(SubagentState::Running)
            || std::time::Instant::now() > deadline
        {
            break resumed;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    assert_eq!(resumed.key, investigator.key);
    assert_eq!(self::grandchild(&engine, root).key, grandchild.key);
    assert_eq!(resumed.subagent.unwrap().state, Some(SubagentState::Running));
    block_on(engine.cancel_subagent(investigator.key)).unwrap();
    assert_eq!(
        fake_says(&engine, root, "cancels"),
        [investigator.agent_session.0.as_str()]
    );
}

/// Sub-agents an agent announces while resuming, before it answers, are stored once the resume
/// resolves, with what they said: new ones too, a grandchild included (held until its parent is
/// stored). The grandchild's message, released alone once it is stored, would otherwise wait for
/// the writer's window.
#[test]
fn sub_agents_announced_while_resuming_are_stored_when_the_resume_resolves() {
    let dir = TempDir::new();
    let engine = resuming(&dir, &["--subagents-at-resume"]);
    let root = start(&engine, &dir);
    block_on(engine.close_session(root)).unwrap();
    assert_eq!(children(&engine, root), []);

    block_on(engine.resume_session(root)).unwrap();

    let investigator = child(&engine, root, "child");
    assert_eq!(
        investigator.subagent.unwrap().title.as_deref(),
        Some("Test investigator")
    );
    let helper = grandchild(&engine, root);
    assert_eq!(helper.subagent.unwrap().title.as_deref(), Some("Helper"));
    assert_eq!(said(&engine, helper.key), ["Resumed"]);
}

#[test]
fn deleting_a_session_deletes_its_sub_agents() {
    let dir = TempDir::new();
    let engine = start_with_fake_agent(&dir, &[]);
    let root = start(&engine, &dir);
    block_on(engine.prompt_text(root, "subagents".into())).unwrap();
    let investigator = child(&engine, root, "child");
    let grandchild = grandchild(&engine, root);

    block_on(engine.delete_session(root)).unwrap();

    for key in [root, investigator.key, grandchild.key] {
        assert!(block_on(engine.session(key)).unwrap().is_none(), "{key}");
    }
    assert_eq!(children(&engine, root), []);
}
