//! Permission requests and questions against the fake agent, in-process: they wait for the user,
//! answers are checked before they are sent, cancelling the turn or stopping answers them
//! "cancelled", and the session `RequiresAction` meanwhile.

#[path = "../src/bin/fake-agent/agent.rs"]
#[allow(dead_code, reason = "the fake agent's other options are for other tests")]
mod fake;

/// Whether the fake agent speaks v2 too (else v1 only: the client falls back to v1); the suite of `requests_v2.rs` speaks it.
#[allow(dead_code, reason = "included by the v2 suite, which has its own")]
const OVER_V2: bool = false;

use gargouille_agent::{Connection, Error};
use gargouille_model::agent::{
    ChoiceOption, CloseReason, DiffPatch, Event, FieldKind, FileChange, FileOperation, Location, MessageChunk,
    MessageRole, PermissionAnswer, PermissionKind, PermissionRequest, Question, QuestionAnswer, RequestAnswer,
    RequestId, SessionId, SessionState, StopReason, TextFormat, ToolContent, ToolKind, ToolStatus, Update, Value,
};
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;

/// A connection to the fake agent, a session, and what it streams.
async fn session() -> (Connection, SessionId, Events) {
    let (client, agent) = tokio::io::duplex(64 * 1024);
    let (agent_reader, agent_writer) = tokio::io::split(agent);
    tokio::spawn(fake::serve(
        agent_reader,
        agent_writer,
        fake::Options::default().speaking_v2(crate::OVER_V2),
    ));
    let (client_reader, client_writer) = tokio::io::split(client);
    let (events, received) = mpsc::unbounded_channel();
    let connection = Connection::connect(client_reader, client_writer, move |event| {
        let _ = events.send(event);
    })
    .await
    .unwrap();
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();
    (
        connection,
        session,
        Events {
            received,
            seen: Vec::new(),
        },
    )
}

/// What the connection gave, read as it comes.
struct Events {
    received: mpsc::UnboundedReceiver<Event>,
    seen: Vec<Event>,
}

impl Events {
    /// The next request asked.
    async fn asked(&mut self) -> Event {
        loop {
            let event = self.received.recv().await.expect("the connection gives events");
            self.seen.push(event.clone());
            if matches!(event.update, Update::PermissionRequested(_) | Update::QuestionAsked(_)) {
                return event;
            }
        }
    }

    async fn permission(&mut self) -> PermissionRequest {
        match self.asked().await.update {
            Update::PermissionRequested(request) => request,
            other => panic!("not a permission request: {other:?}"),
        }
    }

    async fn question(&mut self) -> Question {
        match self.asked().await.update {
            Update::QuestionAsked(question) => question,
            other => panic!("not a question: {other:?}"),
        }
    }

    /// Every update so far.
    fn all(&mut self) -> Vec<Update> {
        while let Ok(event) = self.received.try_recv() {
            self.seen.push(event);
        }
        self.seen.iter().map(|event| event.update.clone()).collect()
    }

