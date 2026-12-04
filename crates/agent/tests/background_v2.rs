//! Background work, ACP v2 only: the list on each state (replaced, not reported, empty, left out
//! after being reported), tool calls and terminals cancelled on their own only while they allow
//! it (nothing sent otherwise, the agent's final status or exit status confirming), a turn's
//! cancel leaving listed work running, a close stopping it, terminal output decoded chunk by
//! chunk, work going on while idle (a build ending, a wake-up starting a follow-up), a sub-agent's
//! own background work; and none of it for an agent speaking v1. Against the fake agent
//! (`--protocol 2`) and hand-written agents.

#[path = "../src/bin/fake-agent/agent.rs"]
#[allow(dead_code, reason = "the fake agent's own items, used by its binary")]
mod fake;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use gargouille_agent::{Connection, Error};
use gargouille_model::agent::{
    AgentFailure, BackgroundWork, Event, ExitStatus, MessageChunk, MessageRole, Patch, SessionId, SessionState,
    StopReason, SubagentUpdate, TerminalCapabilities, TerminalUpdate, ToolCall, ToolCapabilities, ToolContent,
    ToolStatus, Update,
};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;

/// A connection to the fake agent speaking v2 (or only v1), closing sessions.
async fn fake_agent(v2: bool) -> (Connection, mpsc::UnboundedReceiver<Event>) {
    let (client, agent) = tokio::io::duplex(1 << 20);
    let (agent_reader, agent_writer) = tokio::io::split(agent);
    let options = fake::Options {
        closed: Some(Arc::default()),
        speaks: if v2 { fake::Speaks::V1AndV2 } else { fake::Speaks::V1 },
        ..fake::Options::default()
    };
    tokio::spawn(fake::serve(agent_reader, agent_writer, options));
    let (client_reader, client_writer) = tokio::io::split(client);
    let (events, received) = mpsc::unbounded_channel();
    let connection = Connection::connect(client_reader, client_writer, move |event| {
        let _ = events.send(event);
    })
    .await
    .unwrap();
    (connection, received)
}

/// What arrived so far, about any session.
fn drain(received: &mut mpsc::UnboundedReceiver<Event>) -> Vec<Event> {
    std::iter::from_fn(|| received.try_recv().ok()).collect()
}

/// The updates that arrived so far about `session`.
fn updates(received: &mut mpsc::UnboundedReceiver<Event>, session: &SessionId) -> Vec<Update> {
    drain(received)
        .into_iter()
        .filter(|event| event.session.as_ref() == Some(session))
        .map(|event| event.update)
        .collect()
}

/// The updates about `session` until (and with) the first `until` matches; a few seconds at most.
async fn until(
    received: &mut mpsc::UnboundedReceiver<Event>,
    session: &SessionId,
    until: impl Fn(&Update) -> bool,
) -> Vec<Update> {
    let mut seen = Vec::new();
    loop {
        let event = tokio::time::timeout(Duration::from_secs(10), received.recv())
            .await
            .expect("an update in time")
            .expect("the connection lives");
        if event.session.as_ref() != Some(session) {
            continue;
        }
        let done = until(&event.update);
        seen.push(event.update);
        if done {
            return seen;
        }
    }
}

fn listed(items: &[BackgroundWork]) -> Update {
    Update::Background(Some(items.to_vec()))
}

fn tool(id: &str) -> BackgroundWork {
    BackgroundWork::ToolCall(id.into())
}

fn terminal(id: &str) -> BackgroundWork {
    BackgroundWork::Terminal(id.into())
}

fn idle(stop_reason: StopReason) -> Update {
    Update::State(SessionState::Idle {
        stop_reason,
        error: None,
    })
}

fn status(update: &Update, id: &str) -> Option<ToolStatus> {
    match update {
        Update::ToolCall(call) if call.id == id => call.status,
        _ => None,
    }
}

fn backgrounds(updates: &[Update]) -> Vec<&Update> {
    updates
        .iter()
        .filter(|update| matches!(update, Update::Background(_)))
        .collect()
}

