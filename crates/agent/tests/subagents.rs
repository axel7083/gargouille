//! Sub-agents, against the fake agent in this process: the client advertises them; a child's
//! announcement, its own updates and messages between sessions as the model's; its permission
//! requests and questions attributed to it; what may be sent for it (a cancel, only while
//! advertised; nothing else); a parent's cancel leaving its children to the agent; a resume
//! forgetting what a child allowed.

#[path = "../src/bin/fake-agent/agent.rs"]
#[allow(dead_code, reason = "the fake agent's other options are for other tests")]
mod fake;

/// Whether the fake agent speaks v2 too (else v1 only: the client falls back to v1); the suite of `subagents_v2.rs` speaks it.
#[allow(dead_code, reason = "included by the v2 suite, which has its own")]
const OVER_V2: bool = false;

use std::path::PathBuf;

use gargouille_agent::{Connection, Error, SessionSetup};
use gargouille_model::agent::{
    AgentFailure, CloseReason, Command, ConfigValue, Cost, Event, MAX_SUBAGENTS, MessageChunk, MessageRole, Patch,
    PermissionAnswer, QuestionAnswer, SessionContent, SessionId, SessionMessage, SessionState, StopReason,
    SubagentCapabilities, SubagentState, SubagentStop, SubagentUpdate, ToolCall, ToolContent, ToolStatus, Update,
};
use tokio::sync::mpsc;

async fn connected(options: fake::Options) -> (Connection, mpsc::UnboundedReceiver<Event>) {
    let (client, agent) = tokio::io::duplex(64 * 1024);
    let (agent_reader, agent_writer) = tokio::io::split(agent);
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
    (connection, received)
}

fn drain(received: &mut mpsc::UnboundedReceiver<Event>) -> Vec<Event> {
    std::iter::from_fn(|| received.try_recv().ok()).collect()
}

fn id(text: &str) -> SessionId {
    SessionId(text.to_owned())
}