    fn said(&mut self) -> String {
        self.all()
            .iter()
            .filter_map(|update| match update {
                Update::Message(MessageChunk {
                    role: MessageRole::Agent,
                    text,
                    ..
                }) => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    fn closed(&mut self) -> Vec<(RequestId, CloseReason)> {
        self.all()
            .into_iter()
            .filter_map(|update| match update {
                Update::RequestClosed { id, why } => Some((id, why)),
                _ => None,
            })
            .collect()
    }

    fn states(&mut self) -> Vec<SessionState> {
        self.all()
            .into_iter()
            .filter_map(|update| match update {
                Update::State(state) => Some(state),
                _ => None,
            })
            .collect()
    }
}

/// Whether the suite runs over ACP v2.
fn over_v2() -> bool {
    crate::OVER_V2
}

/// Why a request a cancelled turn left waiting closed: answered "cancelled" by the client over
/// v1; withdrawn by the agent (`$/cancel_request`) over v2, where the client answers nothing.
fn closed_by_the_cancel() -> CloseReason {
    if over_v2() {
        CloseReason::Withdrawn
    } else {
        CloseReason::TurnCancelled
    }
}

fn idle(stop_reason: StopReason) -> SessionState {
    SessionState::Idle {
        stop_reason,
        error: None,
    }
}

#[tokio::test]
async fn a_permission_request_shows_the_tool_call_and_waits_for_the_users_choice() {
    for option in ["allow", "allow-always", "reject", "reject-always"] {
        let (connection, session, mut events) = session().await;

        let (stop, request) = tokio::join!(connection.prompt_text(&session, "permission"), async {
            let request = events.permission().await;
            // Nothing is answered meanwhile.
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            assert_eq!(events.closed(), []);
            connection
                .answer_permission(request.id, PermissionAnswer::Selected(option.into()))
                .unwrap();
            request
        });

        assert_eq!(stop.unwrap(), StopReason::EndTurn);
        assert_eq!(events.said(), format!("selected {option}"));
        assert_eq!(events.closed(), [(request.id, CloseReason::Answered)]);
        assert_eq!(request.session, session);
        let call = request.tool_call.as_ref().unwrap();
        assert_eq!(call.id, "edit-1");
        assert_eq!(call.title.as_deref(), Some("Edit README.md"));
        assert_eq!(call.kind, Some(ToolKind::Edit));
        assert_eq!(call.status, Some(ToolStatus::Pending));
        assert_eq!(
            call.locations,
            Some(vec![Location {
                path: "/project/README.md".into(),
                line: Some(1),
            }])
        );
        let diff = if over_v2() {
            ToolContent::Changes {
                changes: vec![FileChange {
                    operation: FileOperation::Modify,
                    path: "/project/README.md".into(),
                    old_path: None,
                    file_type: Some("text".into()),
                    mime_type: None,
                }],
                patch: Some(DiffPatch {
                    format: "git_patch".into(),
                    text: "diff --git /project/README.md /project/README.md\n--- /project/README.md\n\
                           +++ /project/README.md\n@@ -1,1 +1,1 @@\n-# Old\n+# New\n"
                        .into(),
                }),
            }
        } else {
            ToolContent::Diff {
                path: "/project/README.md".into(),
                old_text: Some("# Old\n".into()),
                new_text: "# New\n".into(),
            }
        };
        assert_eq!(
            call.content,
            Some(vec![ToolContent::Text("Fix the title".into()), diff])
        );
        // Over v2 the request has its own words: here the tool call's title.
        let title = over_v2().then(|| "Edit README.md".to_owned());
        assert_eq!(request.title, title);
        assert_eq!(call.raw_input.as_deref(), Some(r#"{"path":"/project/README.md"}"#));
        let options: Vec<_> = request
            .options
            .iter()
            .map(|option| (option.id.as_str(), option.kind))
            .collect();
        assert_eq!(
            options,
            [
                ("allow", PermissionKind::AllowOnce),
                ("allow-always", PermissionKind::AllowAlways),
                ("reject", PermissionKind::RejectOnce),
                ("reject-always", PermissionKind::RejectAlways),
            ]
        );
    }
}

#[tokio::test]
async fn the_session_requires_action_while_a_request_waits() {
    let (connection, session, mut events) = session().await;

    let (stop, ()) = tokio::join!(connection.prompt_text(&session, "permission"), async {
        let request = events.permission().await;
        connection
            .answer_permission(request.id, PermissionAnswer::Cancelled)
            .unwrap();
    });

    assert_eq!(stop.unwrap(), StopReason::EndTurn);
    assert_eq!(events.said(), "cancelled");
    assert_eq!(
        events.states(),
        [
            SessionState::Running,
            SessionState::RequiresAction,
            SessionState::Running,
            idle(StopReason::EndTurn)
        ]
    );
    // The request comes before `RequiresAction`, and closes before `Running` again.
    let updates = events.all();
    let at = |wanted: fn(&Update) -> bool| updates.iter().position(wanted).unwrap();
    assert!(
        at(|update| matches!(update, Update::PermissionRequested(_)))
            < at(|update| *update == Update::State(SessionState::RequiresAction))
    );
    assert!(
        at(|update| matches!(update, Update::RequestClosed { .. }))
            < updates
                .iter()
                .rposition(|update| *update == Update::State(SessionState::Running))
                .unwrap()
    );
}

#[tokio::test]
async fn an_answer_not_offered_or_to_no_request_is_refused_and_nothing_is_sent() {
    let (connection, session, mut events) = session().await;

    let (stop, ()) = tokio::join!(connection.prompt_text(&session, "permission"), async {
        let request = events.permission().await;
        let refused = connection.answer_permission(request.id, PermissionAnswer::Selected("yolo".into()));
        assert!(
            matches!(&refused, Err(Error::Answer(problems)) if problems[0].to_string() == r#""yolo" is not one of the options offered"#),
            "{refused:?}"
        );
        assert!(matches!(
            connection.answer_question(request.id, QuestionAnswer::Decline),
            Err(Error::Answer(_))
        ));
        assert!(matches!(
            connection.answer_permission(RequestId(u64::MAX), PermissionAnswer::Cancelled),
            Err(Error::UnknownRequest(RequestId(u64::MAX)))
        ));
        connection
            .answer_permission(request.id, PermissionAnswer::Selected("reject".into()))
            .unwrap();
        // Closed: answered once.
        let again = connection.answer_permission(request.id, PermissionAnswer::Cancelled);
        assert!(
            matches!(again, Err(Error::UnknownRequest(id)) if id == request.id),
            "{again:?}"
        );
    });

    assert_eq!(stop.unwrap(), StopReason::EndTurn);
    assert_eq!(events.said(), "selected reject");
}

#[tokio::test]
async fn a_question_has_a_field_of_every_kind() {
    let (connection, session, mut events) = session().await;

    let (stop, question) = tokio::join!(connection.prompt_text(&session, "question"), async {
        let question = events.question().await;
        connection.answer_question(question.id, QuestionAnswer::Cancel).unwrap();
        question
    });

    assert_eq!(stop.unwrap(), StopReason::EndTurn);
    assert_eq!(question.session, Some(session));
    assert_eq!(question.message, "Who are you?");
    // In the agent's order.
    let keys: Vec<_> = question.fields.iter().map(|field| field.key.as_str()).collect();
    let keys = keys.join(" ");
    assert_eq!(keys, "name email birthday age ratio tea colour size days tools mood");
    let field = |key: &str| question.fields.iter().find(|field| field.key == key).unwrap();
    let name = field("name");
    assert!(name.required);
    assert_eq!(name.title.as_deref(), Some("Name"));
    assert_eq!(
        name.kind,
        FieldKind::Text {
            format: None,
            min_length: Some(1),
            max_length: Some(20),
            default: None
        }
    );
    assert!(!field("email").required);
    assert_eq!(field("email").description.as_deref(), Some("Where to write"));
    assert!(matches!(
        field("email").kind,
        FieldKind::Text {
            format: Some(TextFormat::Email),
            ..
        }
    ));
    assert!(matches!(
        field("birthday").kind,
        FieldKind::Text {
            format: Some(TextFormat::Date),
            ..
        }
    ));
    assert_eq!(
        field("age").kind,
        FieldKind::Number {
            integer: true,
            minimum: Some(0.0),
            maximum: Some(150.0),
            default: Some(30.0)
        }
    );
    assert!(matches!(field("ratio").kind, FieldKind::Number { integer: false, .. }));
    assert_eq!(field("tea").kind, FieldKind::Boolean { default: Some(true) });
    let option = |value: &str, title: Option<&str>, description: Option<&str>| ChoiceOption {
        value: value.into(),
        title: title.map(Into::into),
        description: description.map(Into::into),
    };
    assert_eq!(
        field("colour").kind,
        FieldKind::Choice {
            options: vec![
                option("red", None, None),
                option("green", None, None),
                option("blue", None, None)
            ],
            multiple: false,
            min_items: None,
            max_items: None,
            default: Vec::new(),
        }
    );
    assert_eq!(
        field("size").kind,
        FieldKind::Choice {
            options: vec![
                option("s", Some("Small"), None),
                option("l", Some("Large"), Some("Roomy"))
            ],
            multiple: false,
            min_items: None,
            max_items: None,
            default: Vec::new(),
        }
    );
    assert!(matches!(
        field("days").kind,
        FieldKind::Choice {
            multiple: true,
            min_items: Some(1),
            max_items: Some(2),
            ..
        }
    ));
    assert!(
        matches!(&field("tools").kind, FieldKind::Choice { multiple: true, options, .. } if options[0] == option("git", Some("Git"), None))
    );
    assert!(
        matches!(&field("mood").kind, FieldKind::Other { raw } if serde_json::from_str::<serde_json::Value>(raw).unwrap() == json!({ "type": "_mood", "title": "Mood" }))
    );
    assert_eq!(field("mood").title.as_deref(), Some("Mood"));
}

fn answer(values: &[(&str, Value)]) -> QuestionAnswer {
    QuestionAnswer::Accept(
        values
            .iter()
            .map(|(key, value)| ((*key).to_owned(), value.clone()))
            .collect(),
    )
}

#[tokio::test]
async fn a_question_is_accepted_declined_or_cancelled() {
    let accepted = answer(&[
        ("name", Value::Text("Ada".into())),
        ("email", Value::Text("ada@example.com".into())),
        ("birthday", Value::Text("1815-12-10".into())),
        ("age", Value::Integer(36)),
        ("ratio", Value::Number(0.5)),
        ("tea", Value::Boolean(false)),
        ("colour", Value::Text("green".into())),
        ("size", Value::Text("l".into())),
        ("days", Value::Choices(vec!["mon".into(), "wed".into()])),
        ("tools", Value::Choices(vec!["cargo".into()])),
    ]);
    let cases = [
        (
            accepted,
            r#"accepted {"age":36,"birthday":"1815-12-10","colour":"green","days":["mon","wed"],"email":"ada@example.com","name":"Ada","ratio":0.5,"size":"l","tea":false,"tools":["cargo"]}"#,
        ),
        (
            answer(&[("name", Value::Text("Ada".into()))]),
            r#"accepted {"name":"Ada"}"#,
        ),
        (QuestionAnswer::Decline, "declined"),
        (QuestionAnswer::Cancel, "cancelled"),
    ];
    for (given, said) in cases {
        let (connection, session, mut events) = session().await;

        let (stop, id) = tokio::join!(connection.prompt_text(&session, "question"), async {
            let question = events.question().await;
            connection.answer_question(question.id, given.clone()).unwrap();
            question.id
        });

        assert_eq!(stop.unwrap(), StopReason::EndTurn);
        assert_eq!(events.said(), said);
        assert_eq!(events.closed(), [(id, CloseReason::Answered)]);
    }
}

/// The user's answer is told in the connection's events once accepted, before it is sent: before
/// the request closes, so before anything the agent says after reading it. A refused answer is
/// not told.
#[tokio::test]
async fn an_answer_is_told_before_the_request_closes_and_a_refused_one_never() {
    let (connection, asking, mut events) = session().await;
    let (stop, id) = tokio::join!(connection.prompt_text(&asking, "question"), async {
        let question = events.question().await;
        let refused = connection.answer_question(question.id, answer(&[("age", Value::Integer(200))]));
        assert!(matches!(refused, Err(Error::Answer(_))), "{refused:?}");
        connection
            .answer_question(question.id, QuestionAnswer::Decline)
            .unwrap();
        question.id
    });
    assert_eq!(stop.unwrap(), StopReason::EndTurn);
    assert_eq!(
        answers_and_closes(&mut events),
        [
            Update::RequestAnswered {
                id,
                answer: RequestAnswer::Question(QuestionAnswer::Decline),
            },
            Update::RequestClosed {
                id,
                why: CloseReason::Answered,
            },
            said("declined"),
        ],
        "told once, before its close and the agent's reply"
    );

    let (connection, asking, mut events) = session().await;
    let (stop, id) = tokio::join!(connection.prompt_text(&asking, "permission"), async {
        let request = events.permission().await;
        connection
            .answer_permission(request.id, PermissionAnswer::Selected("allow".into()))
            .unwrap();
        request.id
    });
    assert_eq!(stop.unwrap(), StopReason::EndTurn);
    assert_eq!(
        answers_and_closes(&mut events),
        [
            Update::RequestAnswered {
                id,
                answer: RequestAnswer::Permission(PermissionAnswer::Selected("allow".into())),
            },
            Update::RequestClosed {
                id,
                why: CloseReason::Answered,
            },
            said("selected allow"),
        ]
    );
}

/// The answers and closes told, and what the agent said, in order: an answer or a close as it
/// is, what the agent said as one message (its chunks together).
fn answers_and_closes(events: &mut Events) -> Vec<Update> {
    let mut told: Vec<Update> = Vec::new();
    for update in events.all() {
        match update {
            Update::RequestAnswered { .. } | Update::RequestClosed { .. } => told.push(update),
            Update::Message(MessageChunk {
                role: MessageRole::Agent,
                text,
                ..
            }) => match told.last_mut() {
                Some(Update::Message(said)) => said.text.push_str(&text),
                _ => told.push(said(&text)),
            },
            _ => {}
        }
    }
    told
}

/// What the agent said, as [`answers_and_closes`] gives it.
fn said(text: &str) -> Update {
    Update::Message(MessageChunk {
        role: MessageRole::Agent,
        id: None,
        text: text.into(),
        replaces: false,
    })
}

#[tokio::test]
async fn an_answer_that_does_not_fit_the_form_is_refused_by_field_and_nothing_is_sent() {
    let (connection, session, mut events) = session().await;

    let (stop, ()) = tokio::join!(connection.prompt_text(&session, "question"), async {
        let question = events.question().await;
        let refused = connection.answer_question(
            question.id,
            answer(&[
                ("email", Value::Text("ada".into())),
                ("birthday", Value::Text("1815-13-10".into())),
                ("age", Value::Integer(200)),
                ("ratio", Value::Number(1.5)),
                ("tea", Value::Text("yes".into())),
                ("colour", Value::Text("pink".into())),
                ("days", Value::Choices(vec!["mon".into(), "tue".into(), "wed".into()])),
                ("mood", Value::Text("fine".into())),
                ("extra", Value::Integer(1)),
            ]),
        );
        let Err(Error::Answer(problems)) = refused else {
            panic!("not refused: {refused:?}");
        };
        let fields: Vec<_> = problems
            .iter()
            .map(|problem| problem.field.as_deref().unwrap())
            .collect();
        assert_eq!(
            fields,
            [
                "email", "birthday", "age", "ratio", "tea", "colour", "days", "mood", "extra", "name"
            ]
        );
        assert_eq!(problems.last().unwrap().to_string(), "name: required");
        // Still waiting: declined, as the agent then says.
        connection
            .answer_question(question.id, QuestionAnswer::Decline)
            .unwrap();
    });

    assert_eq!(stop.unwrap(), StopReason::EndTurn);
    assert_eq!(events.said(), "declined");
}

#[tokio::test]
async fn cancelling_the_turn_answers_what_waits_cancelled() {
    let (connection, session, mut events) = session().await;

    let (stop, ids) = tokio::join!(connection.prompt_text(&session, "permission-wait"), async {
        let mut ids = vec![events.asked().await, events.asked().await];
        ids.sort_by_key(|event| matches!(event.update, Update::QuestionAsked(_)));
        assert_eq!(events.states().last(), Some(&SessionState::RequiresAction));
        connection.cancel(&session).unwrap();
        ids.into_iter()
            .map(|event| match event.update {
                Update::PermissionRequested(request) => request.id,
                Update::QuestionAsked(question) => question.id,
                _ => unreachable!(),
            })
            .collect::<Vec<_>>()
    });

    assert_eq!(stop.unwrap(), StopReason::Cancelled);
    assert_eq!(events.said(), "permission cancelled, question cancelled");
    let mut closed = events.closed();
    closed.sort_by_key(|(id, _)| *id);
    assert_eq!(
        closed,
        [(ids[0], closed_by_the_cancel()), (ids[1], closed_by_the_cancel())]
    );
    assert_eq!(events.states().last(), Some(&idle(StopReason::Cancelled)));
    assert!(matches!(
        connection.answer_permission(ids[0], PermissionAnswer::Cancelled),
        Err(Error::UnknownRequest(_))
    ));
}

/// `stop` while a turn waits for the user: what waits is answered "cancelled", and the turn
/// ends though the agent never ends it (`permission-wait` waits for a `session/cancel` `stop`
/// does not send).
#[tokio::test]
async fn stopping_answers_what_waits_cancelled() {
    let (connection, session, mut events) = session().await;

    let turn = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        tokio::join!(connection.prompt_text(&session, "permission-wait"), async {
            let mut ids: Vec<RequestId> = Vec::new();
            for _ in 0..2 {
                ids.push(match events.asked().await.update {
                    Update::PermissionRequested(request) => request.id,
                    Update::QuestionAsked(question) => question.id,
                    _ => unreachable!(),
                });
            }
            connection.stop().await.unwrap();
            ids.sort();
            ids
        })
    })
    .await;

    let (stop, ids) = turn.expect("the turn ends when the connection stops");
    let mut closed = events.closed();
    closed.sort_by_key(|(id, _)| *id);
    assert_eq!(closed, [(ids[0], CloseReason::Stopped), (ids[1], CloseReason::Stopped)]);
    if over_v2() {
        // `stop` closes the session (v2's baseline): its turn ends cancelled.
        assert_eq!(stop.unwrap(), StopReason::Cancelled);
        return;
    }
    assert!(matches!(stop, Err(Error::Stopped)), "{stop:?}");
    let states = events.states();
    // Never `Running` again: the turn ends, however the agent ended it.
    assert_eq!(states[..2], [SessionState::Running, SessionState::RequiresAction]);
    assert!(matches!(states[2..], [SessionState::Idle { .. }]), "{states:?}");
}

/// A request the agent sent before it read `session/cancel` arrives once the turn is cancelled:
/// answered "cancelled" at once, never shown.
#[tokio::test]
async fn a_request_arriving_once_the_turn_is_cancelled_is_answered_cancelled_unseen() {
    let (connection, session, mut events) = session().await;

    let turn = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        tokio::join!(connection.prompt_text(&session, "permission-late"), async {
            loop {
                let event = events.received.recv().await.unwrap();
                events.seen.push(event.clone());
                if event.update == Update::State(SessionState::Running) {
                    break;
                }
            }
            connection.cancel(&session).unwrap();
        })
    })
    .await;

    let (stop, ()) = turn.expect("the cancelled turn ends without the user");
    assert_eq!(stop.unwrap(), StopReason::Cancelled);
    assert_eq!(events.said(), "cancelled");
    let closed = events.closed();
    // Over v2 the agent answers it itself: the client never hears of it.
    if over_v2() {
        assert_eq!(closed, []);
    } else {
        assert_eq!(closed.len(), 1);
        assert_eq!(closed[0].1, CloseReason::TurnCancelled);
    }
    assert!(
        !events
            .all()
            .iter()
            .any(|update| matches!(update, Update::PermissionRequested(_)))
    );
    assert_eq!(events.states(), [SessionState::Running, idle(StopReason::Cancelled)]);
}

#[tokio::test]
async fn a_question_in_url_mode_is_refused_with_invalid_params() {
    let (connection, session, mut events) = session().await;

    assert_eq!(
        connection.prompt_text(&session, "url-question").await.unwrap(),
        StopReason::EndTurn
    );

    assert_eq!(events.said(), "refused -32602");
    assert!(
        !events
            .all()
            .iter()
            .any(|update| matches!(update, Update::QuestionAsked(_)))
    );
}

#[tokio::test]
async fn a_request_the_agent_withdraws_closes() {
    let (connection, session, mut events) = session().await;

    assert_eq!(
        connection.prompt_text(&session, "withdraw").await.unwrap(),
        StopReason::EndTurn
    );

    // Answered "cancelled", as asked.
    assert_eq!(events.said(), "cancelled");
    let closed = events.closed();
    assert_eq!(closed.len(), 1);
    assert_eq!(closed[0].1, CloseReason::Withdrawn);
    assert_eq!(events.states().last(), Some(&idle(StopReason::EndTurn)));
}

#[tokio::test]
async fn a_question_scoped_to_a_request_belongs_to_no_session() {
    let (connection, session, mut events) = session().await;

    let (stop, asked) = tokio::join!(connection.prompt_text(&session, "request-question"), async {
        let asked = events.asked().await;
        let Update::QuestionAsked(question) = &asked.update else {
            panic!("not a question: {asked:?}");
        };
        connection
            .answer_question(question.id, answer(&[("name", Value::Text("Ada".into()))]))
            .unwrap();
        asked
    });

    assert_eq!(stop.unwrap(), StopReason::EndTurn);
    assert_eq!(asked.session, None);
    assert!(matches!(&asked.update, Update::QuestionAsked(question) if question.session.is_none()));
    assert_eq!(events.said(), r#"accepted {"name":"Ada"}"#);
    // Not the session's: it never required action.
    assert!(!events.states().contains(&SessionState::RequiresAction));
}

/// The order on the wire, read from a hand-written agent: `session/cancel`, then the answer; and
/// as told: the request closed, then the tool call cancelled.
#[tokio::test]
async fn a_cancelled_turn_sends_session_cancel_then_answers_the_permission_request() {
    let (client, agent) = tokio::io::duplex(64 * 1024);
    let (agent_reader, mut agent_writer) = tokio::io::split(agent);
    let (sent, mut client_sent) = mpsc::unbounded_channel::<serde_json::Value>();
    tokio::spawn(async move {
        let mut lines = BufReader::new(agent_reader).lines();
        let mut write = async |message: serde_json::Value| {
            agent_writer.write_all(format!("{message}\n").as_bytes()).await.unwrap();
        };
        while let Ok(Some(line)) = lines.next_line().await {
            let message: serde_json::Value = serde_json::from_str(&line).unwrap();
            let id = message["id"].clone();
            match message["method"].as_str() {
                Some("initialize") => {
                    write(json!({ "jsonrpc": "2.0", "id": id, "result": { "protocolVersion": 1, "agentCapabilities": {} } })).await;
                }
                Some("session/new") => {
                    write(json!({ "jsonrpc": "2.0", "id": id, "result": { "sessionId": "s" } })).await;
                }
                Some("session/prompt") => {
                    write(json!({ "jsonrpc": "2.0", "method": "session/update", "params": {
                        "sessionId": "s",
                        "update": { "sessionUpdate": "tool_call", "toolCallId": "t", "title": "Run", "status": "in_progress" },
                    } }))
                    .await;
                    write(
                        json!({ "jsonrpc": "2.0", "id": "ask", "method": "session/request_permission", "params": {
                        "sessionId": "s",
                        "toolCall": { "toolCallId": "t", "title": "Run" },
                        "options": [{ "optionId": "ok", "name": "Allow", "kind": "allow_once" }],
                    } }),
                    )
                    .await;
                    let _ = sent.send(message.clone());
                    // Ends the turn once both arrived.
                    let first = lines.next_line().await.unwrap().unwrap();
                    let second = lines.next_line().await.unwrap().unwrap();
                    let _ = sent.send(serde_json::from_str(&first).unwrap());
                    let _ = sent.send(serde_json::from_str(&second).unwrap());
                    write(json!({ "jsonrpc": "2.0", "id": id, "result": { "stopReason": "cancelled" } })).await;
                }
                _ => {}
            }
        }
    });
    let (client_reader, client_writer) = tokio::io::split(client);
    let (events, mut received) = mpsc::unbounded_channel();
    let connection = Connection::connect(client_reader, client_writer, move |event| {
        let _ = events.send(event);
    })
    .await
    .unwrap();
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();

    let (stop, ()) = tokio::join!(connection.prompt_text(&session, "go"), async {
        loop {
            let event: Event = received.recv().await.unwrap();
            if matches!(event.update, Update::PermissionRequested(_)) {
                break;
            }
        }
        connection.cancel(&session).unwrap();
    });

    assert_eq!(stop.unwrap(), StopReason::Cancelled);
    let told: Vec<Update> = std::iter::from_fn(|| received.try_recv().ok().map(|event| event.update))
        .filter(|update| !matches!(update, Update::State(_)))
        .collect();
    assert!(
        matches!(
            &told[..],
            [
                Update::RequestClosed {
                    why: CloseReason::TurnCancelled,
                    ..
                },
                Update::ToolCall(call),
            ] if call.id == "t" && call.status == Some(ToolStatus::Cancelled)
        ),
        "{told:?}"
    );
    assert_eq!(client_sent.recv().await.unwrap()["method"], "session/prompt");
    let cancel = client_sent.recv().await.unwrap();
    assert_eq!(cancel["method"], "session/cancel", "{cancel}");
    let answer = client_sent.recv().await.unwrap();
    assert_eq!(
        answer,
        json!({ "jsonrpc": "2.0", "id": "ask", "result": { "outcome": { "outcome": "cancelled" } } })
    );
}

/// A hand-written agent with one session `s`: a prompt tells tool call `t` running; each sender
/// on the returned one makes it ask a permission, told once written; the turn ends `cancelled`
/// once `session/cancel` and an answer to everything asked arrived.
fn racing_agent(
    reader: impl tokio::io::AsyncRead + Unpin + Send + 'static,
    mut writer: impl tokio::io::AsyncWrite + Unpin + Send + 'static,
) -> mpsc::UnboundedSender<tokio::sync::oneshot::Sender<()>> {
    let (ask, mut asked) = mpsc::unbounded_channel::<tokio::sync::oneshot::Sender<()>>();
    tokio::spawn(async move {
        let mut lines = BufReader::new(reader).lines();
        let (mut prompt, mut cancelled, mut waiting, mut next) = (None, false, 0_u32, 0_u32);
        loop {
            let message: serde_json::Value = tokio::select! {
                line = lines.next_line() => match line {
                    Ok(Some(line)) => serde_json::from_str(&line).unwrap(),
                    _ => return,
                },
                Some(written) = asked.recv() => {
                    next += 1;
                    waiting += 1;
                    let request = json!({ "jsonrpc": "2.0", "id": format!("ask-{next}"), "method": "session/request_permission", "params": {
                        "sessionId": "s",
                        "toolCall": { "toolCallId": "t", "title": "Run" },
                        "options": [{ "optionId": "ok", "name": "Allow", "kind": "allow_once" }],
                    } });
                    writer.write_all(format!("{request}\n").as_bytes()).await.unwrap();
                    let _ = written.send(());
                    continue;
                }
            };
            let id = message["id"].clone();
            let answer = match message["method"].as_str() {
                Some("initialize") => Some(json!({ "protocolVersion": 1, "agentCapabilities": {} })),
                Some("session/new") => Some(json!({ "sessionId": "s" })),
                Some("session/prompt") => {
                    prompt = Some(id.clone());
                    let update = json!({ "jsonrpc": "2.0", "method": "session/update", "params": {
                        "sessionId": "s",
                        "update": { "sessionUpdate": "tool_call", "toolCallId": "t", "title": "Run", "status": "in_progress" },
                    } });
                    writer.write_all(format!("{update}\n").as_bytes()).await.unwrap();
                    None
                }
                Some("session/cancel") => {
                    cancelled = true;
                    None
                }
                _ => {
                    // An answer.
                    waiting -= 1;
                    None
                }
            };
            if let Some(result) = answer {
                let reply = json!({ "jsonrpc": "2.0", "id": id, "result": result });
                writer.write_all(format!("{reply}\n").as_bytes()).await.unwrap();
            }
            if cancelled
                && waiting == 0
                && let Some(id) = prompt.take()
            {
                let reply = json!({ "jsonrpc": "2.0", "id": id, "result": { "stopReason": "cancelled" } });
                writer.write_all(format!("{reply}\n").as_bytes()).await.unwrap();
            }
        }
    });
    ask
}

/// A request racing the cancel is either shown before it, and closed with the turn, or arrives
/// after it and is never shown: never shown once the cancel told anything.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_request_racing_the_cancel_is_never_shown_once_the_cancel_began() {
    for round in 0..200 {
        let (client, agent) = tokio::io::duplex(64 * 1024);
        let (agent_reader, agent_writer) = tokio::io::split(agent);
        let ask = racing_agent(agent_reader, agent_writer);
        let (client_reader, client_writer) = tokio::io::split(client);
        let (events, mut received) = mpsc::unbounded_channel();
        let connection = Connection::connect(client_reader, client_writer, move |event: Event| {
            let _ = events.send(event.update);
        })
        .await
        .unwrap();
        let session = connection.new_session(&std::env::temp_dir()).await.unwrap();

        let turn = tokio::time::timeout(std::time::Duration::from_secs(10), async {
            tokio::join!(connection.prompt_text(&session, "go"), async {
                loop {
                    if let Update::ToolCall(_) = received.recv().await.unwrap() {
                        break;
                    }
                }
                // On the wire before `session/cancel`: the client reads it while it cancels.
                let (written, sent) = tokio::sync::oneshot::channel();
                ask.send(written).unwrap();
                sent.await.unwrap();
                // Each round a little later.
                for _ in 0..round % 20 {
                    tokio::task::yield_now().await;
                }
                connection.cancel(&session).unwrap();
            })
        })
        .await;

        let (stop, ()) = turn.expect("the cancelled turn ends without the user");
        assert_eq!(stop.unwrap(), StopReason::Cancelled);
        let told: Vec<Update> = std::iter::from_fn(|| received.try_recv().ok()).collect();
        let cancel = told
            .iter()
            .position(|update| matches!(update, Update::ToolCall(call) if call.status == Some(ToolStatus::Cancelled)))
            .expect("the tool call is cancelled");
        assert!(
            !told[cancel..].iter().any(|update| matches!(
                update,
                Update::PermissionRequested(_) | Update::State(SessionState::RequiresAction)
            )),
            "round {round}: {told:?}"
        );
        assert_eq!(
            told.iter()
                .filter(|update| matches!(
                    update,
                    Update::RequestClosed {
                        why: CloseReason::TurnCancelled,
                        ..
                    }
                ))
                .count(),
            1,
            "round {round}: {told:?}"
        );
    }
}