#[tokio::test]
async fn the_list_comes_with_the_state_and_replaces_the_one_before() {
    let (connection, mut received) = fake_agent(true).await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();

    // A turn ends at idle, background work running or not.
    assert_eq!(
        connection.prompt_text(&session, "background-tool").await.unwrap(),
        StopReason::EndTurn
    );
    let told = updates(&mut received, &session);
    assert_eq!(
        told,
        [
            Update::State(SessionState::Running),
            Update::ToolCall(ToolCall {
                id: "watch-1".into(),
                title: Some("Watch the logs".into()),
                kind: Some(gargouille_model::agent::ToolKind::Other),
                status: Some(ToolStatus::InProgress),
                capabilities: Some(ToolCapabilities { cancel: true }),
                ..ToolCall::default()
            }),
            // Before the state that carries it; the same list again is not told again.
            listed(&[tool("watch-1")]),
            Update::State(SessionState::Running),
            Update::ToolCall(ToolCall {
                id: "watch-1".into(),
                status: Some(ToolStatus::Paused),
                ..ToolCall::default()
            }),
            idle(StopReason::EndTurn),
        ]
    );

    assert_eq!(
        connection.prompt_text(&session, "background-terminal").await.unwrap(),
        StopReason::EndTurn
    );
    let told = updates(&mut received, &session);
    assert!(told.contains(&Update::ToolCall(ToolCall {
        id: "bash-2".into(),
        title: Some("npm run dev".into()),
        kind: Some(gargouille_model::agent::ToolKind::Execute),
        status: Some(ToolStatus::InProgress),
        content: Some(vec![ToolContent::Terminal("term-2".into())]),
        ..ToolCall::default()
    })));
    assert!(told.contains(&Update::Terminal(TerminalUpdate {
        id: "term-2".into(),
        command: Patch::Set("npm run dev".into()),
        cwd: Patch::Set("/".into()),
        capabilities: Patch::Set(TerminalCapabilities { cancel: true }),
        ..TerminalUpdate::default()
    })));
    // Each chunk decoded on its own: the first ends inside a character.
    let output: Vec<&[u8]> = told
        .iter()
        .filter_map(|update| match update {
            Update::TerminalOutput { id, data } if id == "term-2" => Some(data.as_bytes()),
            _ => None,
        })
        .collect();
    assert_eq!(output, [&b"ready \xe2\x98"[..], &b"\x95\r\n"[..]]);
    assert_eq!(output.concat(), "ready ☕\r\n".as_bytes());
    assert_eq!(backgrounds(&told), [&listed(&[tool("watch-1"), terminal("term-2")])]);
    connection.stop().await.unwrap();
}

#[tokio::test]
async fn not_reported_is_not_empty_and_an_agent_leaving_it_out_is_not_reporting() {
    let (connection, mut received) = fake_agent(true).await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();

    // An agent that never listed anything: no list at all, not an empty one.
    connection.prompt_text(&session, "hello").await.unwrap();
    assert_eq!(backgrounds(&updates(&mut received, &session)), [] as [&Update; 0]);

    connection.prompt_text(&session, "background-empty").await.unwrap();
    assert_eq!(backgrounds(&updates(&mut received, &session)), [&listed(&[])]);

    // Reported, then left out: not reporting (unknown), never "nothing runs".
    connection.prompt_text(&session, "background-forget").await.unwrap();
    assert_eq!(
        backgrounds(&updates(&mut received, &session)),
        [&Update::Background(None)]
    );

    // Listed again (its `running` lists nothing yet): known again.
    connection.prompt_text(&session, "background-other").await.unwrap();
    assert_eq!(
        backgrounds(&updates(&mut received, &session)),
        [
            &listed(&[]),
            &listed(&[BackgroundWork::Other {
                kind: "_fake_task".into(),
                raw: r#"{"type":"_fake_task","taskId":"x"}"#.into(),
            }])
        ]
    );
    connection.stop().await.unwrap();
}

#[tokio::test]
async fn cancelling_a_turn_leaves_its_listed_background_work_running() {
    let (connection, mut received) = fake_agent(true).await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();

    let (stop, told) = tokio::join!(connection.prompt_text(&session, "background-wait"), async {
        let mut told = until(&mut received, &session, |update| status(update, "fg-1").is_some()).await;
        connection.cancel(&session).unwrap();
        // Marked at once, before the agent says anything.
        told.extend(updates(&mut received, &session));
        told
    });
    assert_eq!(stop.unwrap(), StopReason::Cancelled);
    let cancelled: Vec<&str> = told
        .iter()
        .filter_map(|update| match update {
            Update::ToolCall(call) if call.status == Some(ToolStatus::Cancelled) => Some(call.id.as_str()),
            _ => None,
        })
        .collect();
    // The foreground tool call only: not the listed one, nor the one showing a listed terminal.
    assert_eq!(cancelled, ["fg-1"]);

    // The agent's own: the foreground one cancelled, the list unchanged.
    let after = updates(&mut received, &session);
    assert!(
        after
            .iter()
            .all(|update| status(update, "watch-1").is_none() && status(update, "bash-1").is_none())
    );
    assert!(backgrounds(&after).is_empty(), "{after:?}");
    // Still cancellable: it runs.
    connection.cancel_tool_call(&session, "watch-1").await.unwrap();
    connection.stop().await.unwrap();
}

