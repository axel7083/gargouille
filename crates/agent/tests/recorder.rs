//! The recorder against the fake agent, without a terminal: a session recorded, scrubbed, then
//! replayed by `fake-agent --replay` to a [`Connection`] gives the same updates as the fake agent
//! itself. The pipeline's end-to-end test.

use std::path::Path;

use gargouille_agent::recorder::{Input, Machine, Options, Recorded, Scrubber, record};
use gargouille_agent::recording::{ROOT, Side};
use gargouille_agent::{AgentCommand, Connection};
use gargouille_model::agent::Update;
use serde_json::json;
use tokio::sync::mpsc;

fn fake_agent(args: &[&str]) -> AgentCommand {
    AgentCommand {
        program: env!("CARGO_BIN_EXE_fake-agent").into(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        env: Vec::new(),
    }
}

async fn recorded(lines: &[&str]) -> (Recorded, String) {
    let options = Options {
        agent: fake_agent(&[]),
        scenario: "test".into(),
        folder: None,
    };
    let mut out = Vec::new();
    let recorded = record(&options, Input::lines(lines.iter().copied()), &mut out)
        .await
        .unwrap();
    (recorded, String::from_utf8(out).unwrap())
}

/// The steps the recording covers, by a connection to `agent`: what it streamed.
async fn steps(agent: &AgentCommand, folder: &Path) -> Vec<Update> {
    let (events, mut received) = mpsc::unbounded_channel();
    let connection = Connection::spawn(agent, folder, move |event| {
        let _ = events.send(event);
    })
    .await
    .unwrap();
    let session = connection.new_session(folder).await.unwrap();
    connection.prompt(&session, "hello").await.unwrap();
    connection.prompt(&session, "permission").await.unwrap();
    let (stop, ()) = tokio::join!(connection.prompt(&session, "wait"), async {
        tokio::task::yield_now().await;
        connection.cancel(&session).unwrap();
    });
    stop.unwrap();
    connection.stop().await.unwrap();
    std::iter::from_fn(|| received.try_recv().ok().map(|event| event.update)).collect()
}

#[tokio::test]
async fn a_recorded_session_replays_with_the_same_updates() {
    let (recorded, shown) = recorded(&["hello", "permission", "c", "wait", ":cancel", ":quit"]).await;
    assert!(!recorded.root.exists(), "the throwaway folder is removed");
    for expected in [
        "agent: Hello, world",
        "[permission] cancelled",
        "[cancel]",
        "agent: late",
        "[end] \"cancelled\"",
    ] {
        assert!(shown.contains(expected), "{expected} in:\n{shown}");
    }
    let mut recording = recorded.recording;
    assert_eq!(recording.header.agent.name, "fake-agent");
    let summary = Scrubber::new(&recorded.root, &Machine::default()).scrub(&mut recording);
    assert_eq!(summary.replaced.get(ROOT), Some(&1));
    let file = std::env::temp_dir().join(format!("gargouille-recording-{}.jsonl", std::process::id()));
    std::fs::write(&file, recording.to_jsonl()).unwrap();

    let folder = std::env::temp_dir();
    let live = steps(&fake_agent(&[]), &folder).await;
    let replayed = steps(&fake_agent(&["--replay", &file.display().to_string()]), &folder).await;
    let _ = std::fs::remove_file(&file);

    assert!(live.len() > 10, "{live:?}");
    assert_eq!(replayed, live);
}

#[tokio::test]
async fn the_recorder_answers_permissions_and_questions_and_sets_options() {
    let (recorded, shown) = recorded(&[
        "permission",
        "3",
        "1",
        "question",
        "Ada",
        "maybe",
        "yes",
        ":set model fast",
        ":quit",
    ])
    .await;

    for expected in [
        "  1. Allow (allow, allow_once)",
        "a number from 1 to 2, or c",
        "agent: selected allow",
        "[question] Who are you?",
        "  name (string, required)",
        "true or false",
        r#"agent: accepted {"name":"Ada","tea":true}"#,
        "[error]",
    ] {
        assert!(shown.contains(expected), "{expected} in:\n{shown}");
    }
    let sent: Vec<_> = recorded
        .recording
        .lines
        .iter()
        .filter(|line| line.from == Side::Client)
        .map(|line| &line.message)
        .collect();
    let session = sent[2]["params"]["sessionId"].clone();
    assert_eq!(
        sent[3]["result"],
        json!({ "outcome": { "outcome": "selected", "optionId": "allow" } })
    );
    assert_eq!(
        sent[5]["result"],
        json!({ "action": "accept", "content": { "name": "Ada", "tea": true } })
    );
    assert_eq!(sent[6]["method"], "session/set_config_option");
    assert_eq!(
        sent[6]["params"],
        json!({ "sessionId": session, "configId": "model", "value": "fast" })
    );
}

#[tokio::test]
async fn the_recorder_advertises_what_gargouille_will_handle() {
    let (recorded, _) = recorded(&[":quit"]).await;

    let initialize = &recorded.recording.lines[0].message;
    assert_eq!(initialize["method"], "initialize");
    assert_eq!(initialize["params"]["clientInfo"]["name"], "gargouille");
    let capabilities = &initialize["params"]["clientCapabilities"];
    assert_eq!(capabilities["plan"], json!({}));
    assert_eq!(capabilities["elicitation"], json!({ "form": {} }));
    assert_eq!(capabilities["subagents"], json!({}));
    assert_eq!(
        capabilities["session"],
        json!({ "notices": {}, "compaction": {}, "configOptions": { "boolean": {} } })
    );
    assert_eq!(capabilities["terminal"], json!(false));
    assert_eq!(
        capabilities["fs"],
        json!({ "readTextFile": false, "writeTextFile": false })
    );
}
