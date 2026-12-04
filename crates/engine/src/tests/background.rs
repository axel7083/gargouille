//! Background work through the engine (ACP v2 only), against the fake agent as a process: the
//! latest list stored per session, a tool call or a terminal cancelled on its own (confirmed by
//! the agent, stored), a terminal's output stored and read on demand, a sub-agent's own work,
//! a close stopping what was listed, a wake-up's follow-up stored; nothing for an agent speaking
//! v1.

use futures::executor::block_on;
use gargouille_model::agent::{
    AgentFailure, BackgroundWork, Entry, ExitStatus, MessageRole, SessionKey, StartOptions, StopReason, Terminal,
    TerminalCapabilities, ToolCall, ToolCapabilities, ToolStatus,
};

use super::{TempDir, start_with_fake_agent};
use crate::{Engine, Error};

fn start(engine: &Engine, dir: &TempDir) -> SessionKey {
    block_on(engine.start_session("fake".into(), dir.0.clone(), StartOptions::default())).unwrap()
}

fn background(engine: &Engine, key: SessionKey) -> Option<Vec<BackgroundWork>> {
    block_on(engine.session(key)).unwrap().unwrap().summary.background
}

fn entries(engine: &Engine, key: SessionKey) -> Vec<(i64, Entry)> {
    block_on(engine.session(key))
        .unwrap()
        .unwrap()
        .entries
        .into_iter()
        .map(|entry| (entry.seq, entry.entry))
        .collect()
}