#[tokio::test]
async fn a_tool_call_and_a_terminal_are_cancelled_while_they_allow_it_confirmed_by_the_agent() {
    let (connection, mut received) = fake_agent(true).await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();
    connection.prompt_text(&session, "hello").await.unwrap();
    connection.prompt_text(&session, "background-tool").await.unwrap();
    connection.prompt_text(&session, "background-terminal").await.unwrap();
    drain(&mut received);

    // A tool call that never allowed it, one not known: refused here.
    for id in ["call-1", "nope"] {
        let refused = connection.cancel_tool_call(&session, id).await.unwrap_err();
        assert!(
            matches!(refused, Error::Failure(AgentFailure::Unsupported { .. })),
            "{refused:?}"
        );
    }
    // A tool call is not a terminal.
    assert!(connection.cancel_terminal(&session, "watch-1").await.is_err());

    // Accepted: the agent's update confirms, then its list without it.
    connection.cancel_tool_call(&session, "watch-1").await.unwrap();
    let told = until(&mut received, &session, |update| matches!(update, Update::State(_))).await;
    assert_eq!(
        told,
        [
            Update::ToolCall(ToolCall {
                id: "watch-1".into(),
                status: Some(ToolStatus::Cancelled),
                capabilities: Some(ToolCapabilities::default()),
                ..ToolCall::default()
            }),
            listed(&[terminal("term-2")]),
            idle(StopReason::Other),
        ]
    );
    // Ended: not again.
    assert!(connection.cancel_tool_call(&session, "watch-1").await.is_err());

    connection.cancel_terminal(&session, "term-2").await.unwrap();
    let told = until(&mut received, &session, |update| matches!(update, Update::State(_))).await;
    assert_eq!(
        told,
        [
            Update::Terminal(TerminalUpdate {
                id: "term-2".into(),
                exit: Patch::Set(ExitStatus {
                    code: None,
                    signal: Some("SIGTERM".into()),
                }),
                capabilities: Patch::Cleared,
                ..TerminalUpdate::default()
            }),
            listed(&[]),
            idle(StopReason::Other),
        ]
    );
    assert!(connection.cancel_terminal(&session, "term-2").await.is_err());
    connection.stop().await.unwrap();
}

#[tokio::test]
async fn closing_a_session_stops_what_it_listed() {
    let (connection, mut received) = fake_agent(true).await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();
    connection.prompt_text(&session, "background-tool").await.unwrap();
    connection.prompt_text(&session, "background-terminal").await.unwrap();
    drain(&mut received);

    // The agent tells nothing of it: once it answered, what was listed is stopped.
    connection.close_session(&session).await.unwrap();
    assert_eq!(
        updates(&mut received, &session),
        [
            Update::ToolCall(ToolCall {
                id: "watch-1".into(),
                status: Some(ToolStatus::Cancelled),
                capabilities: Some(ToolCapabilities::default()),
                ..ToolCall::default()
            }),
            Update::Terminal(TerminalUpdate {
                id: "term-2".into(),
                exit: Patch::Set(ExitStatus::default()),
                capabilities: Patch::Set(TerminalCapabilities::default()),
                ..TerminalUpdate::default()
            }),
            listed(&[]),
        ]
    );
    connection.stop().await.unwrap();
}