/// What the agent said on `session` among `events`.
fn said(events: &[Event], session: &SessionId) -> String {
    events
        .iter()
        .filter(|event| event.session.as_ref() == Some(session))
        .filter_map(|event| match &event.update {
            Update::Message(MessageChunk {
                role: MessageRole::Agent,
                text,
                ..
            }) => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

/// The updates about `session` among `events`.
fn about<'e>(events: &'e [Event], session: &SessionId) -> Vec<&'e Update> {
    events
        .iter()
        .filter(|event| event.session.as_ref() == Some(session))
        .map(|event| &event.update)
        .collect()
}

/// The sub-agent updates `parent` told among `events`.
fn subagent_updates(events: &[Event], parent: &SessionId) -> Vec<SubagentUpdate> {
    about(events, parent)
        .into_iter()
        .filter_map(|update| match update {
            Update::Subagent(update) => Some(update.clone()),
            _ => None,
        })
        .collect()
}

fn unchanged(child: &str) -> SubagentUpdate {
    SubagentUpdate {
        child: id(child),
        title: Patch::Unchanged,
        description: Patch::Unchanged,
        cwd: Patch::Unchanged,
        additional_directories: Patch::Unchanged,
        capabilities: Patch::Unchanged,
        state: Patch::Unchanged,
        background: None,
    }
}

fn state(child: &str, state: SubagentState) -> SubagentUpdate {
    SubagentUpdate {
        state: Patch::Set(state),
        ..unchanged(child)
    }
}

fn ended(reason: StopReason) -> SubagentState {
    SubagentState::Idle {
        stop_reason: Some(SubagentStop::Reason(reason)),
    }
}

#[tokio::test]
async fn the_client_advertises_subagents() {
    let (connection, mut received) = connected(fake::Options::default()).await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();
    connection.prompt_text(&session, "client").await.unwrap();

    let said = said(&drain(&mut received), &session);
    let capabilities: serde_json::Value = serde_json::from_str(said.lines().nth(1).unwrap()).unwrap();
    assert_eq!(capabilities["subagents"], serde_json::json!({}), "{capabilities}");
}

/// The fake's `subagents` in a new session: the parent, its child, grandchild and other child,
/// and every event.
async fn delegated() -> (SessionId, SessionId, SessionId, SessionId, Vec<Event>) {
    let (connection, mut received) = connected(fake::Options::default()).await;
    let parent = connection.new_session(&std::env::temp_dir()).await.unwrap();
    assert_eq!(
        connection.prompt_text(&parent, "subagents").await.unwrap(),
        StopReason::EndTurn
    );
    let events = drain(&mut received);
    let s = parent.0.as_str();
    let (child, grandchild, other) = (
        id(&format!("{s}-child")),
        id(&format!("{s}-grandchild")),
        id(&format!("{s}-other")),
    );
    (parent, child, grandchild, other, events)
}

#[tokio::test]
async fn a_child_is_announced_by_its_parent_and_speaks_for_itself() {
    let (parent, child, grandchild, other, events) = delegated().await;

    // The parent announces its children and patches what it says of them.
    assert_eq!(
        subagent_updates(&events, &parent),
        [
            SubagentUpdate {
                title: Patch::Set("Test investigator".into()),
                description: Patch::Set("Investigates the failing tests.".into()),
                cwd: Patch::Set(PathBuf::from("/project/.worktrees/child")),
                additional_directories: Patch::Set(Vec::new()),
                capabilities: Patch::Set(SubagentCapabilities { cancel: true }),
                ..unchanged(&child.0)
            },
            state(&child.0, SubagentState::Running),
            SubagentUpdate {
                title: Patch::Set("Other".into()),
                state: Patch::Set(SubagentState::Running),
                ..unchanged(&other.0)
            },
            state(&child.0, ended(StopReason::EndTurn)),
            state(
                &other.0,
                SubagentState::Idle {
                    stop_reason: Some(SubagentStop::Error {
                        code: Some(-32000),
                        message: Some("Authentication required".into()),
                    }),
                },
            ),
        ]
    );
    // The child announces its own, nested.
    assert_eq!(
        subagent_updates(&events, &child),
        [
            SubagentUpdate {
                title: Patch::Set("Helper".into()),
                ..unchanged(&grandchild.0)
            },
            state(&grandchild.0, ended(StopReason::EndTurn)),
        ]
    );

    // Each speaks for itself.
    assert_eq!(said(&events, &child), "Looking closer");
    assert_eq!(said(&events, &grandchild), "Deep");
    assert_eq!(said(&events, &parent), "Delegated");
    let child_updates = about(&events, &child);
    assert!(child_updates.iter().any(|update| matches!(update,
        Update::ToolCall(ToolCall { id, status: Some(ToolStatus::Completed), .. }) if id == "call-1")));
    assert!(
        child_updates
            .iter()
            .any(|update| matches!(update, Update::Plan { id, .. } if id == "plan-1"))
    );
    assert!(child_updates.contains(&&Update::Commands(vec![Command {
        name: "echo".into(),
        description: "Say it again".into(),
        input_hint: None,
    }])));

    // A child has no turn of its own: no state but its parent's word about it.
    for session in [&child, &grandchild, &other] {
        assert!(
            !about(&events, session)
                .iter()
                .any(|update| matches!(update, Update::State(_))),
            "{session}"
        );
    }
}

#[tokio::test]
async fn sessions_tell_each_other_and_each_has_its_own_usage() {
    let (parent, child, grandchild, _, events) = delegated().await;

    // Messages between sessions: the incoming view streamed and linked, the outgoing ones.
    let messages = |session: &SessionId| -> Vec<Update> {
        about(&events, session)
            .into_iter()
            .filter(|update| matches!(update, Update::SessionMessage(_) | Update::SessionMessageChunk { .. }))
            .cloned()
            .collect()
    };
    let text = |text: &str| SessionContent::Text(text.into());
    assert_eq!(
        messages(&child),
        [
            Update::SessionMessage(SessionMessage {
                id: "from-parent".into(),
                sender: Patch::Set(parent.clone()),
                recipient: Patch::Set(child.clone()),
                sender_message: Patch::Set("to-child".into()),
                ..SessionMessage::default()
            }),
            Update::SessionMessageChunk {
                id: "from-parent".into(),
                content: text("Find out "),
            },
            Update::SessionMessageChunk {
                id: "from-parent".into(),
                content: text("why the tests fail."),
            },
            Update::SessionMessage(SessionMessage {
                id: "to-parent".into(),
                recipient: Patch::Set(parent.clone()),
                content: Patch::Set(vec![text("Found it.")]),
                ..SessionMessage::default()
            }),
        ]
    );
    assert_eq!(
        messages(&parent),
        [
            Update::SessionMessage(SessionMessage {
                id: "to-child".into(),
                recipient: Patch::Set(child.clone()),
                content: Patch::Set(vec![text("Find out why the tests fail.")]),
                ..SessionMessage::default()
            }),
            Update::SessionMessage(SessionMessage {
                id: "to-child".into(),
                recipient_message: Patch::Set("from-parent".into()),
                ..SessionMessage::default()
            }),
            Update::SessionMessage(SessionMessage {
                id: "from-child".into(),
                sender: Patch::Set(child.clone()),
                recipient: Patch::Set(parent.clone()),
                sender_message: Patch::Set("to-parent".into()),
                content: Patch::Set(vec![text("Found it.")]),
                ..SessionMessage::default()
            }),
        ]
    );

    // A tool call names the child it works on.
    assert!(about(&events, &parent).iter().any(|update| matches!(update,
        Update::ToolCall(ToolCall { id, content: Some(content), .. })
            if id == "delegate-1" && content == &[ToolContent::Session(child.clone())])));

    // Usage is each session's own: never summed.
    let usage = |session: &SessionId| {
        about(&events, session).into_iter().find_map(|update| match update {
            Update::Usage {
                cost: Patch::Set(cost), ..
            } => Some(cost.clone()),
            _ => None,
        })
    };
    let usd = |amount| {
        Some(Cost {
            amount,
            currency: "USD".into(),
        })
    };
    assert_eq!(usage(&grandchild), usd(0.10));
    assert_eq!(usage(&child), usd(0.30));
    assert_eq!(usage(&parent), usd(1.20));
}

#[tokio::test]
async fn requests_of_a_child_go_to_the_user_attributed_to_it() {
    let (connection, mut received) = connected(fake::Options::default()).await;
    let parent = connection.new_session(&std::env::temp_dir()).await.unwrap();
    let child = id(&format!("{parent}-child"));

    let (stop, ()) = tokio::join!(connection.prompt_text(&parent, "subagent-ask"), async {
        let permission = loop {
            let event = received.recv().await.unwrap();
            if let Update::PermissionRequested(request) = event.update {
                assert_eq!(event.session.as_ref(), Some(&child));
                break request;
            }
        };
        assert_eq!(permission.session, child);
        connection
            .answer_permission(permission.id, PermissionAnswer::Selected("allow".into()))
            .unwrap();
        let question = loop {
            let event = received.recv().await.unwrap();
            if let Update::QuestionAsked(question) = event.update {
                assert_eq!(event.session.as_ref(), Some(&child));
                break question;
            }
        };
        assert_eq!(question.session.as_ref(), Some(&child));
        connection
            .answer_question(question.id, QuestionAnswer::Decline)
            .unwrap();
    });

    assert_eq!(stop.unwrap(), StopReason::EndTurn);
    let events = drain(&mut received);
    assert_eq!(
        said(&events, &parent),
        "child permission selected allow, question declined"
    );
    // The parent's turn never required action: its child's did, as the parent told.
    let states: Vec<&Update> = about(&events, &parent)
        .into_iter()
        .filter(|update| matches!(update, Update::State(_)))
        .collect();
    assert_eq!(
        states,
        [&Update::State(SessionState::Idle {
            stop_reason: StopReason::EndTurn,
            error: None,
        })]
    );
    assert!(subagent_updates(&events, &parent).contains(&state(&child.0, ended(StopReason::EndTurn))));
}

/// The fake agent's `cancels`: the sessions a `session/cancel` named.
async fn cancels(
    connection: &Connection,
    received: &mut mpsc::UnboundedReceiver<Event>,
    session: &SessionId,
) -> Vec<String> {
    drain(received);
    connection.prompt_text(session, "cancels").await.unwrap();
    serde_json::from_str(&said(&drain(received), session)).unwrap()
}

fn is_refused(result: &Result<impl std::fmt::Debug, Error>) -> bool {
    matches!(result, Err(Error::Failure(AgentFailure::Unsupported { .. })))
}

#[tokio::test]
async fn a_child_is_cancelled_only_while_it_allows_it_and_nothing_else_is_sent_for_it() {
    let (connection, mut received) = connected(fake::Options::default()).await;
    let parent = connection.new_session(&std::env::temp_dir()).await.unwrap();
    let (child, other) = (id(&format!("{parent}-child")), id(&format!("{parent}-other")));

    // Not announced yet: nothing.
    assert!(is_refused(&connection.cancel_subagent(&child)));

    let (stop, ()) = tokio::join!(connection.prompt_text(&parent, "subagent-wait"), async {
        let request = loop {
            let event = received.recv().await.unwrap();
            if let Update::PermissionRequested(request) = event.update {
                break request;
            }
        };
        assert_eq!(request.session, child);
        // `other` does not allow it: refused, unsent.
        assert!(is_refused(&connection.cancel_subagent(&other)));
        // Nor anything else, for either.
        for session in [&child, &other] {
            assert!(is_refused(&connection.prompt_text(session, "hello").await));
            assert!(is_refused(
                &connection
                    .set_config_option(session, "model", ConfigValue::Id("fast".into()))
                    .await
            ));
            assert!(is_refused(&connection.close_session(session).await));
            assert!(is_refused(&connection.delete_session(session).await));
            assert!(is_refused(
                &connection
                    .resume_session(session, &std::env::temp_dir(), &SessionSetup::default())
                    .await
            ));
            assert!(is_refused(&connection.cancel(session)));
        }
        connection.cancel_subagent(&child).unwrap();
    });

    // The child's work stopped, not the parent's turn; its request answered "cancelled".
    assert_eq!(stop.unwrap(), StopReason::EndTurn);
    let events = drain(&mut received);
    assert_eq!(said(&events, &parent), "child cancelled, permission cancelled");
    assert!(about(&events, &child).iter().any(|update| matches!(
        update,
        Update::RequestClosed {
            why: CloseReason::TurnCancelled | CloseReason::Withdrawn,
            ..
        }
    )));
    // Its tool call not ended: cancelled, as its work.
    assert!(about(&events, &child).iter().any(|update| matches!(update,
        Update::ToolCall(ToolCall { id, status: Some(ToolStatus::Cancelled), .. }) if id == "call-1")));
    assert_eq!(cancels(&connection, &mut received, &parent).await, [child.0.as_str()]);
    connection.prompt_text(&parent, "misdirected").await.unwrap();
    assert_eq!(said(&drain(&mut received), &parent), "[]");
}

#[tokio::test]
async fn cancelling_the_parents_turn_leaves_its_children_to_the_agent() {
    let (connection, mut received) = connected(fake::Options::default()).await;
    let parent = connection.new_session(&std::env::temp_dir()).await.unwrap();
    let child = id(&format!("{parent}-child"));

    let (stop, request) = tokio::join!(connection.prompt_text(&parent, "subagent-wait"), async {
        let request = loop {
            let event = received.recv().await.unwrap();
            if let Update::PermissionRequested(request) = event.update {
                break request;
            }
        };
        connection.cancel(&parent).unwrap();
        request
    });

    assert_eq!(stop.unwrap(), StopReason::Cancelled);
    let events = drain(&mut received);
    assert_eq!(said(&events, &parent), "parent cancelled, permission cancelled");
    // Only `session/cancel` for the parent.
    assert_eq!(cancels(&connection, &mut received, &parent).await, [parent.0.as_str()]);
    // The child's request was closed once the agent said the child's work was cancelled, not by
    // the parent's cancel.
    let position = |found: &dyn Fn(&Update) -> bool| events.iter().position(|event| found(&event.update)).unwrap();
    let idle = position(&|update| update == &Update::Subagent(state(&child.0, ended(StopReason::Cancelled))));
    let closed = position(
        &|update| matches!(update, Update::RequestClosed { id, why: CloseReason::TurnCancelled | CloseReason::Withdrawn } if *id == request.id),
    );
    assert!(idle < closed, "{events:#?}");
}

#[tokio::test]
async fn resuming_the_parent_forgets_what_its_children_allowed_until_told_again() {
    let dir = std::env::temp_dir().join(format!("gargouille-subagents-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let options = fake::Options {
        sessions: fake::Advertised {
            resume: true,
            ..fake::Advertised::default()
        },
        ..fake::Options::default()
    };
    let (connection, mut received) = connected(options).await;
    let parent = connection.new_session(&dir).await.unwrap();
    let child = id(&format!("{parent}-child"));
    connection.prompt_text(&parent, "subagents-again").await.unwrap();

    connection
        .resume_session(&parent, &dir, &SessionSetup::default())
        .await
        .unwrap();
    assert!(is_refused(&connection.cancel_subagent(&child)));
    assert_eq!(cancels(&connection, &mut received, &parent).await, Vec::<String>::new());

    connection.prompt_text(&parent, "subagents-again").await.unwrap();
    connection.cancel_subagent(&child).unwrap();
    assert_eq!(cancels(&connection, &mut received, &parent).await, [child.0.as_str()]);
}

#[tokio::test]
async fn a_child_cannot_be_its_own_parent_nor_change_parents() {
    let (connection, mut received) = connected(fake::Options::default()).await;
    let parent = connection.new_session(&std::env::temp_dir()).await.unwrap();

    let (stop, ()) = tokio::join!(connection.prompt_text(&parent, "subagent-misbehave"), async {
        // The fake asks for a session it never announced: dismissed here, as the engine does.
        loop {
            let event = received.recv().await.unwrap();
            if let Update::PermissionRequested(request) = event.update {
                connection
                    .answer_permission(request.id, PermissionAnswer::Cancelled)
                    .unwrap();
                break;
            }
        }
    });
    assert_eq!(stop.unwrap(), StopReason::EndTurn);

    // `s-early` announced `s-child` (already `s`'s) and `s` itself: neither is its child, so
    // neither may be prompted as one, nor cancelled by its word. `s` is still a session.
    let early = id(&format!("{parent}-early"));
    assert!(is_refused(&connection.cancel_subagent(&early)));
    assert!(is_refused(&connection.cancel_subagent(&parent)));
    drain(&mut received);
    assert_eq!(
        connection.prompt_text(&parent, "hello").await.unwrap(),
        StopReason::EndTurn
    );
}

/// A child being cancelled stays so until it is told idle: what the agent sent before reading the
/// cancel (the child `requires_action`, then a permission it asks) is answered "cancelled" unseen,
/// and the child ends idle `cancelled` without the user doing anything.
#[tokio::test]
async fn a_child_being_cancelled_has_late_requests_answered_unseen() {
    let (connection, mut received) = connected(fake::Options::default()).await;
    let parent = connection.new_session(&std::env::temp_dir()).await.unwrap();
    let child = id(&format!("{parent}-child"));

    let mut seen = Vec::new();
    let played = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        tokio::join!(connection.prompt_text(&parent, "subagent-late"), async {
            loop {
                let event = received.recv().await.unwrap();
                let announced = matches!(&event.update, Update::Subagent(update)
                    if update.child == child && update.capabilities == Patch::Set(SubagentCapabilities { cancel: true }));
                seen.push(event);
                if announced {
                    break;
                }
            }
            connection.cancel_subagent(&child).unwrap();
        })
    })
    .await;

    let (stop, ()) = played.expect("the late request was shown: nobody answers it");
    assert_eq!(stop.unwrap(), StopReason::EndTurn);
    seen.extend(drain(&mut received));
    assert_eq!(said(&seen, &parent), "late permission cancelled");
    let child_updates = about(&seen, &child);
    assert!(
        !child_updates
            .iter()
            .any(|update| matches!(update, Update::PermissionRequested(_))),
        "{child_updates:#?}"
    );
    // Over v1 the client answers it unseen, and tells it closed; over v2 the agent does, and the
    // client never hears of it.
    assert_eq!(
        child_updates.iter().any(|update| matches!(
            update,
            Update::RequestClosed {
                why: CloseReason::TurnCancelled,
                ..
            }
        )),
        !crate::OVER_V2
    );
    assert_eq!(
        subagent_updates(&seen, &parent).last(),
        Some(&state(&child.0, ended(StopReason::Cancelled)))
    );
}

