//! What goes into a prompt, against the fake agent in-process: every kind of block sent and
//! received exactly (binary data through base64), and a prompt refused before anything is sent
//! when it holds what the agent did not advertise, what ACP does not allow, or too much.

#[path = "../src/bin/fake-agent/agent.rs"]
#[allow(dead_code, reason = "the fake agent's other options are for other tests")]
mod fake;

/// Whether the fake agent speaks v2 too (else v1 only: the client falls back to v1); the suite of `prompt_v2.rs` speaks it.
#[allow(dead_code, reason = "included by the v2 suite, which has its own")]
const OVER_V2: bool = false;

use gargouille_agent::{Connection, Error};
use gargouille_model::agent::{
    Data, Event, MAX_BLOCK_BYTES, MessageChunk, MessageRole, PromptContent, PromptError, PromptKind, ResourceBody,
    SessionId, SessionState, StopReason, Unsupported, Update,
};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;

async fn connected(takes: fake::Takes) -> (Connection, SessionId, mpsc::UnboundedReceiver<Event>) {
    let (client, agent) = tokio::io::duplex(64 * 1024);
    let (agent_reader, agent_writer) = tokio::io::split(agent);
    let options = fake::Options {
        prompt: takes,
        ..fake::Options::default()
    };
    tokio::spawn(fake::serve(
        agent_reader,
        agent_writer,
        options.speaking_v2(crate::OVER_V2),
    ));
    let (client_reader, client_writer) = tokio::io::split(client);
    let (events, received) = mpsc::unbounded_channel();
    let connection = Connection::connect(client_reader, client_writer, move |event| {
        let _ = events.send(event);
    })
    .await
    .unwrap();
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();
    (connection, session, received)
}

const ALL: fake::Takes = fake::Takes {
    image: true,
    audio: true,
    embedded_context: true,
};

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

/// Every byte value, and more: what base64 must carry exactly.
fn bytes(len: usize, seed: u8) -> Vec<u8> {
    (0..=u8::MAX)
        .cycle()
        .take(len)
        .map(|byte| byte.wrapping_mul(31).wrapping_add(seed))
        .collect()
}

fn image(data: Vec<u8>) -> PromptContent {
    PromptContent::Image {
        data: data.into(),
        mime_type: "image/png".into(),
        uri: None,
    }
}

fn data(bytes: &[u8]) -> Value {
    json!({ "bytes": bytes.len(), "fnv": fake::fnv(bytes) })
}

/// What the fake agent received, as it says it ([`fake::content_said`]).
async fn received(
    connection: &Connection,
    session: &SessionId,
    events: &mut mpsc::UnboundedReceiver<Event>,
    prompt: &[PromptContent],
) -> Value {
    let stop = connection.prompt(session, prompt).await.unwrap();
    assert_eq!(stop, StopReason::EndTurn);
    serde_json::from_str(&said(&drain(events))).unwrap()
}

#[tokio::test]
async fn every_kind_of_block_is_sent_and_received_exactly() {
    let (connection, session, mut events) = connected(ALL).await;
    let (picture, sound, blob) = (bytes(1000, 7), bytes(777, 3), bytes(256, 0));
    let prompt = [
        PromptContent::Text("content".into()),
        PromptContent::ResourceLink {
            uri: "file:///work/widget/README.md".into(),
            name: "README.md".into(),
            mime_type: Some("text/markdown".into()),
            title: Some("Read me".into()),
            description: Some("What the widget is".into()),
            size: Some(1234),
        },
        PromptContent::Image {
            data: picture.clone().into(),
            mime_type: "image/png".into(),
            uri: Some("file:///work/widget/screenshot.png".into()),
        },
        PromptContent::Audio {
            data: sound.clone().into(),
            mime_type: "audio/wav".into(),
        },
        PromptContent::Resource {
            uri: "https://github.com/acme/widget/issues/12".into(),
            mime_type: Some("text/markdown".into()),
            body: ResourceBody::Text("# It breaks\n\nWhen…".into()),
        },
        PromptContent::Resource {
            uri: "file:///work/widget/logo.bin".into(),
            mime_type: None,
            body: ResourceBody::Blob(blob.clone().into()),
        },
        PromptContent::Text("/review".into()),
    ];

    let said = received(&connection, &session, &mut events, &prompt).await;

    assert_eq!(
        said,
        json!([
            { "type": "text", "text": "content" },
            {
                "type": "resource_link",
                "uri": "file:///work/widget/README.md",
                "name": "README.md",
                "mimeType": "text/markdown",
                "title": "Read me",
                "description": "What the widget is",
                "size": 1234,
            },
            {
                "type": "image",
                "mimeType": "image/png",
                "uri": "file:///work/widget/screenshot.png",
                "data": data(&picture),
            },
            { "type": "audio", "mimeType": "audio/wav", "data": data(&sound) },
            {
                "type": "resource",
                "uri": "https://github.com/acme/widget/issues/12",
                "mimeType": "text/markdown",
                "text": data("# It breaks\n\nWhen…".as_bytes()),
            },
            { "type": "resource", "uri": "file:///work/widget/logo.bin", "mimeType": null, "blob": data(&blob) },
            // A slash command stays text.
            { "type": "text", "text": "/review" },
        ])
    );
}