#[tokio::test]
async fn background_work_goes_on_while_idle_and_a_wake_up_starts_a_follow_up() {
    let (connection, mut received) = fake_agent(true).await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();

    // A build ends while the session is idle: its exit, then the list without it.
    assert_eq!(
        connection.prompt_text(&session, "background-build").await.unwrap(),
        StopReason::EndTurn
    );
    let told = until(&mut received, &session, |update| update == &listed(&[])).await;
    assert!(told.contains(&listed(&[terminal("build-1")])));
    assert!(told.contains(&Update::TerminalOutput {
        id: "build-1".into(),
        data: b"done\n".to_vec().into(),
    }));
    assert!(told.contains(&Update::Terminal(TerminalUpdate {
        id: "build-1".into(),
        exit: Patch::Set(ExitStatus {
            code: Some(0),
            signal: None,
        }),
        ..TerminalUpdate::default()
    })));
    // Idle again: not a turn of its own.
    assert_eq!(
        until(&mut received, &session, |update| matches!(update, Update::State(_))).await,
        [idle(StopReason::Other)]
    );

    // A wake-up fires: its tool call completes, and the follow-up runs with the list without it.
    assert_eq!(
        connection.prompt_text(&session, "background-wake").await.unwrap(),
        StopReason::EndTurn
    );
    let told = until(&mut received, &session, |update| update == &idle(StopReason::EndTurn)).await;
    assert!(told.contains(&listed(&[tool("wake-2")])), "{told:?}");
    let woke = until(&mut received, &session, |update| update == &idle(StopReason::EndTurn)).await;
    assert_eq!(
        woke,
        [
            Update::ToolCall(ToolCall {
                id: "wake-2".into(),
                status: Some(ToolStatus::Completed),
                capabilities: Some(ToolCapabilities::default()),
                ..ToolCall::default()
            }),
            listed(&[]),
            Update::State(SessionState::Running),
            Update::Message(MessageChunk {
                role: MessageRole::Agent,
                id: Some("wake-2-said".into()),
                text: "Woke up".into(),
                replaces: false,
            }),
            idle(StopReason::EndTurn),
        ]
    );
    // The next prompt is a turn of its own.
    assert_eq!(
        connection.prompt_text(&session, "hello").await.unwrap(),
        StopReason::EndTurn
    );
    connection.stop().await.unwrap();
}

#[tokio::test]
async fn a_sub_agent_has_its_own_background_work_and_stays_listed() {
    let (connection, mut received) = fake_agent(true).await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();
    connection.prompt_text(&session, "background-subagent").await.unwrap();
    let child = SessionId(format!("{session}-child-1"));
    let events = drain(&mut received);
    let about = |id: &SessionId| -> Vec<&Update> {
        events
            .iter()
            .filter(|event| event.session.as_ref() == Some(id))
            .map(|event| &event.update)
            .collect()
    };
    let parent = about(&session);
    assert!(parent.iter().any(
        |update| matches!(update, Update::Subagent(SubagentUpdate { child: announced, .. }) if announced == &child)
    ));
    // Idle, with a terminal of its own running: still listed by its parent.
    assert_eq!(
        backgrounds(&parent.into_iter().cloned().collect::<Vec<_>>()),
        [&listed(&[BackgroundWork::Subagent(child.clone())])]
    );
    // Its own list: none when announced running (mirrored in the announcement), then its
    // terminal, told once (its own state and its parent's mirror say the same).
    assert_eq!(
        lists_of(&events, &child),
        [Some(Vec::new()), Some(vec![terminal("child-term-1")])]
    );

    // Its terminal is stopped naming the child.
    connection.cancel_terminal(&child, "child-term-1").await.unwrap();
    let told = until(&mut received, &child, |update| matches!(update, Update::Terminal(_))).await;
    assert!(matches!(
        &told[..],
        [Update::Terminal(TerminalUpdate {
            exit: Patch::Set(_),
            ..
        })]
    ));
    connection.stop().await.unwrap();
}

#[tokio::test]
async fn an_agent_speaking_v1_has_no_background_work() {
    let (connection, mut received) = fake_agent(false).await;
    assert!(connection.report().deprecated_protocol());
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();
    connection.prompt_text(&session, "hello").await.unwrap();
    drain(&mut received);
    for refused in [
        connection.cancel_tool_call(&session, "call-1").await.unwrap_err(),
        connection.cancel_terminal(&session, "term-1").await.unwrap_err(),
    ] {
        assert!(
            matches!(refused, Error::Failure(AgentFailure::Unsupported { .. })),
            "{refused:?}"
        );
    }
    assert_eq!(drain(&mut received), []);
    connection.stop().await.unwrap();
}

// ----- hand-written agents: the wire exactly -----

