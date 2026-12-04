//! The tests of `agent.rs`, against the fake agent speaking ACP v2 (`--protocol 2`): the same
//! behaviour through the v2 adapter.

/// The fake agent speaks v2 too.
const OVER_V2: bool = true;

#[path = "agent.rs"]
mod suite;

// ----- negotiation: the client always asks for v2 -----

#[path = "../src/bin/fake-agent/agent.rs"]
#[allow(
    dead_code,
    clippy::duplicate_mod,
    reason = "the suite has its own copy, private to it; this one serves the negotiation"
)]
mod fake;

use gargouille_agent::{Connection, Error};
use gargouille_model::agent::{AgentFailure, Event, MessageChunk, MessageRole, StopReason, Update};
use tokio::sync::mpsc;

/// A connection asking for v2 to the fake agent speaking `speaks`.
async fn asking_v2(speaks: fake::Speaks) -> (gargouille_agent::Result<Connection>, mpsc::UnboundedReceiver<Event>) {
    let (client, agent) = tokio::io::duplex(64 * 1024);
    let (agent_reader, agent_writer) = tokio::io::split(agent);
    let options = fake::Options {
        speaks,
        ..fake::Options::default()
    };
    tokio::spawn(fake::serve(agent_reader, agent_writer, options));
    let (client_reader, client_writer) = tokio::io::split(client);
    let (events, received) = mpsc::unbounded_channel();
    let connection = Connection::connect(client_reader, client_writer, move |event| {
        let _ = events.send(event);
    })
    .await;
    (connection, received)
}

/// What the agent said to `prompt`, over `connection`.
async fn says(connection: &Connection, received: &mut mpsc::UnboundedReceiver<Event>, prompt: &str) -> String {
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();
    assert_eq!(
        connection.prompt_text(&session, prompt).await.unwrap(),
        StopReason::EndTurn
    );
    std::iter::from_fn(|| received.try_recv().ok())
        .filter_map(|event| match event.update {
            Update::Message(MessageChunk {
                role: MessageRole::Agent,
                text,
                ..
            }) => Some(text),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn an_agent_answering_2_is_spoken_to_in_v2() {
    let (connection, mut received) = asking_v2(fake::Speaks::V1AndV2).await;
    let connection = connection.unwrap();
    assert_eq!(connection.report().protocol_version, 2);
    assert!(!connection.report().deprecated_protocol());
    assert_eq!(says(&connection, &mut received, "hello").await, "Hello, world");
}

#[tokio::test]
async fn an_agent_answering_1_is_spoken_to_in_v1_on_the_same_connection() {
    let (connection, mut received) = asking_v2(fake::Speaks::V1).await;
    let connection = connection.unwrap();
    assert_eq!(connection.report().protocol_version, 1);
    // Deprecated: the app can tell the user.
    assert!(connection.report().deprecated_protocol());
    assert_eq!(says(&connection, &mut received, "hello").await, "Hello, world");
    // `initialize` repeated in v1: the agent knows what v1 has words for and v2 needs none for.
    let client = says(&connection, &mut received, "client").await;
    assert!(client.contains(r#""elicitation":{"form":{}}"#), "{client}");
    assert!(client.contains(r#""subagents":{}"#), "{client}");
    assert!(client.contains(r#""plan":{}"#), "{client}");
}

#[tokio::test]
async fn an_agent_answering_another_version_or_refusing_is_unsupported() {
    let three = serde_json::json!({ "result": {
        "protocolVersion": 3,
        "info": { "name": "future", "version": "9" },
        "capabilities": {},
    } });
    let (connection, _) = asking_v2(fake::Speaks::Answers(three)).await;
    let error = connection.unwrap_err();
    assert!(
        matches!(error, Error::Failure(AgentFailure::UnsupportedVersion { .. })),
        "{error:?}"
    );

    let refused = serde_json::json!({ "error": {
        "code": -32022,
        "message": "Unsupported protocol version",
        "data": { "requested": 2, "supported": [3] },
    } });
    let (connection, _) = asking_v2(fake::Speaks::Answers(refused)).await;
    let error = connection.unwrap_err();
    assert!(
        matches!(error, Error::Failure(AgentFailure::UnsupportedVersion { .. })),
        "{error:?}"
    );
}

/// An agent answering `initialize` with `answer`, then hanging up at once: its output ends right
/// after the answer.
async fn answering_then_exiting(answer: serde_json::Value) -> gargouille_agent::Result<Connection> {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    let (client, agent) = tokio::io::duplex(64 * 1024);
    tokio::spawn(async move {
        let (reader, mut writer) = tokio::io::split(agent);
        let mut lines = BufReader::new(reader).lines();
        let Ok(Some(line)) = lines.next_line().await else {
            return;
        };
        let request: serde_json::Value = serde_json::from_str(&line).unwrap();
        let mut response = serde_json::json!({ "jsonrpc": "2.0", "id": request["id"] });
        response
            .as_object_mut()
            .unwrap()
            .extend(answer.as_object().unwrap().clone());
        writer.write_all(format!("{response}\n").as_bytes()).await.unwrap();
        writer.flush().await.unwrap();
        // Both halves dropped: the client reads the end of the output.
    });
    let (client_reader, client_writer) = tokio::io::split(client);
    Connection::connect(client_reader, client_writer, |_| {}).await
}

#[tokio::test]
async fn an_agent_refusing_the_version_then_exiting_is_unsupported() {
    let three = serde_json::json!({ "result": {
        "protocolVersion": 3,
        "info": { "name": "future", "version": "9" },
        "capabilities": {},
    } });
    let refused = serde_json::json!({ "error": {
        "code": -32022,
        "message": "Unsupported protocol version",
        "data": { "requested": 2, "supported": [3] },
    } });
    // The end of the output follows the answer at once, every time.
    for _ in 0..20 {
        for answer in [&three, &refused] {
            let error = answering_then_exiting(answer.clone()).await.unwrap_err();
            assert!(
                matches!(error, Error::Failure(AgentFailure::UnsupportedVersion { .. })),
                "{answer}: {error:?}"
            );
        }
    }
}