#[tokio::test]
async fn an_image_of_megabytes_goes_through_whole() {
    let (connection, session, mut events) = connected(ALL).await;
    let picture = bytes(5 * 1024 * 1024 + 1, 11);

    let said = received(
        &connection,
        &session,
        &mut events,
        &[PromptContent::Text("content".into()), image(picture.clone())],
    )
    .await;

    assert_eq!(said[1]["data"], data(&picture));
}

/// A block the fake agent does not take, for each prompt capability.
fn unadvertised() -> [(fake::Takes, PromptContent, PromptKind); 3] {
    [
        (
            fake::Takes { image: false, ..ALL },
            image(vec![1, 2, 3]),
            PromptKind::Image,
        ),
        (
            fake::Takes { audio: false, ..ALL },
            PromptContent::Audio {
                data: Data::from(vec![1, 2, 3]),
                mime_type: "audio/wav".into(),
            },
            PromptKind::Audio,
        ),
        (
            fake::Takes {
                embedded_context: false,
                ..ALL
            },
            PromptContent::Resource {
                uri: "https://github.com/acme/widget/issues/12".into(),
                mime_type: None,
                body: ResourceBody::Text("# It breaks".into()),
            },
            PromptKind::Resource,
        ),
    ]
}

/// The prompts the fake agent received, this one included.
async fn prompts(
    connection: &Connection,
    session: &SessionId,
    events: &mut mpsc::UnboundedReceiver<Event>,
) -> Vec<String> {
    connection.prompt_text(session, "prompts").await.unwrap();
    serde_json::from_str(&said(&drain(events))).unwrap()
}

#[tokio::test]
async fn a_prompt_with_a_block_the_agent_did_not_advertise_is_refused_and_nothing_is_sent() {
    for (takes, block, kind) in unadvertised() {
        let (connection, session, mut events) = connected(takes).await;
        assert!(!connection.report().prompt.takes(kind));

        let refused = connection
            .prompt(&session, &[PromptContent::Text("content".into()), block])
            .await;

        assert!(
            matches!(
                &refused,
                Err(Error::Prompt(PromptError::Unsupported(blocks))) if blocks == &[Unsupported { index: 1, kind }]
            ),
            "{kind:?}: {refused:?}"
        );
        // No turn: no state, no update.
        assert_eq!(drain(&mut events), [], "{kind:?}");
        // Nothing reached the agent.
        assert_eq!(
            prompts(&connection, &session, &mut events).await,
            ["prompts"],
            "{kind:?}"
        );
    }
}

#[tokio::test]
async fn text_and_resource_links_go_to_an_agent_that_advertised_nothing() {
    let (connection, session, mut events) = connected(fake::Takes::default()).await;

    let said = received(
        &connection,
        &session,
        &mut events,
        &[
            PromptContent::Text("content".into()),
            PromptContent::ResourceLink {
                uri: "https://github.com/acme/widget/issues/12".into(),
                name: "acme/widget#12".into(),
                mime_type: None,
                title: None,
                description: None,
                size: None,
            },
        ],
    )
    .await;

    assert_eq!(
        said[1],
        json!({
            "type": "resource_link",
            "uri": "https://github.com/acme/widget/issues/12",
            "name": "acme/widget#12",
            "mimeType": null,
            "title": null,
            "description": null,
            "size": null,
        })
    );
}

