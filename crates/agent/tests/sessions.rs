//! A session's life beyond one turn, against the fake agent in this process: opened with a
//! system prompt and directories, resumed (`session/resume`, never `session/load`) by another
//! process, closed, deleted, and the agent's sessions listed page by page; each only when the agent
//! advertised it, and nothing sent otherwise.

#[path = "../src/bin/fake-agent/agent.rs"]
#[allow(dead_code, reason = "the fake agent's other options are for other tests")]
mod fake;

/// Whether the fake agent speaks v2 too (else v1 only: the client falls back to v1); the suite of `sessions_v2.rs` speaks it.
#[allow(dead_code, reason = "included by the v2 suite, which has its own")]
const OVER_V2: bool = false;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use gargouille_agent::{Connection, Error, SessionSetup};
use gargouille_model::agent::{
    AgentFailure, CloseReason, Event, MessageChunk, MessageRole, SessionId, StopReason, Update,
};
use tokio::sync::mpsc;

/// A folder of its own, removed when dropped: a session's folder, and the fake agent's state file.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "gargouille-agent-sessions-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn state(&self) -> PathBuf {
        self.0.join("fake-state.json")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Everything about sessions advertised.
fn everything() -> fake::Advertised {
    fake::Advertised {
        resume: true,
        list: true,
        delete: true,
        system_prompt: true,
        additional_directories: true,
    }
}

/// A connection to a fake agent advertising `advertised` (and `session/close` with `close`),
/// keeping its sessions in `folder`'s state file: another connection is another process.
async fn connected(
    folder: &Folder,
    advertised: fake::Advertised,
    close: bool,
) -> (Connection, mpsc::UnboundedReceiver<Event>) {
    let (client, agent) = tokio::io::duplex(64 * 1024);
    let (agent_reader, agent_writer) = tokio::io::split(agent);
    tokio::spawn(fake::serve(
        agent_reader,
        agent_writer,
        fake::Options {
            sessions: advertised,
            state: Some(folder.state()),
            closed: close.then(|| Arc::new(Mutex::new(Vec::new()))),
            ..fake::Options::default()
        }
        .speaking_v2(crate::OVER_V2),
    ));
    let (client_reader, client_writer) = tokio::io::split(client);
    let (events, received) = mpsc::unbounded_channel();
    let connection = Connection::connect(client_reader, client_writer, move |event| {
        let _ = events.send(event);
    })
    .await
    .unwrap();
    (connection, received)
}

