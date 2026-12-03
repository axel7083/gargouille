//! A connection against the fake agent: in-process through a pipe, and as a process.

#[path = "../src/bin/fake-agent/agent.rs"]
mod fake;

use std::sync::{Arc, Mutex};

use gargouille_agent::{AgentCommand, Connection, Error};
use gargouille_model::agent::{
    Event, MessageChunk, MessageRole, Plan, PlanEntry, PlanPriority, PlanStatus, SessionState, StopReason, ToolCall,
    ToolKind, ToolStatus, Update,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;

/// A connection to the fake agent running in this process, and what it streams.
async fn in_process(options: fake::Options) -> (gargouille_agent::Result<Connection>, mpsc::UnboundedReceiver<Event>) {
    let (client, agent) = tokio::io::duplex(64 * 1024);
    let (agent_reader, agent_writer) = tokio::io::split(agent);
    tokio::spawn(fake::serve(agent_reader, agent_writer, options));
    let (client_reader, client_writer) = tokio::io::split(client);
    let (events, received) = mpsc::unbounded_channel();
    let connection = Connection::connect(client_reader, client_writer, move |event| {
        let _ = events.send(event);
    })
    .await;
    (connection, received)
}

async fn connected() -> (Connection, mpsc::UnboundedReceiver<Event>) {
    let (connection, received) = in_process(fake::Options::default()).await;
    (connection.unwrap(), received)
}

fn drain(received: &mut mpsc::UnboundedReceiver<Event>) -> Vec<Update> {
    std::iter::from_fn(|| received.try_recv().ok().map(|event| event.update)).collect()
}

fn said(updates: &[Update]) -> String {
    updates
        .iter()
        .filter_map(|update| match update {
            Update::Message(MessageChunk {
                role: MessageRole::Agent,
                text,
                ..
            }) => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn agent_says(text: &str) -> Update {
    Update::Message(MessageChunk {
        role: MessageRole::Agent,
        id: Some("msg-1".into()),
        text: text.into(),
    })
}

fn plan(status: PlanStatus) -> Update {
    Update::Plan {
        id: "plan-1".into(),
        plan: Plan::Items(vec![PlanEntry {
            content: "Read the issue".into(),
            priority: PlanPriority::High,
            status,
        }]),
    }
}

fn idle(stop_reason: StopReason) -> Update {
    Update::State(SessionState::Idle { stop_reason })
}

#[tokio::test]
async fn a_prompt_streams_its_updates_between_running_and_idle() {
    let (connection, mut received) = connected().await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();

    let stop = connection.prompt(&session, "hello").await.unwrap();

    assert_eq!(stop, StopReason::EndTurn);
    // Every update arrived before the turn ended.
    let events: Vec<Event> = std::iter::from_fn(|| received.try_recv().ok()).collect();
    assert!(events.iter().all(|event| event.session == session));
    let updates: Vec<Update> = events.into_iter().map(|event| event.update).collect();
    assert_eq!(
        updates,
        [
            Update::State(SessionState::Running),
            agent_says("Hello, "),
            agent_says("world"),
            plan(PlanStatus::InProgress),
            Update::ToolCall(ToolCall {
                id: "call-1".into(),
                title: Some("Read the issue".into()),
                kind: Some(ToolKind::Read),
                status: Some(ToolStatus::InProgress),
            }),
            Update::ToolCall(ToolCall {
                id: "call-1".into(),
                title: None,
                kind: None,
                status: Some(ToolStatus::Completed),
            }),
            plan(PlanStatus::Completed),
            idle(StopReason::EndTurn),
        ]
    );
}

#[tokio::test]
async fn a_failed_prompt_ends_the_turn_with_an_error() {
    let (connection, mut received) = connected().await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();

    let result = connection.prompt(&session, "fail").await;

    assert!(matches!(result, Err(Error::Agent(_))), "{result:?}");
    assert_eq!(
        drain(&mut received),
        [Update::State(SessionState::Running), idle(StopReason::Error)]
    );
}

#[tokio::test]
async fn cancelling_a_turn_ends_it_as_cancelled() {
    let (connection, mut received) = connected().await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();

    let (stop, ()) = tokio::join!(connection.prompt(&session, "wait"), async {
        // After the prompt went out: the agent may or may not be waiting yet, either is a turn.
        tokio::task::yield_now().await;
        connection.cancel(&session).unwrap();
    });

    assert_eq!(stop.unwrap(), StopReason::Cancelled);
    // What the agent sent after the cancel still arrived.
    let updates = drain(&mut received);
    assert_eq!(said(&updates), "late");
    assert_eq!(updates.last(), Some(&idle(StopReason::Cancelled)));
}

#[tokio::test]
async fn a_permission_request_is_cancelled_never_approved() {
    let (connection, mut received) = connected().await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();

    let stop = connection.prompt(&session, "permission").await.unwrap();

    assert_eq!(stop, StopReason::EndTurn);
    assert_eq!(said(&drain(&mut received)), "cancelled");
}

#[tokio::test]
async fn an_unknown_update_is_other_and_the_session_goes_on() {
    let (connection, mut received) = connected().await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();

    connection.prompt(&session, "future").await.unwrap();

    let updates = drain(&mut received);
    assert_eq!(updates[1], Update::Other);
    assert_eq!(said(&updates), "still here");
}

#[tokio::test]
async fn the_agent_learns_who_the_client_is_and_that_it_takes_plans_only() {
    let (connection, mut received) = connected().await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();

    connection.prompt(&session, "client").await.unwrap();

    let said = said(&drain(&mut received));
    let (info, capabilities) = said.split_once('\n').unwrap();
    assert_eq!(info, format!("gargouille {} Gargouille", env!("CARGO_PKG_VERSION")));
    let capabilities: serde_json::Value = serde_json::from_str(capabilities).unwrap();
    assert_eq!(capabilities["plan"], serde_json::json!({}));
    for (name, value) in capabilities.as_object().unwrap() {
        assert!(name == "plan" || !advertised(value), "{name} is advertised: {value}");
    }
}

/// A capability is advertised by `true`, or by an object present: `{}`, or one with a capability
/// advertised (`fs`, `auth` group flags).
fn advertised(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Bool(flag) => *flag,
        serde_json::Value::Object(fields) => fields.is_empty() || fields.values().any(advertised),
        _ => false,
    }
}

/// An agent answering `initialize` with `version`, by hand: the SDK's agent only speaks v1.
async fn agent_answering_version(version: u16) -> gargouille_agent::Result<Connection> {
    let (client, agent) = tokio::io::duplex(64 * 1024);
    let (agent_reader, mut agent_writer) = tokio::io::split(agent);
    tokio::spawn(async move {
        let mut lines = BufReader::new(agent_reader).lines();
        let request: serde_json::Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(request["method"], "initialize");
        let response = serde_json::json!({
            "jsonrpc": "2.0",
            "id": request["id"],
            "result": { "protocolVersion": version, "agentCapabilities": {} },
        });
        agent_writer
            .write_all(format!("{response}\n").as_bytes())
            .await
            .unwrap();
        // Holds the pipe open: the client ends the connection.
        while let Ok(Some(_)) = lines.next_line().await {}
    });
    let (client_reader, client_writer) = tokio::io::split(client);
    Connection::connect(client_reader, client_writer, |_| {}).await
}

#[tokio::test]
async fn another_protocol_version_is_refused() {
    for version in [0, 2, 3] {
        let error = agent_answering_version(version).await.unwrap_err();

        assert!(matches!(error, Error::Version(_)), "{error:?}");
        assert!(error.to_string().contains(&version.to_string()), "{error}");
    }
}

#[tokio::test]
async fn stopping_closes_the_sessions_of_an_agent_that_can() {
    let closed = Arc::new(Mutex::new(Vec::new()));
    let (connection, _received) = in_process(fake::Options {
        closed: Some(Arc::clone(&closed)),
    })
    .await;
    let connection = connection.unwrap();
    assert!(connection.capabilities().close_session);
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();

    connection.stop().await.unwrap();

    assert_eq!(*closed.lock().unwrap(), std::slice::from_ref(&session.0));
    assert!(matches!(
        connection.prompt(&session, "hello").await,
        Err(Error::Stopped)
    ));
}

// ----- the agent as a process -----

fn fake_agent() -> AgentCommand {
    AgentCommand {
        program: env!("CARGO_BIN_EXE_fake-agent").into(),
        args: Vec::new(),
        env: Vec::new(),
    }
}

/// The fake agent as a process, its process id and the id of the process it started.
async fn agent_with_a_child() -> (Connection, String, String) {
    let folder = std::env::temp_dir();
    let (events, mut received) = mpsc::unbounded_channel();
    let connection = Connection::spawn(&fake_agent(), &folder, move |event| {
        let _ = events.send(event);
    })
    .await
    .unwrap();
    let session = connection.new_session(&folder).await.unwrap();
    assert_eq!(connection.prompt(&session, "hello").await.unwrap(), StopReason::EndTurn);
    assert_eq!(said(&drain(&mut received)), "Hello, world");
    connection.prompt(&session, "pid").await.unwrap();
    let pid = said(&drain(&mut received));
    connection.prompt(&session, "spawn").await.unwrap();
    let child = said(&drain(&mut received));
    #[cfg(target_os = "linux")]
    assert!(!ended(&child), "the child runs");
    (connection, pid, child)
}

/// Whether the process ended. A zombie ended too: only its parent's wait is missing.
#[cfg(target_os = "linux")]
fn ended(pid: &str) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).map_or(true, |stat| {
        stat.rsplit_once(')')
            .is_some_and(|(_, rest)| matches!(rest.trim_start().chars().next(), Some('Z' | 'X')))
    })
}

/// Waits up to five seconds for the processes to end.
#[cfg(target_os = "linux")]
async fn all_ended(pids: &[&str]) -> bool {
    for _ in 0..250 {
        if pids.iter().all(|pid| ended(pid)) {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    false
}

#[tokio::test]
async fn stopping_an_agent_ends_it_and_the_processes_it_started() {
    let (connection, pid, child) = agent_with_a_child().await;

    connection.stop().await.unwrap();

    assert!(matches!(
        connection.new_session(&std::env::temp_dir()).await,
        Err(Error::Stopped)
    ));
    #[cfg(target_os = "linux")]
    assert!(
        all_ended(&[&pid, &child]).await,
        "the agent {pid} and its child {child} ended"
    );
    #[cfg(not(target_os = "linux"))]
    let _ = (pid, child);
}

#[tokio::test]
async fn dropping_a_connection_ends_the_agent_and_the_processes_it_started() {
    let (connection, pid, child) = agent_with_a_child().await;

    drop(connection);

    #[cfg(target_os = "linux")]
    assert!(
        all_ended(&[&pid, &child]).await,
        "the agent {pid} and its child {child} ended"
    );
    #[cfg(not(target_os = "linux"))]
    let _ = (pid, child);
}

#[tokio::test]
async fn a_missing_program_does_not_start() {
    let command = AgentCommand {
        program: "gargouille-no-such-agent".into(),
        args: Vec::new(),
        env: Vec::new(),
    };
    let result = Connection::spawn(&command, &std::env::temp_dir(), |_| {}).await;
    assert!(matches!(result, Err(Error::Spawn { .. })));
}