/// A v2 agent answering `initialize` and `session/new` (session `s`); every other message goes
/// to `script`, which writes what to send (a `null`: wait for the client's next message). What
/// the client sent is in the log.
async fn scripted<F>(script: F) -> (Connection, mpsc::UnboundedReceiver<Event>, Arc<Mutex<Vec<Value>>>)
where
    F: Fn(&Value, &mut Vec<Value>) + Send + 'static,
{
    let log: Arc<Mutex<Vec<Value>>> = Arc::default();
    let sent = Arc::clone(&log);
    let (client, agent) = tokio::io::duplex(64 * 1024);
    let (agent_reader, mut agent_writer) = tokio::io::split(agent);
    tokio::spawn(async move {
        let mut lines = BufReader::new(agent_reader).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let message: Value = serde_json::from_str(&line).unwrap();
            sent.lock().unwrap().push(message.clone());
            let id = message["id"].clone();
            let mut out = Vec::new();
            match message["method"].as_str() {
                Some("initialize") => out.push(json!({ "jsonrpc": "2.0", "id": id, "result": {
                    "protocolVersion": 2,
                    "info": { "name": "scripted", "version": "1" },
                    "capabilities": { "session": {} },
                } })),
                Some("session/new") => out.push(json!({ "jsonrpc": "2.0", "id": id, "result": { "sessionId": "s" } })),
                _ => script(&message, &mut out),
            }
            for message in out {
                if message.is_null() {
                    if let Ok(Some(line)) = lines.next_line().await {
                        sent.lock().unwrap().push(serde_json::from_str(&line).unwrap());
                    }
                    continue;
                }
                agent_writer.write_all(format!("{message}\n").as_bytes()).await.unwrap();
            }
        }
    });
    let (client_reader, client_writer) = tokio::io::split(client);
    let (events, received) = mpsc::unbounded_channel();
    let connection = Connection::connect(client_reader, client_writer, move |event| {
        let _ = events.send(event);
    })
    .await
    .unwrap();
    (connection, received, log)
}

fn update(update: Value) -> Value {
    let mut message = json!({ "jsonrpc": "2.0", "method": "session/update", "params": { "sessionId": "s" } });
    message["params"]["update"] = update;
    message
}

fn methods(log: &Mutex<Vec<Value>>) -> Vec<String> {
    log.lock()
        .unwrap()
        .iter()
        .filter_map(|message| message["method"].as_str().map(str::to_owned))
        .collect()
}

#[tokio::test]
async fn nothing_is_sent_for_what_does_not_allow_it_and_a_refusal_marks_nothing() {
    let (connection, mut received, log) = scripted(|message, out| {
        let id = message["id"].clone();
        match message["method"].as_str() {
            Some("session/prompt") => {
                out.push(json!({ "jsonrpc": "2.0", "id": id, "result": { "messageId": "u" } }));
                out.push(update(json!({ "sessionUpdate": "state_update", "state": "running" })));
                out.push(update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "a", "status": "in_progress", "capabilities": { "cancel": {} } })));
                // Allowed, then no longer: `null` clears it.
                out.push(update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "b", "status": "in_progress", "capabilities": { "cancel": {} } })));
                out.push(update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "b", "capabilities": null })));
                // An object without `cancel`: none.
                out.push(update(json!({ "sessionUpdate": "terminal_update", "terminalId": "t", "capabilities": {} })));
                out.push(update(json!({ "sessionUpdate": "terminal_update", "terminalId": "u", "capabilities": { "cancel": {} }, "exitStatus": { "exitCode": 1 } })));
                out.push(update(json!({ "sessionUpdate": "state_update", "state": "idle", "stopReason": "end_turn" })));
            }
            // It finished meanwhile: refused.
            Some("tool_call/cancel") => out.push(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32602, "message": "Invalid params" } })),
            _ => {}
        }
    })
    .await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();
    connection.prompt_text(&session, "go").await.unwrap();
    drain(&mut received);

    for refused in [
        connection.cancel_tool_call(&session, "b").await.unwrap_err(),
        connection.cancel_terminal(&session, "t").await.unwrap_err(),
        // Exited: not stopped again.
        connection.cancel_terminal(&session, "u").await.unwrap_err(),
    ] {
        assert!(
            matches!(refused, Error::Failure(AgentFailure::Unsupported { .. })),
            "{refused:?}"
        );
    }
    assert!(!methods(&log).iter().any(|method| method.ends_with("/cancel")));

    // Sent while allowed; the agent's refusal is its error, and nothing is marked.
    let refused = connection.cancel_tool_call(&session, "a").await.unwrap_err();
    assert!(
        matches!(refused, Error::Failure(AgentFailure::Other { code: Some(-32602), .. })),
        "{refused:?}"
    );
    let cancels: Vec<Value> = log
        .lock()
        .unwrap()
        .iter()
        .filter(|message| message["method"] == "tool_call/cancel")
        .map(|message| message["params"].clone())
        .collect();
    assert_eq!(cancels, [json!({ "sessionId": "s", "toolCallId": "a" })]);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(drain(&mut received), []);
    connection.stop().await.unwrap();
}

