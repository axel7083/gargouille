//! What only ACP v2 says, from a hand-written v2 agent: whole messages replacing and clearing,
//! content appended to a tool call, `paused`, a permission about a command, the turn failing
//! with its error in the idle state, the echo of the user's own prompt (before or after its
//! answer), the idle state arriving before the prompt's answer; a turn the agent never ends,
//! ended by `stop`, a close or a delete, or the end of its output; patches leaving a field
//! unchanged or clearing it.

use std::time::Duration;

use gargouille_agent::{Connection, Error};
use gargouille_model::agent::{
    AgentFailure, CompactionStatus, Cost, Event, MessageChunk, MessageRole, Patch, PermissionAnswer, PermissionCommand,
    SessionState, StopReason, SummaryContent, ToolCall, ToolContent, ToolStatus, TurnError, Update,
};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;

/// A v2 agent: `initialize` and `session/new` answered; `session/prompt` plays `turn`, which gets
/// the prompt's id and a way to write and to read the client's next message.
async fn agent<F>(turn: F) -> (Connection, mpsc::UnboundedReceiver<Event>)
where
    F: Fn(Value, &mut Vec<Value>) + Send + 'static,
{
    advertising(json!({ "session": {} }), turn).await
}

/// As [`agent`], advertising `capabilities`; `session/close` and `session/delete` answered.
async fn advertising<F>(capabilities: Value, turn: F) -> (Connection, mpsc::UnboundedReceiver<Event>)
where
    F: Fn(Value, &mut Vec<Value>) + Send + 'static,
{
    let (client, agent) = tokio::io::duplex(64 * 1024);
    let (agent_reader, mut agent_writer) = tokio::io::split(agent);
    tokio::spawn(async move {
        let mut lines = BufReader::new(agent_reader).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let message: Value = serde_json::from_str(&line).unwrap();
            let id = message["id"].clone();
            let mut out = Vec::new();
            match message["method"].as_str() {
                Some("initialize") => out.push(json!({ "jsonrpc": "2.0", "id": id, "result": {
                    "protocolVersion": 2,
                    "info": { "name": "scripted", "version": "1" },
                    "capabilities": capabilities,
                } })),
                Some("session/new") => out.push(json!({ "jsonrpc": "2.0", "id": id, "result": { "sessionId": "s" } })),
                Some("session/prompt") => turn(id, &mut out),
                Some("session/close" | "session/delete") => {
                    out.push(json!({ "jsonrpc": "2.0", "id": id, "result": {} }));
                }
                _ => {}
            }
            for message in out {
                // A `null` stands for: wait for the client's next message.
                if message.is_null() {
                    let _ = lines.next_line().await;
                    continue;
                }
                // `"hang up"`: its output ends.
                if message == "hang up" {
                    return;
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
    (connection, received)
}

fn update(update: Value) -> Value {
    let mut message = json!({ "jsonrpc": "2.0", "method": "session/update", "params": { "sessionId": "s" } });
    message["params"]["update"] = update;
    message
}

fn text(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

fn message(role: MessageRole, id: &str, text: &str, replaces: bool) -> Update {
    Update::Message(MessageChunk {
        role,
        id: Some(id.into()),
        text: text.into(),
        replaces,
    })
}

#[tokio::test]
#[allow(clippy::too_many_lines, reason = "one scripted turn and what it gives")]
async fn v2_shapes_reach_the_model() {
    let (connection, mut received) = agent(|id, out| {
        // The echo of the prompt before its answer: held, then dropped as the client's own.
        out.push(update(json!({ "sessionUpdate": "user_message", "messageId": "u-1", "content": [text("hi")] })));
        out.push(json!({ "jsonrpc": "2.0", "id": id, "result": { "messageId": "u-1" } }));
        out.push(update(json!({ "sessionUpdate": "state_update", "state": "running" })));
        out.push(update(json!({ "sessionUpdate": "agent_message", "messageId": "m-1", "content": [text("A")] })));
        out.push(update(json!({ "sessionUpdate": "agent_message_chunk", "messageId": "m-1", "content": text("B") })));
        out.push(update(json!({ "sessionUpdate": "agent_message", "messageId": "m-1", "content": [text("C"), text("D")] })));
        out.push(update(json!({ "sessionUpdate": "agent_thought", "messageId": "m-1", "content": null })));
        out.push(update(json!({ "sessionUpdate": "agent_message", "messageId": "m-1" })));
        // Another's message: given on.
        out.push(update(json!({ "sessionUpdate": "user_message", "messageId": "u-9", "content": [text("other")] })));
        out.push(update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t-1", "title": "Build", "status": "in_progress", "content": [{ "type": "content", "content": text("x") }] })));
        out.push(update(json!({ "sessionUpdate": "tool_call_content_chunk", "toolCallId": "t-1", "content": { "type": "content", "content": text("y") } })));
        out.push(update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t-1", "status": "paused" })));
        out.push(json!({ "jsonrpc": "2.0", "id": "ask", "method": "session/request_permission", "params": {
            "sessionId": "s",
            "title": "Run the tests?",
            "description": "A minute.",
            "subject": { "type": "command", "command": "cargo test", "cwd": "/w", "toolCallId": "t-1" },
            "options": [{ "optionId": "ok", "name": "Allow", "kind": "allow_once" }],
        } }));
        out.push(update(json!({ "sessionUpdate": "state_update", "state": "requires_action" })));
        out.push(Value::Null);
        out.push(update(json!({ "sessionUpdate": "state_update", "state": "running" })));
        out.push(update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t-1", "status": "cancelled" })));
        out.push(update(json!({ "sessionUpdate": "state_update", "state": "idle", "stopReason": "error", "error": { "code": 42, "message": "boom" } })));
    })
    .await;
    assert_eq!(connection.report().protocol_version, 2);
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();

    let mut seen = Vec::new();
    let (result, ()) = tokio::join!(connection.prompt_text(&session, "hi"), async {
        loop {
            let event = received.recv().await.unwrap();
            seen.push(event.update.clone());
            if let Update::PermissionRequested(request) = event.update {
                assert_eq!(request.title.as_deref(), Some("Run the tests?"));
                assert_eq!(request.description.as_deref(), Some("A minute."));
                assert_eq!(request.tool_call, None);
                assert_eq!(
                    request.command,
                    Some(Box::new(PermissionCommand {
                        command: "cargo test".into(),
                        cwd: "/w".into(),
                        tool_call: Some("t-1".into()),
                        terminal: None,
                    }))
                );
                connection
                    .answer_permission(request.id, PermissionAnswer::Selected("ok".into()))
                    .unwrap();
                break;
            }
        }
    });

    assert!(
        matches!(&result, Err(Error::Failure(AgentFailure::Other { code: Some(42), message })) if message == "boom"),
        "{result:?}"
    );
    // Request ids are the process's: compared apart.
    seen.extend(std::iter::from_fn(|| {
        received.try_recv().ok().map(|event| event.update)
    }));
    let updates: Vec<Update> = seen
        .into_iter()
        .filter(|update| !matches!(update, Update::PermissionRequested(_)))
        .map(|update| match update {
            Update::RequestClosed { why, .. } => Update::RequestClosed {
                id: gargouille_model::agent::RequestId(0),
                why,
            },
            Update::RequestAnswered { answer, .. } => Update::RequestAnswered {
                id: gargouille_model::agent::RequestId(0),
                answer,
            },
            update => update,
        })
        .collect();
    let text_of = |id: &str| ToolContent::Text(id.into());
    assert_eq!(
        updates,
        [
            Update::State(SessionState::Running),
            message(MessageRole::Agent, "m-1", "A", true),
            message(MessageRole::Agent, "m-1", "B", false),
            message(MessageRole::Agent, "m-1", "CD", true),
            message(MessageRole::Thought, "m-1", "", true),
            message(MessageRole::Agent, "m-1", "", false),
            message(MessageRole::User, "u-9", "other", true),
            Update::ToolCall(ToolCall {
                id: "t-1".into(),
                title: Some("Build".into()),
                status: Some(ToolStatus::InProgress),
                content: Some(vec![text_of("x")]),
                ..ToolCall::default()
            }),
            Update::ToolCall(ToolCall {
                id: "t-1".into(),
                appended: vec![text_of("y")],
                ..ToolCall::default()
            }),
            Update::ToolCall(ToolCall {
                id: "t-1".into(),
                status: Some(ToolStatus::Paused),
                ..ToolCall::default()
            }),
            Update::State(SessionState::RequiresAction),
            Update::RequestAnswered {
                id: gargouille_model::agent::RequestId(0),
                answer: gargouille_model::agent::RequestAnswer::Permission(PermissionAnswer::Selected("ok".into())),
            },
            Update::RequestClosed {
                id: gargouille_model::agent::RequestId(0),
                why: gargouille_model::agent::CloseReason::Answered,
            },
            Update::State(SessionState::Running),
            Update::ToolCall(ToolCall {
                id: "t-1".into(),
                status: Some(ToolStatus::Cancelled),
                ..ToolCall::default()
            }),
            Update::State(SessionState::Idle {
                stop_reason: StopReason::Error,
                error: Some(TurnError {
                    code: 42,
                    message: "boom".into(),
                }),
            }),
        ]
    );
}

#[tokio::test]
async fn a_turn_ending_before_its_prompts_answer_ends_then_and_its_echo_after_the_answer_is_dropped() {
    let (connection, mut received) = agent(|id, out| {
        out.push(update(json!({ "sessionUpdate": "state_update", "state": "running" })));
        out.push(update(
            json!({ "sessionUpdate": "agent_message_chunk", "messageId": "m-1", "content": text("done") }),
        ));
        out.push(update(json!({ "sessionUpdate": "state_update", "state": "idle" })));
        out.push(json!({ "jsonrpc": "2.0", "id": id, "result": { "messageId": "u-1" } }));
        out.push(update(
            json!({ "sessionUpdate": "user_message_chunk", "messageId": "u-1", "content": text("hi") }),
        ));
    })
    .await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();

    // No stop reason: the agent did not say.
    assert_eq!(connection.prompt_text(&session, "hi").await.unwrap(), StopReason::Other);
    // The echo, after: dropped too. A second prompt shows nothing of it.
    assert_eq!(connection.prompt_text(&session, "hi").await.unwrap(), StopReason::Other);
    let updates: Vec<Update> = std::iter::from_fn(|| received.try_recv().ok().map(|event| event.update)).collect();
    assert!(
        !updates.iter().any(|update| matches!(
            update,
            Update::Message(MessageChunk {
                role: MessageRole::User,
                ..
            })
        )),
        "{updates:?}"
    );
    assert_eq!(
        updates[..3],
        [
            Update::State(SessionState::Running),
            message(MessageRole::Agent, "m-1", "done", false),
            Update::State(SessionState::Idle {
                stop_reason: StopReason::Other,
                error: None,
            }),
        ]
    );
}

/// A turn the agent answered and told running, then never ends.
fn never_ending(id: Value, out: &mut Vec<Value>) {
    let mut answer = json!({ "jsonrpc": "2.0", "result": { "messageId": "u-1" } });
    answer["id"] = id;
    out.push(answer);
    out.push(update(json!({ "sessionUpdate": "state_update", "state": "running" })));
}

/// Waits for the turn of `prompt` to be told running, then does `then`; the prompt's result.
async fn running_then<T>(
    prompt: impl Future<Output = gargouille_agent::Result<StopReason>>,
    received: &mut mpsc::UnboundedReceiver<Event>,
    then: impl Future<Output = T>,
) -> gargouille_agent::Result<StopReason> {
    let turn = tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(prompt, async {
            while received.recv().await.unwrap().update != Update::State(SessionState::Running) {}
            then.await
        })
    })
    .await;
    turn.expect("the turn ends").0
}

#[tokio::test]
async fn stopping_ends_a_turn_the_agent_never_ends() {
    // No `session`: nothing closed, the connection ends.
    let (connection, mut received) = advertising(json!({}), never_ending).await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();

    let result = running_then(connection.prompt_text(&session, "hi"), &mut received, connection.stop()).await;

    assert!(matches!(result, Err(Error::Stopped)), "{result:?}");
    let updates: Vec<Update> = std::iter::from_fn(|| received.try_recv().ok().map(|event| event.update)).collect();
    assert_eq!(
        updates,
        [Update::State(SessionState::Idle {
            stop_reason: StopReason::Error,
            error: None,
        })]
    );
}

#[tokio::test]
async fn closing_or_deleting_a_session_ends_its_turn() {
    for delete in [false, true] {
        let (connection, mut received) = advertising(json!({ "session": { "delete": {} } }), never_ending).await;
        let session = connection.new_session(&std::env::temp_dir()).await.unwrap();

        let result = running_then(connection.prompt_text(&session, "hi"), &mut received, async {
            if delete {
                connection.delete_session(&session).await.unwrap();
            } else {
                connection.close_session(&session).await.unwrap();
            }
        })
        .await;

        assert_eq!(result.unwrap(), StopReason::Cancelled, "delete: {delete}");
    }
}

#[tokio::test]
async fn an_agent_ending_its_output_ends_the_turn() {
    // The agent's output ends after `running`: the turn ends, the connection stopped.
    let (connection, mut received) = agent(|id, out| {
        never_ending(id, out);
        out.push(json!("hang up"));
    })
    .await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();

    let result = tokio::time::timeout(Duration::from_secs(10), connection.prompt_text(&session, "hi"))
        .await
        .expect("the turn ends");

    assert!(matches!(result, Err(Error::Stopped)), "{result:?}");
    let updates: Vec<Update> = std::iter::from_fn(|| received.try_recv().ok().map(|event| event.update)).collect();
    assert_eq!(
        updates.last(),
        Some(&Update::State(SessionState::Idle {
            stop_reason: StopReason::Error,
            error: None,
        }))
    );
}

/// Patches: a field left out is unchanged, `null` clears it.
#[tokio::test]
async fn patches_leave_what_they_leave_out_and_clear_what_they_null() {
    let (connection, mut received) = agent(|id, out| {
        out.push(json!({ "jsonrpc": "2.0", "id": id, "result": { "messageId": "u-1" } }));
        out.push(update(json!({ "sessionUpdate": "state_update", "state": "running" })));
        out.push(update(json!({ "sessionUpdate": "compaction_update", "compactionId": "c", "status": "completed" })));
        out.push(update(json!({ "sessionUpdate": "compaction_update", "compactionId": "c", "summary": [text("kept")] })));
        out.push(update(json!({ "sessionUpdate": "compaction_update", "compactionId": "c", "status": null })));
        out.push(update(json!({ "sessionUpdate": "usage_update", "used": 1, "size": 9, "cost": { "amount": 0.5, "currency": "USD" } })));
        out.push(update(json!({ "sessionUpdate": "usage_update", "used": 2, "size": 9 })));
        out.push(update(json!({ "sessionUpdate": "usage_update", "used": 3, "size": 9, "cost": null })));
        out.push(update(json!({ "sessionUpdate": "state_update", "state": "idle", "stopReason": "end_turn" })));
    })
    .await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();

    connection.prompt_text(&session, "hi").await.unwrap();

    let updates: Vec<Update> = std::iter::from_fn(|| received.try_recv().ok().map(|event| event.update))
        .filter(|update| matches!(update, Update::Compaction { .. } | Update::Usage { .. }))
        .collect();
    let compaction = |status: Option<CompactionStatus>, summary: Patch<Vec<SummaryContent>>| Update::Compaction {
        id: "c".into(),
        status,
        summary,
        error: Patch::Unchanged,
    };
    let usage = |used: u64, cost: Patch<Cost>| Update::Usage { used, size: 9, cost };
    assert_eq!(
        updates,
        [
            compaction(Some(CompactionStatus::Completed), Patch::Unchanged),
            compaction(None, Patch::Set(vec![SummaryContent::Text("kept".into())])),
            // No status to clear: unchanged.
            compaction(None, Patch::Unchanged),
            usage(
                1,
                Patch::Set(Cost {
                    amount: 0.5,
                    currency: "USD".into()
                })
            ),
            usage(2, Patch::Unchanged),
            usage(3, Patch::Cleared),
        ]
    );
}