#[tokio::test]
async fn a_block_acp_does_not_allow_or_too_large_is_refused_and_nothing_is_sent() {
    let (connection, session, mut events) = connected(ALL).await;
    let link = |uri: &str, name: &str| PromptContent::ResourceLink {
        uri: uri.into(),
        name: name.into(),
        mime_type: None,
        title: None,
        description: None,
        size: None,
    };
    for block in [
        link("https://example.com", ""),
        link("README.md", "README.md"),
        image(Vec::new()),
        PromptContent::Image {
            data: Data::from(vec![1]),
            mime_type: String::new(),
            uri: None,
        },
    ] {
        let refused = connection
            .prompt(&session, &[PromptContent::Text("x".into()), block])
            .await;
        assert!(
            matches!(refused, Err(Error::Prompt(PromptError::Invalid { index: 1, .. }))),
            "{refused:?}"
        );
    }
    let refused = connection
        .prompt(&session, &[image(vec![0; MAX_BLOCK_BYTES + 1])])
        .await;
    assert!(
        matches!(refused, Err(Error::Prompt(PromptError::BlockTooLarge { index: 0, .. }))),
        "{refused:?}"
    );
    let refused = connection.prompt(&session, &[]).await;
    assert!(matches!(refused, Err(Error::Prompt(PromptError::Empty))), "{refused:?}");

    assert_eq!(drain(&mut events), []);
    assert_eq!(prompts(&connection, &session, &mut events).await, ["prompts"]);
}

/// The fake agent refuses what it did not advertise, as a real agent may (and ACP v2 asks):
/// `-32602`. Sent by hand, since a [`Connection`] never sends it.
#[tokio::test]
async fn the_fake_agent_refuses_a_block_it_did_not_advertise() {
    let (client, agent) = tokio::io::duplex(64 * 1024);
    let (agent_reader, agent_writer) = tokio::io::split(agent);
    tokio::spawn(fake::serve(
        agent_reader,
        agent_writer,
        fake::Options::default().speaking_v2(crate::OVER_V2),
    ));
    let (reader, mut writer) = tokio::io::split(client);
    let mut lines = BufReader::new(reader).lines();
    let mut call = async |id: u64, method: &str, params: Value| -> Value {
        let request = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        writer.write_all(format!("{request}\n").as_bytes()).await.unwrap();
        loop {
            let line = lines.next_line().await.unwrap().unwrap();
            let message: Value = serde_json::from_str(&line).unwrap();
            if message["id"] == json!(id) {
                return message;
            }
        }
    };
    let initialized = call(1, "initialize", json!({ "protocolVersion": 1 })).await;
    assert_eq!(
        initialized["result"]["agentCapabilities"]["promptCapabilities"]["image"],
        json!(false)
    );
    let cwd = std::env::temp_dir();
    let session = call(2, "session/new", json!({ "cwd": cwd, "mcpServers": [] })).await;
    let session = session["result"]["sessionId"].clone();

    let answer = call(
        3,
        "session/prompt",
        json!({
            "sessionId": session,
            "prompt": [
                { "type": "text", "text": "content" },
                { "type": "image", "data": "AQID", "mimeType": "image/png" },
            ],
        }),
    )
    .await;

    assert_eq!(answer["error"]["code"], json!(-32602), "{answer}");
}

#[tokio::test]
async fn an_unsupported_prompt_is_refused_before_the_turn_starts_even_mid_session() {
    let (connection, session, mut events) = connected(fake::Takes::default()).await;
    connection.prompt_text(&session, "hello").await.unwrap();
    drain(&mut events);

    let refused = connection
        .prompt(
            &session,
            &[image(vec![1]), PromptContent::Text("look".into()), image(vec![2])],
        )
        .await;

    let Err(Error::Prompt(PromptError::Unsupported(blocks))) = refused else {
        panic!("not refused: {refused:?}");
    };
    assert_eq!(blocks.iter().map(|block| block.index).collect::<Vec<_>>(), [0, 2]);
    assert!(!drain(&mut events).contains(&Update::State(SessionState::Running)));
}