/// An agent announces at most [`MAX_SUBAGENTS`] children: the next one is refused, not given on,
/// and not followed.
#[tokio::test]
async fn announcements_beyond_the_most_children_are_refused_and_not_given_on() {
    let (connection, mut received) = connected(fake::Options::default()).await;
    let parent = connection.new_session(&std::env::temp_dir()).await.unwrap();

    connection
        .prompt_text(&parent, &format!("subagent-flood {}", MAX_SUBAGENTS + 1))
        .await
        .unwrap();

    let events = drain(&mut received);
    assert_eq!(said(&events, &parent), "flooded");
    let announced = subagent_updates(&events, &parent);
    assert_eq!(announced.len(), MAX_SUBAGENTS);
    let last = id(&format!("{parent}-flood-{}", MAX_SUBAGENTS + 1));
    assert!(!announced.iter().any(|update| update.child == last));
    // Not a child: anything may be sent for it (the agent refuses it), nothing is refused here.
    assert!(!is_refused(&connection.cancel(&last)));
}

/// An announcement refused (another parent's child, the parent itself, an ancestor) is not given
/// on: only those followed are.
#[tokio::test]
async fn a_refused_announcement_is_not_given_on() {
    let (connection, mut received) = connected(fake::Options::default()).await;
    let parent = connection.new_session(&std::env::temp_dir()).await.unwrap();

    let mut events = Vec::new();
    let (stop, ()) = tokio::join!(connection.prompt_text(&parent, "subagent-misbehave"), async {
        loop {
            let event = received.recv().await.unwrap();
            if let Update::PermissionRequested(request) = &event.update {
                connection
                    .answer_permission(request.id, PermissionAnswer::Cancelled)
                    .unwrap();
                break;
            }
            events.push(event);
        }
    });
    assert_eq!(stop.unwrap(), StopReason::EndTurn);

    events.extend(drain(&mut received));
    let titles: Vec<Option<&str>> = events
        .iter()
        .filter_map(|event| match &event.update {
            Update::Subagent(update) => Some(match &update.title {
                Patch::Set(title) => Some(title.as_str()),
                _ => None,
            }),
            _ => None,
        })
        .collect();
    // `Early` and `Mine` are followed; `Stolen`, `Myself` and `Cycle` are not given on.
    assert_eq!(titles, [Some("Early"), Some("Mine")], "{events:#?}");
}