/// What the agent says to `prompt` in `session`.
async fn said(
    connection: &Connection,
    received: &mut mpsc::UnboundedReceiver<Event>,
    session: &SessionId,
    prompt: &str,
) -> String {
    while received.try_recv().is_ok() {}
    assert_eq!(
        connection.prompt_text(session, prompt).await.unwrap(),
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

fn setup(folder: &Folder, system_prompt: Option<&str>) -> SessionSetup {
    SessionSetup {
        additional_directories: vec![folder.0.join("docs"), folder.0.join("specs")],
        system_prompt: system_prompt.map(str::to_owned),
    }
}

fn unsupported<T: std::fmt::Debug>(result: gargouille_agent::Result<T>) -> String {
    match result {
        Err(Error::Failure(AgentFailure::Unsupported { what })) => what,
        other => panic!("not unsupported: {other:?}"),
    }
}

#[tokio::test]
async fn a_session_is_opened_with_its_system_prompt_and_directories() {
    let folder = Folder::new();
    let (connection, mut received) = connected(&folder, everything(), false).await;
    assert!(connection.report().sessions.system_prompt && connection.report().sessions.additional_directories);

    let session = connection
        .open_session(&folder.0, &setup(&folder, Some("Be brief.")))
        .await
        .unwrap();

    let directories = serde_json::to_string(&[folder.0.join("docs"), folder.0.join("specs")]).unwrap();
    assert_eq!(
        said(&connection, &mut received, &session, "setup").await,
        format!("system prompt: Be brief.; directories: {directories}; resumes: 0")
    );
    // A blank system prompt is none: never an empty one.
    let session = connection
        .open_session(
            &folder.0,
            &SessionSetup {
                additional_directories: Vec::new(),
                system_prompt: Some(" \n".into()),
            },
        )
        .await
        .unwrap();
    assert_eq!(
        said(&connection, &mut received, &session, "setup").await,
        "system prompt: none; directories: []; resumes: 0"
    );
}

#[tokio::test]
async fn what_the_agent_does_not_take_is_refused_unsent() {
    let folder = Folder::new();
    let (connection, _received) = connected(&folder, fake::Advertised::default(), false).await;

    // Sent, the fake agent would answer -32602: refused before.
    assert_eq!(
        unsupported(
            connection
                .open_session(
                    &folder.0,
                    &SessionSetup {
                        system_prompt: Some("Be brief.".into()),
                        ..SessionSetup::default()
                    }
                )
                .await
        ),
        "a system prompt"
    );
    assert_eq!(
        unsupported(connection.open_session(&folder.0, &setup(&folder, None)).await),
        "additional directories"
    );
    let session = connection.new_session(&folder.0).await.unwrap();
    assert_eq!(
        unsupported(connection.delete_session(&session).await),
        "deleting sessions"
    );
    // Over v2, resuming, closing and listing come with sessions: never refused here.
    if crate::OVER_V2 {
        return;
    }
    assert_eq!(
        unsupported(
            connection
                .resume_session(&session, &folder.0, &SessionSetup::default())
                .await
        ),
        "resuming sessions"
    );
    assert_eq!(
        unsupported(connection.close_session(&session).await),
        "closing sessions"
    );
    assert_eq!(unsupported(connection.list_sessions(None).await), "listing sessions");
}

#[tokio::test]
async fn another_process_resumes_a_session_with_the_same_system_prompt_and_directories() {
    let folder = Folder::new();
    let (first, mut received) = connected(&folder, everything(), false).await;
    let session = first
        .open_session(&folder.0, &setup(&folder, Some("Be brief.")))
        .await
        .unwrap();
    said(&first, &mut received, &session, "hello").await;
    first.stop().await.unwrap();

    let (second, mut received) = connected(&folder, everything(), false).await;
    // Not open in this process yet.
    assert!(matches!(
        second.prompt_text(&session, "hello").await,
        Err(Error::Failure(AgentFailure::UnknownSession { .. }))
    ));
    second
        .resume_session(&session, &folder.0, &setup(&folder, Some("Be brief.")))
        .await
        .unwrap();

    let directories = serde_json::to_string(&[folder.0.join("docs"), folder.0.join("specs")]).unwrap();
    assert_eq!(
        said(&second, &mut received, &session, "setup").await,
        format!("system prompt: Be brief.; directories: {directories}; resumes: 1")
    );
    assert_eq!(
        said(&second, &mut received, &session, "prompts").await,
        r#"["hello","setup","prompts"]"#
    );
}

#[tokio::test]
async fn resuming_a_session_the_agent_does_not_know_is_told() {
    let folder = Folder::new();
    let (connection, _received) = connected(&folder, everything(), false).await;

    let unknown = SessionId("fake-gone".into());
    let resumed = connection
        .resume_session(&unknown, &folder.0, &SessionSetup::default())
        .await;

    assert!(
        matches!(&resumed, Err(Error::Failure(AgentFailure::UnknownSession { session })) if *session == unknown),
        "{resumed:?}"
    );
}

#[tokio::test]
async fn closing_a_session_answers_what_it_asked_and_an_unknown_one_counts_as_closed() {
    let folder = Folder::new();
    let (connection, mut received) = connected(&folder, everything(), true).await;
    let session = connection.new_session(&folder.0).await.unwrap();
    let turn = connection.prompt_text(&session, "permission");
    let close = async {
        loop {
            if let Update::PermissionRequested(_) = received.recv().await.unwrap().update {
                break;
            }
        }
        connection.close_session(&session).await
    };
    // Unanswered, the agent would wait for its permission and never close the session.
    let (turn, closed) = tokio::time::timeout(std::time::Duration::from_secs(10), async { tokio::join!(turn, close) })
        .await
        .expect("the session closed");
    closed.unwrap();
    turn.unwrap();
    let updates: Vec<Update> = std::iter::from_fn(|| received.try_recv().ok().map(|event| event.update)).collect();
    assert!(
        updates.iter().any(|update| matches!(
            update,
            Update::RequestClosed {
                why: CloseReason::Stopped,
                ..
            }
        )),
        "{updates:?}"
    );

    // Closed already: the agent answers -32002, which counts as closed.
    connection.close_session(&session).await.unwrap();
    connection.close_session(&SessionId("fake-never".into())).await.unwrap();
}

#[tokio::test]
async fn a_deleted_session_is_no_longer_listed_and_an_unknown_one_counts_as_deleted() {
    let folder = Folder::new();
    let (connection, _received) = connected(&folder, everything(), false).await;
    let kept = connection.new_session(&folder.0).await.unwrap();
    let deleted = connection.new_session(&folder.0).await.unwrap();

    connection.delete_session(&deleted).await.unwrap();

    let listed: Vec<SessionId> = connection
        .list_sessions(None)
        .await
        .unwrap()
        .into_iter()
        .map(|session| session.id)
        .collect();
    assert_eq!(listed, [kept]);
    // The fake agent answers -32002 for a session it does not know.
    connection.delete_session(&deleted).await.unwrap();
}

#[tokio::test]
async fn every_page_of_the_agents_sessions_is_listed_and_filtered_by_folder() {
    let folder = Folder::new();
    let elsewhere = Folder::new();
    let (connection, mut received) = connected(&folder, everything(), false).await;
    let mut opened = Vec::new();
    for _ in 0..5 {
        opened.push(connection.open_session(&folder.0, &setup(&folder, None)).await.unwrap());
    }
    let other = connection.new_session(&elsewhere.0).await.unwrap();
    said(&connection, &mut received, &opened[0], "Fix the bug").await;

    let listed = connection.list_sessions(Some(&folder.0)).await.unwrap();

    // Two per page: three pages.
    let mut expected = opened.clone();
    expected.sort();
    assert_eq!(
        listed.iter().map(|session| session.id.clone()).collect::<Vec<_>>(),
        expected
    );
    let first = listed.iter().find(|session| session.id == opened[0]).unwrap();
    assert_eq!(first.folder, folder.0);
    assert_eq!(
        first.additional_directories,
        [folder.0.join("docs"), folder.0.join("specs")]
    );
    assert_eq!(first.title.as_deref(), Some("Fix the bug"));
    assert_eq!(
        first.updated_at,
        gargouille_model::Timestamp::parse("2026-12-03T10:00:00Z")
    );
    assert_eq!(first.stored, None);

    let all = connection.list_sessions(None).await.unwrap();
    assert_eq!(all.len(), 6);
    assert!(
        all.iter()
            .any(|session| session.id == other && session.folder == Path::new(&elsewhere.0))
    );
}