#[tokio::test]
async fn idle_told_again_before_a_prompts_work_starts_does_not_end_its_turn() {
    let (connection, mut received, _) = scripted(|message, out| {
        let id = message["id"].clone();
        if message["method"] == "session/prompt" {
            let text = message["params"]["prompt"][0]["text"].as_str().unwrap_or_default();
            if text == "first" {
                out.push(json!({ "jsonrpc": "2.0", "id": id, "result": { "messageId": "u-1" } }));
                out.push(update(json!({ "sessionUpdate": "state_update", "state": "running", "background": [] })));
                out.push(update(json!({ "sessionUpdate": "state_update", "state": "idle", "stopReason": "end_turn", "background": [] })));
                return;
            }
            // Inserted; a background item ends before the work starts: idle again, no stop
            // reason, a new list. Then the prompt's work.
            out.push(json!({ "jsonrpc": "2.0", "id": id, "result": { "messageId": "u-2" } }));
            out.push(update(json!({ "sessionUpdate": "state_update", "state": "idle", "background": [] })));
            out.push(update(json!({ "sessionUpdate": "state_update", "state": "running", "background": [] })));
            out.push(update(json!({ "sessionUpdate": "agent_message_chunk", "messageId": "m", "content": { "type": "text", "text": "done" } })));
            out.push(update(json!({ "sessionUpdate": "state_update", "state": "idle", "stopReason": "max_tokens", "background": [] })));
        }
    })
    .await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();
    assert_eq!(
        connection.prompt_text(&session, "first").await.unwrap(),
        StopReason::EndTurn
    );
    // Its own stop reason: not the repeat's.
    assert_eq!(
        connection.prompt_text(&session, "second").await.unwrap(),
        StopReason::MaxTokens
    );
    let told = updates(&mut received, &session);
    assert!(told.iter().any(|update| matches!(update, Update::Message(_))));
    connection.stop().await.unwrap();
}

#[tokio::test]
async fn while_the_list_is_not_known_a_cancelled_turn_marks_no_tool_call() {
    let (connection, mut received, _) = scripted(|message, out| {
        let id = message["id"].clone();
        if message["method"] == "session/prompt" {
            let text = message["params"]["prompt"][0]["text"].as_str().unwrap_or_default();
            out.push(json!({ "jsonrpc": "2.0", "id": id, "result": { "messageId": text } }));
            if text == "first" {
                out.push(update(json!({ "sessionUpdate": "state_update", "state": "running", "background": [] })));
                out.push(update(json!({ "sessionUpdate": "state_update", "state": "idle", "stopReason": "end_turn", "background": [] })));
                return;
            }
            // A list that cannot be read: not reported (never an empty one).
            out.push(update(json!({ "sessionUpdate": "state_update", "state": "running", "background": [{ "type": "tool_call" }] })));
            out.push(update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "w", "status": "in_progress" })));
            out.push(Value::Null);
            out.push(update(json!({ "sessionUpdate": "state_update", "state": "idle", "stopReason": "cancelled" })));
        }
    })
    .await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();
    connection.prompt_text(&session, "first").await.unwrap();
    drain(&mut received);
    let (stop, told) = tokio::join!(connection.prompt_text(&session, "second"), async {
        let mut told = until(&mut received, &session, |update| status(update, "w").is_some()).await;
        connection.cancel(&session).unwrap();
        told.extend(updates(&mut received, &session));
        told
    });
    assert_eq!(stop.unwrap(), StopReason::Cancelled);
    assert!(told.contains(&Update::Background(None)));
    assert!(
        !told
            .iter()
            .any(|update| status(update, "w") == Some(ToolStatus::Cancelled))
    );
    connection.stop().await.unwrap();
}

/// Every event, about any session, until (and with) the first whose update `until` matches; a
/// few seconds at most.
async fn every_event_until(
    received: &mut mpsc::UnboundedReceiver<Event>,
    until: impl Fn(&Update) -> bool,
) -> Vec<Event> {
    let mut seen = Vec::new();
    loop {
        let event = tokio::time::timeout(Duration::from_secs(10), received.recv())
            .await
            .expect("an event in time")
            .expect("the connection lives");
        let done = until(&event.update);
        seen.push(event);
        if done {
            return seen;
        }
    }
}

