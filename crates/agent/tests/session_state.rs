//! What an agent tells about a session besides the conversation, against the fake agent in this
//! process: config options and setting them, plans, commands, usage, notices, compactions, the
//! session's title, and the tool calls of a cancelled turn.

#[path = "../src/bin/fake-agent/agent.rs"]
#[allow(dead_code, reason = "the fake agent's other options are for other tests")]
mod fake;

/// Whether the fake agent speaks v2 too (else v1 only: the client falls back to v1); the suite of `session_state_v2.rs` speaks it.
#[allow(dead_code, reason = "included by the v2 suite, which has its own")]
const OVER_V2: bool = false;

use gargouille_agent::{Connection, Error};
use gargouille_model::agent::{
    Command, CompactionStatus, ConfigCategory, ConfigChoice, ConfigChoices, ConfigError, ConfigGroup, ConfigKind,
    ConfigOption, ConfigValue, Cost, Event, NoticeSeverity, Patch, Plan, PlanEntry, PlanPriority, PlanStatus,
    SessionId, SessionState, StopReason, SummaryContent, ToolCall, ToolStatus, Update,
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

/// A connection whose sessions have the fake's config options.
async fn configured() -> (Connection, mpsc::UnboundedReceiver<Event>) {
    connected(fake::Options {
        session_config: Some(fake::FakeConfig::default()),
        ..fake::Options::default()
    })
    .await
}

fn drain(received: &mut mpsc::UnboundedReceiver<Event>) -> Vec<Update> {
    std::iter::from_fn(|| received.try_recv().ok().map(|event| event.update)).collect()
}

/// What `prompt` told in a new session, between `Running` and `Idle`.
async fn told(connection: &Connection, received: &mut mpsc::UnboundedReceiver<Event>, prompt: &str) -> Vec<Update> {
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();
    told_in(connection, received, &session, prompt).await
}

/// What `prompt` told in `session`, between `Running` and `Idle`.
async fn told_in(
    connection: &Connection,
    received: &mut mpsc::UnboundedReceiver<Event>,
    session: &SessionId,
    prompt: &str,
) -> Vec<Update> {
    drain(received);
    assert_eq!(
        connection.prompt_text(session, prompt).await.unwrap(),
        StopReason::EndTurn
    );
    let updates = drain(received);
    assert_eq!(updates.first(), Some(&Update::State(SessionState::Running)));
    assert_eq!(
        updates.last(),
        Some(&Update::State(SessionState::Idle {
            stop_reason: StopReason::EndTurn,
            error: None,
        }))
    );
    updates[1..updates.len() - 1].to_vec()
}

fn choice(value: &str, name: &str) -> ConfigChoice {
    ConfigChoice {
        value: value.into(),
        name: name.into(),
        description: None,
    }
}

/// The fake's options: `model`, `effort` (`high` with `smart` only) and `fast`.
fn options(model: &str, effort: &str, fast: bool) -> Vec<ConfigOption> {
    let mut efforts = vec![choice("low", "LOW"), choice("medium", "MEDIUM")];
    if model == "smart" {
        efforts.push(choice("high", "HIGH"));
    }
    vec![
        ConfigOption {
            id: "model".into(),
            name: "Model".into(),
            description: None,
            category: Some(ConfigCategory::Model),
            kind: ConfigKind::Select {
                current: model.into(),
                options: ConfigChoices::Grouped(vec![
                    ConfigGroup {
                        id: "recommended".into(),
                        name: "Recommended".into(),
                        options: vec![ConfigChoice {
                            description: Some("For everyday tasks".into()),
                            ..choice("fast", "Fast")
                        }],
                    },
                    ConfigGroup {
                        id: "more".into(),
                        name: "More".into(),
                        options: vec![choice("smart", "Smart")],
                    },
                ]),
            },
        },
        ConfigOption {
            id: "effort".into(),
            name: "Effort".into(),
            description: None,
            category: Some(ConfigCategory::ThoughtLevel),
            kind: ConfigKind::Select {
                current: effort.into(),
                options: ConfigChoices::Flat(efforts),
            },
        },
        ConfigOption {
            id: "fast".into(),
            name: "Fast mode".into(),
            description: Some("Answers sooner".into()),
            category: Some(ConfigCategory::Speed),
            kind: ConfigKind::Boolean { current: fast },
        },
    ]
}

#[tokio::test]
async fn a_new_session_comes_with_its_config_options_in_the_agents_order() {
    let (connection, mut received) = configured().await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();

    let events: Vec<Event> = std::iter::from_fn(|| received.try_recv().ok()).collect();
    assert_eq!(
        events,
        [Event {
            session: Some(session.clone()),
            update: Update::ConfigOptions(options("fast", "low", false)),
        }]
    );
    assert_eq!(connection.config_options(&session), options("fast", "low", false));
}

#[tokio::test]
async fn a_session_without_config_options_has_none_to_set() {
    let (connection, mut received) = connected(fake::Options::default()).await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();

    assert_eq!(drain(&mut received), []);
    assert_eq!(connection.config_options(&session), []);
    assert!(matches!(
        connection
            .set_config_option(&session, "model", ConfigValue::Id("smart".into()))
            .await,
        Err(Error::Config(ConfigError::UnknownOption(id))) if id == "model"
    ));
}

#[tokio::test]
async fn setting_an_option_publishes_all_of_them_as_the_agent_answered() {
    let (connection, mut received) = configured().await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();
    drain(&mut received);

    // The model offers more efforts.
    let answered = connection
        .set_config_option(&session, "model", ConfigValue::Id("smart".into()))
        .await
        .unwrap();
    assert_eq!(answered, options("smart", "low", false));
    connection
        .set_config_option(&session, "effort", ConfigValue::Id("high".into()))
        .await
        .unwrap();
    connection
        .set_config_option(&session, "fast", ConfigValue::Boolean(true))
        .await
        .unwrap();
    // Back to a model without `high`: the agent changes the effort too.
    connection
        .set_config_option(&session, "model", ConfigValue::Id("fast".into()))
        .await
        .unwrap();

    assert_eq!(
        drain(&mut received),
        [
            Update::ConfigOptions(options("smart", "low", false)),
            Update::ConfigOptions(options("smart", "high", false)),
            Update::ConfigOptions(options("smart", "high", true)),
            Update::ConfigOptions(options("fast", "low", true)),
        ]
    );
    assert_eq!(connection.config_options(&session), options("fast", "low", true));
}

#[tokio::test]
async fn a_value_not_offered_or_of_another_type_is_refused_without_asking_the_agent() {
    let (connection, mut received) = configured().await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();
    drain(&mut received);

    let refused = |result: gargouille_agent::Result<Vec<ConfigOption>>| match result {
        Err(Error::Config(error)) => error,
        other => panic!("not refused: {other:?}"),
    };
    // `high` only comes with `smart`.
    assert_eq!(
        refused(
            connection
                .set_config_option(&session, "effort", ConfigValue::Id("high".into()))
                .await
        ),
        ConfigError::NotOffered {
            option: "effort".into(),
            value: ConfigValue::Id("high".into())
        }
    );
    assert!(matches!(
        refused(
            connection
                .set_config_option(&session, "fast", ConfigValue::Id("true".into()))
                .await
        ),
        ConfigError::WrongType { .. }
    ));
    assert!(matches!(
        refused(
            connection
                .set_config_option(&session, "model", ConfigValue::Boolean(true))
                .await
        ),
        ConfigError::WrongType { .. }
    ));
    assert_eq!(
        refused(
            connection
                .set_config_option(&session, "speed", ConfigValue::Boolean(true))
                .await
        ),
        ConfigError::UnknownOption("speed".into())
    );
    // The agent never heard of them: nothing changed, nothing told.
    assert_eq!(drain(&mut received), []);
    assert_eq!(connection.config_options(&session), options("fast", "low", false));
}

#[tokio::test]
async fn the_agent_changing_its_options_replaces_them_an_unknown_type_dropped() {
    let (connection, mut received) = configured().await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();

    let updates = told_in(&connection, &mut received, &session, "config-update").await;

    // `dial`, of a type no version has, is not one.
    assert_eq!(updates, [Update::ConfigOptions(options("smart", "low", false))]);
    assert_eq!(connection.config_options(&session), options("smart", "low", false));
    // What can be set follows: `high` is offered now.
    connection
        .set_config_option(&session, "effort", ConfigValue::Id("high".into()))
        .await
        .unwrap();
}

/// The next `count` config options told.
async fn next_options(received: &mut mpsc::UnboundedReceiver<Event>, count: usize) -> Vec<Vec<ConfigOption>> {
    let mut told = Vec::new();
    while told.len() < count {
        let event = tokio::time::timeout(std::time::Duration::from_secs(10), received.recv())
            .await
            .expect("the options are told")
            .unwrap();
        if let Update::ConfigOptions(options) = event.update {
            told.push(options);
        }
    }
    told
}

#[tokio::test]
async fn options_answered_are_told_in_wire_order_before_an_update_right_after_them() {
    let (connection, mut received) = connected(fake::Options {
        session_config: Some(fake::FakeConfig::default()),
        at_config: fake::AtConfig::AnswerThenUpdate,
        ..fake::Options::default()
    })
    .await;

    // The agent changes the model itself right after answering: its update is the last word.
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();
    assert_eq!(
        next_options(&mut received, 2).await,
        [options("fast", "low", false), options("smart", "low", false)]
    );
    assert_eq!(connection.config_options(&session), options("smart", "low", false));

    let answered = connection
        .set_config_option(&session, "model", ConfigValue::Id("fast".into()))
        .await
        .unwrap();
    assert_eq!(answered, options("fast", "low", false));
    assert_eq!(
        next_options(&mut received, 2).await,
        [options("fast", "low", false), options("smart", "low", false)]
    );
    assert_eq!(connection.config_options(&session), options("smart", "low", false));
}

#[tokio::test]
async fn plans_are_replaced_whole_by_id_and_removed() {
    let (connection, mut received) = connected(fake::Options::default()).await;

    let updates = told(&connection, &mut received, "plans").await;

    assert_eq!(
        updates,
        [
            Update::Plan {
                id: "plan-1".into(),
                plan: Plan::Items(vec![PlanEntry {
                    content: "Read the issue".into(),
                    priority: PlanPriority::High,
                    status: PlanStatus::Pending,
                }]),
            },
            Update::Plan {
                id: "plan-2".into(),
                plan: Plan::Markdown {
                    content: "# Plan\n\n1. Fix it\n".into(),
                    path: None,
                },
            },
            // Emptied, not removed.
            Update::Plan {
                id: "plan-1".into(),
                plan: Plan::Items(Vec::new()),
            },
            Update::PlanRemoved { id: "plan-2".into() },
            // Never sent: whoever holds the plans ignores it.
            Update::PlanRemoved {
                id: "plan-never".into()
            },
        ]
    );
}

#[tokio::test]
async fn commands_replace_the_ones_before_and_one_is_sent_as_a_prompt() {
    let (connection, mut received) = connected(fake::Options::default()).await;

    let updates = told(&connection, &mut received, "commands").await;

    let echo = Command {
        name: "echo".into(),
        description: "Say it again".into(),
        input_hint: Some("what to say".into()),
    };
    let review = Command {
        name: "review".into(),
        description: "Review the changes".into(),
        input_hint: None,
    };
    assert_eq!(
        updates,
        [
            Update::Commands(vec![echo.clone(), review]),
            Update::Commands(vec![echo])
        ]
    );
    let said = told(&connection, &mut received, "/echo hello there").await;
    assert!(matches!(&said[..], [Update::Message(chunk)] if chunk.text == "hello there"));
}

#[tokio::test]
async fn usage_is_told_with_its_cost_when_the_agent_gives_one() {
    let (connection, mut received) = connected(fake::Options::default()).await;

    let updates = told(&connection, &mut received, "usage").await;

    assert_eq!(
        updates,
        [
            Update::Usage {
                used: 53_000,
                size: 200_000,
                cost: Patch::Set(Cost {
                    amount: 0.045,
                    currency: "USD".into()
                }),
            },
            // Without a cost: none any more (v1 tells the whole usage; the v2 fake `null`).
            Update::Usage {
                used: 54_000,
                size: 200_000,
                cost: Patch::Cleared,
            },
        ]
    );
}

#[tokio::test]
async fn notices_keep_a_severity_this_version_does_not_know() {
    let (connection, mut received) = connected(fake::Options::default()).await;

    let updates = told(&connection, &mut received, "notice").await;

    let severities: Vec<NoticeSeverity> = updates
        .into_iter()
        .map(|update| match update {
            Update::Notice {
                severity,
                title,
                description,
            } => {
                assert_eq!(title, "MCP server unavailable");
                assert_eq!(description.as_deref(), Some("Continuing without it."));
                severity
            }
            other => panic!("not a notice: {other:?}"),
        })
        .collect();
    assert_eq!(
        severities,
        [
            NoticeSeverity::Info,
            NoticeSeverity::Warning,
            NoticeSeverity::Error,
            NoticeSeverity::Other("_fake".into())
        ]
    );
}

#[tokio::test]
async fn compactions_are_patches_and_keep_a_status_this_version_does_not_know() {
    let (connection, mut received) = connected(fake::Options::default()).await;

    let updates = told(&connection, &mut received, "compaction").await;

    let text = |text: &str| SummaryContent::Text(text.into());
    assert_eq!(
        updates,
        [
            Update::Compaction {
                id: "cmp-1".into(),
                status: Some(CompactionStatus::InProgress),
                summary: Patch::Unchanged,
                error: Patch::Unchanged,
            },
            Update::CompactionSummary {
                id: "cmp-1".into(),
                content: text("## Kept\n"),
            },
            Update::CompactionSummary {
                id: "cmp-1".into(),
                content: text("The plan."),
            },
            Update::Compaction {
                id: "cmp-1".into(),
                status: Some(CompactionStatus::Completed),
                summary: Patch::Unchanged,
                error: Patch::Unchanged,
            },
            Update::Compaction {
                id: "cmp-2".into(),
                status: Some(CompactionStatus::Other("_paused".into())),
                summary: Patch::Set(vec![text("Partial")]),
                error: Patch::Set("Out of tokens".into()),
            },
            // `summary: []` and `error: null` both clear.
            Update::Compaction {
                id: "cmp-2".into(),
                status: Some(CompactionStatus::Cancelled),
                summary: Patch::Cleared,
                error: Patch::Cleared,
            },
            Update::CompactionSummary {
                id: "cmp-3".into(),
                content: text("Orphan"),
            },
        ]
    );
}

#[tokio::test]
async fn session_info_is_a_patch_null_clearing() {
    let (connection, mut received) = connected(fake::Options::default()).await;

    let updates = told(&connection, &mut received, "info").await;

    assert_eq!(
        updates,
        [
            Update::SessionInfo {
                title: Patch::Set("Fix the tests".into()),
                updated_at: Patch::Set("2026-12-03T10:00:00Z".into()),
            },
            Update::SessionInfo {
                title: Patch::Cleared,
                updated_at: Patch::Unchanged,
            },
        ]
    );
}

fn status(id: &str, status: ToolStatus) -> Update {
    Update::ToolCall(ToolCall {
        id: id.into(),
        status: Some(status),
        ..ToolCall::default()
    })
}

#[tokio::test]
async fn cancelling_a_turn_reports_its_unfinished_tool_calls_cancelled_and_takes_later_updates() {
    let (connection, mut received) = connected(fake::Options::default()).await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();

    let (stop, ()) = tokio::join!(connection.prompt_text(&session, "tools-wait"), async {
        // Every tool call told, then the cancel.
        loop {
            if let Update::ToolCall(call) = received.recv().await.unwrap().update
                && call.id == "tool-3"
            {
                break;
            }
        }
        connection.cancel(&session).unwrap();
    });

    assert_eq!(stop.unwrap(), StopReason::Cancelled);
    assert_eq!(
        drain(&mut received),
        [
            // At once, client-side: the pending and the running one, not the completed one.
            status("tool-1", ToolStatus::Cancelled),
            status("tool-2", ToolStatus::Cancelled),
            // The agent's own word afterwards still arrives.
            status("tool-1", ToolStatus::Completed),
            Update::State(SessionState::Idle {
                stop_reason: StopReason::Cancelled,
                error: None,
            }),
        ]
    );
}

#[tokio::test]
async fn a_turn_cancelled_with_every_tool_call_ended_reports_none() {
    let (connection, mut received) = connected(fake::Options::default()).await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();
    // `call-1` started and completed.
    connection.prompt_text(&session, "hello").await.unwrap();
    drain(&mut received);

    let (stop, ()) = tokio::join!(connection.prompt_text(&session, "wait"), async {
        assert_eq!(
            received.recv().await.unwrap().update,
            Update::State(SessionState::Running)
        );
        connection.cancel(&session).unwrap();
    });

    assert_eq!(stop.unwrap(), StopReason::Cancelled);
    assert!(
        !drain(&mut received)
            .iter()
            .any(|update| matches!(update, Update::ToolCall(_)))
    );
}

/// `prompt` in `session`, cancelled once `Running`: how it ended, and what was told after.
async fn cancelled(
    connection: &Connection,
    received: &mut mpsc::UnboundedReceiver<Event>,
    session: &SessionId,
    prompt: &str,
) -> (StopReason, Vec<Update>) {
    drain(received);
    let (stop, ()) = tokio::join!(connection.prompt_text(session, prompt), async {
        assert_eq!(
            received.recv().await.unwrap().update,
            Update::State(SessionState::Running)
        );
        connection.cancel(session).unwrap();
    });
    (stop.unwrap(), drain(received))
}

fn tool_calls(updates: &[Update]) -> Vec<&ToolCall> {
    updates
        .iter()
        .filter_map(|update| match update {
            Update::ToolCall(call) => Some(call),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn a_tool_call_an_ended_turn_left_unfinished_is_not_cancelled_with_the_next_turn() {
    let (connection, mut received) = connected(fake::Options::default()).await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();
    // `tool-1` never ends.
    let left = told_in(&connection, &mut received, &session, "tools-left").await;
    assert_eq!(tool_calls(&left)[0].status, Some(ToolStatus::InProgress));

    let (stop, updates) = cancelled(&connection, &mut received, &session, "wait").await;

    assert_eq!(stop, StopReason::Cancelled);
    assert_eq!(tool_calls(&updates), [] as [&ToolCall; 0]);
}

#[tokio::test]
async fn a_late_update_of_a_tool_call_reported_cancelled_is_not_cancelled_with_the_next_turn() {
    let (connection, mut received) = connected(fake::Options::default()).await;
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();
    let (stop, ()) = tokio::join!(connection.prompt_text(&session, "tools-late"), async {
        loop {
            if let Update::ToolCall(call) = received.recv().await.unwrap().update {
                assert_eq!(call.id, "tool-1");
                break;
            }
        }
        connection.cancel(&session).unwrap();
    });
    assert_eq!(stop.unwrap(), StopReason::Cancelled);
    // Reported cancelled, then the agent's late word: in progress.
    let late: Vec<_> = drain(&mut received)
        .into_iter()
        .filter_map(|update| match update {
            Update::ToolCall(call) => Some((call.id, call.status)),
            _ => None,
        })
        .collect();
    assert_eq!(
        late,
        [
            ("tool-1".to_owned(), Some(ToolStatus::Cancelled)),
            ("tool-1".to_owned(), Some(ToolStatus::InProgress)),
        ]
    );

    let (stop, updates) = cancelled(&connection, &mut received, &session, "wait").await;

    assert_eq!(stop, StopReason::Cancelled);
    assert_eq!(tool_calls(&updates), [] as [&ToolCall; 0]);
}