fn tool_call(engine: &Engine, key: SessionKey, id: &str) -> ToolCall {
    entries(engine, key)
        .into_iter()
        .find_map(|(_, entry)| match entry {
            Entry::ToolCall(call) if call.id == id => Some(call),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no tool call {id}"))
}

fn terminal(engine: &Engine, key: SessionKey, id: &str) -> (i64, Terminal) {
    entries(engine, key)
        .into_iter()
        .find_map(|(seq, entry)| match entry {
            Entry::Terminal(terminal) if terminal.id == id => Some((seq, terminal)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no terminal {id}"))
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

#[test]
fn a_listed_tool_call_is_stored_and_cancelled_on_its_own() {
    let dir = TempDir::new();
    let engine = start_with_fake_agent(&dir, &["--protocol", "2"]);
    let key = start(&engine, &dir);
    // Before any list: not reported.
    assert_eq!(background(&engine, key), None);

    assert_eq!(
        block_on(engine.prompt_text(key, "background-tool".into())).unwrap(),
        StopReason::EndTurn
    );
    assert_eq!(
        background(&engine, key),
        Some(vec![BackgroundWork::ToolCall("watch-1".into())])
    );
    let call = tool_call(&engine, key, "watch-1");
    assert_eq!(call.status, Some(ToolStatus::Paused));
    assert_eq!(call.capabilities, Some(ToolCapabilities { cancel: true }));

    // Refused here when not allowed: nothing sent.
    let refused = block_on(engine.cancel_tool_call(key, "nope".into())).unwrap_err();
    assert!(
        matches!(refused, Error::Agent(AgentFailure::Unsupported { .. })),
        "{refused:?}"
    );

    block_on(engine.cancel_tool_call(key, "watch-1".into())).unwrap();
    // Confirmed by the agent: its final status, and its list without it.
    assert!(eventually(
        || tool_call(&engine, key, "watch-1").status == Some(ToolStatus::Cancelled)
    ));
    assert!(eventually(|| background(&engine, key) == Some(Vec::new())));
    assert_eq!(
        tool_call(&engine, key, "watch-1").capabilities,
        Some(ToolCapabilities::default())
    );
}

#[test]
fn a_terminal_is_stored_its_output_read_on_demand_and_stopped() {
    let dir = TempDir::new();
    let engine = start_with_fake_agent(&dir, &["--protocol", "2"]);
    let key = start(&engine, &dir);
    block_on(engine.prompt_text(key, "background-terminal".into())).unwrap();

    let (seq, stored) = terminal(&engine, key, "term-1");
    assert_eq!(stored.command.as_deref(), Some("npm run dev"));
    assert_eq!(stored.capabilities, TerminalCapabilities { cancel: true });
    assert_eq!(stored.output_bytes, "ready ☕\r\n".len() as u64);
    assert_eq!(
        block_on(engine.terminal_output(key, seq)).unwrap().unwrap(),
        "ready ☕\r\n".as_bytes()
    );
    assert_eq!(
        background(&engine, key),
        Some(vec![BackgroundWork::Terminal("term-1".into())])
    );

    block_on(engine.cancel_terminal(key, "term-1".into())).unwrap();
    assert!(eventually(|| terminal(&engine, key, "term-1").1.exit
        == Some(ExitStatus {
            code: None,
            signal: Some("SIGTERM".into()),
        })));
    // Stopped, its output stays.
    assert_eq!(
        block_on(engine.terminal_output(key, seq)).unwrap().unwrap(),
        "ready ☕\r\n".as_bytes()
    );
}

#[test]
fn a_sub_agents_own_background_work_is_its_own() {
    let dir = TempDir::new();
    let engine = start_with_fake_agent(&dir, &["--protocol", "2"]);
    let root = start(&engine, &dir);
    block_on(engine.prompt_text(root, "background-subagent".into())).unwrap();
    let children = block_on(engine.subagents(root)).unwrap();
    let child = children.first().unwrap();
    assert_eq!(
        background(&engine, root),
        Some(vec![BackgroundWork::Subagent(child.agent_session.clone())])
    );
    assert!(eventually(
        || background(&engine, child.key) == Some(vec![BackgroundWork::Terminal("child-term-1".into())])
    ));

    // Stopped through its tree's agent, naming the child.
    block_on(engine.cancel_terminal(child.key, "child-term-1".into())).unwrap();
    assert!(eventually(|| terminal(&engine, child.key, "child-term-1")
        .1
        .exit
        .is_some()));
}

#[test]
fn a_refused_announcement_writes_no_list() {
    let dir = TempDir::new();
    let engine = start_with_fake_agent(&dir, &["--protocol", "2"]);
    let root = start(&engine, &dir);
    block_on(engine.prompt_text(root, "background-spoof".into())).unwrap();
    let children = block_on(engine.subagents(root)).unwrap();
    let sibling = children
        .iter()
        .find(|child| child.agent_session.0.ends_with("-b"))
        .unwrap();
    let listed = background(&engine, root);
    assert_eq!(listed.as_ref().map(Vec::len), Some(2));
    assert!(eventually(
        || background(&engine, sibling.key) == Some(vec![BackgroundWork::Terminal("b-term-1".into())])
    ));
    // Child `a` names the root, then its sibling, with empty lists: neither is written.
    assert!(eventually(|| entries(&engine, root).iter().any(|(_, entry)| matches!(
        entry,
        Entry::Message { role: MessageRole::Agent, text, .. } if text == "Spoofed"
    ))));
    assert_eq!(background(&engine, root), listed);
    assert_eq!(
        background(&engine, sibling.key),
        Some(vec![BackgroundWork::Terminal("b-term-1".into())])
    );
}

#[test]
fn closing_a_session_stops_what_it_listed() {
    let dir = TempDir::new();
    let engine = start_with_fake_agent(&dir, &["--protocol", "2", "--close"]);
    let key = start(&engine, &dir);
    block_on(engine.prompt_text(key, "background-tool".into())).unwrap();
    block_on(engine.prompt_text(key, "background-build".into())).unwrap();
    block_on(engine.close_session(key)).unwrap();
    // What was listed and not ended is stopped; then nothing more is known.
    assert_eq!(tool_call(&engine, key, "watch-1").status, Some(ToolStatus::Cancelled));
    assert!(terminal(&engine, key, "build-2").1.exit.is_some());
    assert_eq!(background(&engine, key), None);
}

#[test]
fn a_wake_up_starts_a_follow_up_that_is_stored() {
    let dir = TempDir::new();
    let engine = start_with_fake_agent(&dir, &["--protocol", "2"]);
    let key = start(&engine, &dir);
    assert_eq!(
        block_on(engine.prompt_text(key, "background-wake".into())).unwrap(),
        StopReason::EndTurn
    );
    assert!(eventually(|| entries(&engine, key).iter().any(|(_, entry)| matches!(
        entry,
        Entry::Message { role: MessageRole::Agent, text, .. } if text == "Woke up"
    ))));
    assert_eq!(tool_call(&engine, key, "wake-1").status, Some(ToolStatus::Completed));
    assert!(eventually(|| background(&engine, key) == Some(Vec::new())));
}

#[test]
fn an_agent_speaking_v1_cancels_no_tool_call_nor_terminal() {
    let dir = TempDir::new();
    let engine = start_with_fake_agent(&dir, &[]);
    let key = start(&engine, &dir);
    block_on(engine.prompt_text(key, "hello".into())).unwrap();
    for refused in [
        block_on(engine.cancel_tool_call(key, "call-1".into())).unwrap_err(),
        block_on(engine.cancel_terminal(key, "term-1".into())).unwrap_err(),
    ] {
        assert!(
            matches!(refused, Error::Agent(AgentFailure::Unsupported { .. })),
            "{refused:?}"
        );
    }
    assert_eq!(background(&engine, key), None);
}