/// What `session` was told of its background list, in order: its own lists, and those its
/// parent mirrored in an announcement.
fn lists_of(events: &[Event], session: &SessionId) -> Vec<Option<Vec<BackgroundWork>>> {
    events
        .iter()
        .filter_map(|event| match &event.update {
            Update::Background(listed) if event.session.as_ref() == Some(session) => Some(listed.clone()),
            Update::Subagent(SubagentUpdate {
                child,
                background: Some(listed),
                ..
            }) if child == session => Some(Some(listed.clone())),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn a_refused_announcement_mirrors_no_list() {
    let (connection, mut received, _) = scripted(|message, out| {
        let id = message["id"].clone();
        if message["method"] == "session/prompt" {
            let from = |session: &str, update: Value| {
                json!({ "jsonrpc": "2.0", "method": "session/update", "params": { "sessionId": session, "update": update } })
            };
            out.push(json!({ "jsonrpc": "2.0", "id": id, "result": { "messageId": "u" } }));
            let list = json!([{ "type": "subagent", "sessionId": "c" }, { "type": "subagent", "sessionId": "d" }]);
            out.push(update(json!({ "sessionUpdate": "state_update", "state": "running", "background": list })));
            out.push(update(json!({ "sessionUpdate": "subagent_update", "sessionId": "c",
                "state": { "state": "running", "background": [{ "type": "terminal", "terminalId": "ct" }] } })));
            out.push(update(json!({ "sessionUpdate": "subagent_update", "sessionId": "d",
                "state": { "state": "running", "background": [{ "type": "terminal", "terminalId": "dt" }] } })));
            // Child `c` names the root, then its sibling: refused, their lists with them.
            out.push(from("c", json!({ "sessionUpdate": "subagent_update", "sessionId": "s",
                "state": { "state": "idle", "stopReason": "end_turn", "background": [] } })));
            out.push(from("c", json!({ "sessionUpdate": "subagent_update", "sessionId": "d",
                "state": { "state": "idle", "stopReason": "end_turn", "background": [] } })));
            out.push(update(json!({ "sessionUpdate": "agent_message_chunk", "messageId": "m", "content": { "type": "text", "text": "done" } })));
            out.push(Value::Null);
        }
    })
    .await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();
    let prompt = connection.prompt_text(&session, "go");
    let events = tokio::select! {
        _ = prompt => panic!("the turn waits"),
        events = every_event_until(&mut received, |update| matches!(update, Update::Message(_))) => events,
    };
    let (root, sibling) = (SessionId("s".into()), SessionId("d".into()));
    assert!(!lists_of(&events, &root).contains(&Some(Vec::new())), "{events:?}");
    assert!(!lists_of(&events, &sibling).contains(&Some(Vec::new())), "{events:?}");
    // Not given on at all.
    let from_child = SessionId("c".into());
    assert!(
        !events
            .iter()
            .any(|event| event.session.as_ref() == Some(&from_child) && matches!(event.update, Update::Subagent(_))),
        "{events:?}"
    );
    // The children's own lists, as mirrored.
    assert_eq!(lists_of(&events, &sibling), [Some(vec![terminal("dt")])]);
    connection.stop().await.unwrap();
}

fn cancelled(updates: &[Update], id: &str) -> usize {
    updates
        .iter()
        .filter(|update| status(update, id) == Some(ToolStatus::Cancelled))
        .count()
}

#[tokio::test]
async fn a_close_tells_each_tool_call_cancelled_once_and_an_empty_list_not_again() {
    let (connection, mut received, _) = scripted(|message, out| {
        let id = message["id"].clone();
        match message["method"].as_str() {
            Some("session/prompt") if message["params"]["prompt"][0]["text"] == "busy" => {
                out.push(json!({ "jsonrpc": "2.0", "id": id, "result": { "messageId": "u" } }));
                let list = json!([
                    { "type": "tool_call", "toolCallId": "x" },
                    { "type": "terminal", "terminalId": "t" },
                    { "type": "terminal", "terminalId": "t1" },
                    { "type": "terminal", "terminalId": "t2" },
                ]);
                out.push(update(json!({ "sessionUpdate": "state_update", "state": "running", "background": list })));
                // Listed, and showing a listed terminal.
                out.push(update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "x", "status": "in_progress",
                    "content": [{ "type": "terminal", "terminalId": "t" }] })));
                // Showing two listed terminals.
                out.push(update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "y", "status": "in_progress",
                    "content": [{ "type": "terminal", "terminalId": "t1" }, { "type": "terminal", "terminalId": "t2" }] })));
                out.push(update(json!({ "sessionUpdate": "state_update", "state": "idle", "stopReason": "end_turn", "background": list })));
            }
            Some("session/prompt") => {
                out.push(json!({ "jsonrpc": "2.0", "id": id, "result": { "messageId": "u" } }));
                out.push(update(json!({ "sessionUpdate": "state_update", "state": "running", "background": [] })));
                out.push(update(json!({ "sessionUpdate": "state_update", "state": "idle", "stopReason": "end_turn", "background": [] })));
            }
            Some("session/close") => out.push(json!({ "jsonrpc": "2.0", "id": id, "result": {} })),
            _ => {}
        }
    })
    .await;
    let busy = connection.new_session(&std::env::temp_dir()).await.unwrap();
    connection.prompt_text(&busy, "busy").await.unwrap();
    drain(&mut received);
    connection.close_session(&busy).await.unwrap();
    let told = updates(&mut received, &busy);
    assert_eq!((cancelled(&told, "x"), cancelled(&told, "y")), (1, 1), "{told:?}");
    assert_eq!(backgrounds(&told), [&listed(&[])]);

    // Nothing listed: the list is not told empty again.
    let quiet = connection.new_session(&std::env::temp_dir()).await.unwrap();
    connection.prompt_text(&quiet, "quiet").await.unwrap();
    drain(&mut received);
    connection.close_session(&quiet).await.unwrap();
    assert_eq!(updates(&mut received, &quiet), []);
    connection.stop().await.unwrap();
}

#[tokio::test]
async fn stopping_counts_a_session_the_agent_no_longer_knows_as_closed() {
    let (connection, mut received, _) = scripted(|message, out| {
        let id = message["id"].clone();
        match message["method"].as_str() {
            Some("session/prompt") => {
                out.push(json!({ "jsonrpc": "2.0", "id": id, "result": { "messageId": "u" } }));
                let list = json!([{ "type": "tool_call", "toolCallId": "x" }]);
                out.push(update(json!({ "sessionUpdate": "state_update", "state": "running", "background": list })));
                out.push(update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "x", "status": "in_progress" })));
                out.push(update(json!({ "sessionUpdate": "state_update", "state": "idle", "stopReason": "end_turn", "background": list })));
            }
            Some("session/close") => out.push(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32002, "message": "Resource not found" } })),
            _ => {}
        }
    })
    .await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();
    connection.prompt_text(&session, "go").await.unwrap();
    drain(&mut received);
    connection.stop().await.unwrap();
    let told = updates(&mut received, &session);
    assert_eq!(cancelled(&told, "x"), 1, "{told:?}");
    assert_eq!(backgrounds(&told), [&listed(&[])]);
}

#[tokio::test]
async fn a_cancel_while_the_list_is_not_known_leaves_the_turns_tool_calls_to_a_later_cancel() {
    let (connection, mut received, _) = scripted(|message, out| {
        let id = message["id"].clone();
        if message["method"] == "session/prompt" {
            out.push(json!({ "jsonrpc": "2.0", "id": id, "result": { "messageId": "u" } }));
            out.push(update(json!({ "sessionUpdate": "state_update", "state": "running", "background": [] })));
            // A list that cannot be read: not known.
            out.push(update(json!({ "sessionUpdate": "state_update", "state": "running", "background": [{ "type": "tool_call" }] })));
            out.push(update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "w", "status": "in_progress" })));
            out.push(Value::Null);
            // Known again: nothing in the background.
            out.push(update(json!({ "sessionUpdate": "state_update", "state": "running", "background": [] })));
            out.push(Value::Null);
            out.push(update(json!({ "sessionUpdate": "state_update", "state": "idle", "stopReason": "cancelled", "background": [] })));
        }
    })
    .await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();
    let (stop, told) = tokio::join!(connection.prompt_text(&session, "go"), async {
        let mut told = until(&mut received, &session, |update| status(update, "w").is_some()).await;
        connection.cancel(&session).unwrap();
        told.extend(until(&mut received, &session, |update| update == &listed(&[])).await);
        connection.cancel(&session).unwrap();
        told.extend(
            until(&mut received, &session, |update| {
                matches!(update, Update::State(SessionState::Idle { .. }))
            })
            .await,
        );
        told
    });
    assert_eq!(stop.unwrap(), StopReason::Cancelled);
    assert_eq!(cancelled(&told, "w"), 1, "{told:?}");
    connection.stop().await.unwrap();
}
