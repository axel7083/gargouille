//! An agent's sign-in state and accounts (`auth/status`) and its LLM providers (`providers/*`),
//! against the fake agent: asked only when it advertised them, over ACP v2 only.

#[path = "../src/bin/fake-agent/agent.rs"]
#[allow(dead_code, reason = "the fake agent has more than these tests use")]
mod fake;

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gargouille_agent::{Connection, Error};
use gargouille_model::agent::{
    Account, AgentFailure, AgentProvider, Event, HeaderValue, MessageChunk, MessageRole, ProviderForm, ProviderRoute,
    ProviderSetting, SignInState, SignInStatus, StopReason, Update,
};
use serde_json::{Value as Json, json};
use tokio::sync::mpsc;

/// Long enough for anything the fake agent does; a client waiting for an answer that never comes
/// fails at it.
const PATIENCE: Duration = Duration::from_secs(10);

/// The key in the tests' headers: never shown.
const KEY: &str = "sk-test-key-never-shown";

type Asked = Arc<Mutex<Vec<(String, Json)>>>;

/// A connection to the fake agent with `auth`, speaking v2 when `v2` (else v1 only): what the
/// agent was asked is recorded.
async fn connected(mut auth: fake::Auth, v2: bool) -> (Connection, mpsc::UnboundedReceiver<Event>, Asked) {
    let asked = Asked::default();
    auth.asked = Some(Arc::clone(&asked));
    let (client, agent) = tokio::io::duplex(64 * 1024);
    let (agent_reader, agent_writer) = tokio::io::split(agent);
    let options = fake::Options {
        auth,
        ..fake::Options::default()
    }
    .speaking_v2(v2);
    tokio::spawn(fake::serve(agent_reader, agent_writer, options));
    let (client_reader, client_writer) = tokio::io::split(client);
    let (events, received) = mpsc::unbounded_channel();
    let connection = tokio::time::timeout(
        PATIENCE,
        Connection::connect(client_reader, client_writer, move |event| {
            let _ = events.send(event);
        }),
    )
    .await
    .expect("the connection initialises")
    .unwrap();
    (connection, received, asked)
}

fn methods(asked: &Asked) -> Vec<String> {
    asked
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .map(|(method, _)| method.clone())
        .collect()
}

fn status(state: &str) -> Json {
    json!({ "state": state })
}

/// Claude's provider, as claude-agent-acp lists it, and one of its own form only.
fn providers() -> Json {
    json!([
        {
            "providerId": "main",
            "supported": ["anthropic", "bedrock", "vertex", "_gateway"],
            "required": true,
            "current": { "apiType": "anthropic", "baseUrl": "https://api.anthropic.com" },
        },
        { "providerId": "spare", "supported": ["openai"], "required": false, "current": null },
    ])
}

fn main_provider(base_url: &str) -> AgentProvider {
    AgentProvider {
        id: "main".into(),
        forms: vec![ProviderForm::Anthropic, ProviderForm::Bedrock, ProviderForm::Vertex],
        required: true,
        current: Some(ProviderRoute {
            form: ProviderForm::Anthropic,
            base_url: base_url.into(),
        }),
    }
}

fn gateway() -> ProviderSetting {
    ProviderSetting {
        provider: "main".into(),
        form: ProviderForm::Anthropic,
        base_url: "https://gateway.example.com".into(),
        headers: vec![
            ("x-api-key".into(), HeaderValue::new(KEY)),
            ("x-team".into(), HeaderValue::new("widgets")),
        ],
    }
}

// ----- auth/status -----

#[tokio::test]
async fn an_agent_advertising_its_sign_in_state_is_asked_it_with_its_accounts() {
    let auth = fake::Auth {
        status: Some(json!({
            "state": "authenticated",
            "accounts": [
                {
                    "label": "Claude Max",
                    "description": "Subscription",
                    "name": "Ada Lovelace",
                    "email": "ada@example.com",
                    "organization": "Analytical Engines",
                    "active": true,
                    "_meta": { "vendor": 1 },
                },
                { "label": "API key" },
            ],
        })),
        ..fake::Auth::default()
    };

    let (connection, _, asked) = connected(auth, true).await;

    assert_eq!(
        connection.report().sign_in_status,
        Some(SignInStatus {
            state: SignInState::Authenticated,
            accounts: vec![
                Account {
                    label: "Claude Max".into(),
                    description: Some("Subscription".into()),
                    name: Some("Ada Lovelace".into()),
                    email: Some("ada@example.com".into()),
                    organisation: Some("Analytical Engines".into()),
                    active: Some(true),
                },
                Account {
                    label: "API key".into(),
                    description: None,
                    name: None,
                    email: None,
                    organisation: None,
                    active: None,
                },
            ],
        })
    );
    assert_eq!(methods(&asked), ["auth/status"]);
    // Asked again on request.
    let again = connection.sign_in_status().await.unwrap();
    assert_eq!(Some(again), connection.report().sign_in_status);
    // Who the user is never shows in a report's `Debug`.
    let debug = format!("{:?}", connection.report());
    for hidden in ["Ada", "ada@example.com", "Analytical"] {
        assert!(!debug.contains(hidden), "{debug}");
    }
}

#[tokio::test]
async fn each_sign_in_state_is_read_and_one_this_version_does_not_know_is_unknown() {
    for (said, state) in [
        ("authenticated", SignInState::Authenticated),
        ("unauthenticated", SignInState::Unauthenticated),
        ("not_required", SignInState::NotRequired),
        ("unknown", SignInState::Unknown),
        ("expired", SignInState::Unknown),
        ("_vendor_state", SignInState::Unknown),
    ] {
        let auth = fake::Auth {
            status: Some(status(said)),
            ..fake::Auth::default()
        };
        let (connection, _, _) = connected(auth, true).await;
        assert_eq!(
            connection.report().sign_in_status,
            Some(SignInStatus {
                state,
                accounts: Vec::new()
            }),
            "{said}"
        );
    }
}

#[tokio::test]
async fn a_change_of_the_sign_in_state_is_an_event_about_no_session() {
    let auth = fake::Auth {
        status: Some(status("unauthenticated")),
        status_update: Some(json!({ "state": "authenticated", "accounts": [{ "label": "Claude Pro" }] })),
        ..fake::Auth::default()
    };
    let (connection, mut received, _) = connected(auth, true).await;

    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();
    assert_eq!(
        connection.prompt_text(&session, "sign-in-changed").await.unwrap(),
        StopReason::EndTurn
    );

    let events: Vec<Event> = std::iter::from_fn(|| received.try_recv().ok()).collect();
    let changed: Vec<&Event> = events
        .iter()
        .filter(|event| matches!(event.update, Update::SignInStatus(_)))
        .collect();
    assert_eq!(changed.len(), 1, "{events:?}");
    assert_eq!(
        *changed[0],
        Event {
            session: None,
            update: Update::SignInStatus(SignInStatus {
                state: SignInState::Authenticated,
                accounts: vec![Account {
                    label: "Claude Pro".into(),
                    description: None,
                    name: None,
                    email: None,
                    organisation: None,
                    active: None,
                }],
            }),
        }
    );
    assert!(said(&events).contains("told"), "{events:?}");
}

fn said(events: &[Event]) -> String {
    events
        .iter()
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

#[tokio::test]
async fn an_agent_not_advertising_them_is_asked_neither_and_its_changes_are_ignored() {
    let auth = fake::Auth {
        status: Some(status("authenticated")),
        status_update: Some(status("unauthenticated")),
        providers: Some(providers()),
        unadvertised: true,
        ..fake::Auth::default()
    };
    let (connection, mut received, asked) = connected(auth, true).await;

    assert_eq!(connection.report().sign_in_status, None);
    assert_eq!(connection.report().providers, None);
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();
    connection.prompt_text(&session, "sign-in-changed").await.unwrap();
    let events: Vec<Event> = std::iter::from_fn(|| received.try_recv().ok()).collect();
    assert!(said(&events).contains("told"), "{events:?}");
    assert!(
        !events
            .iter()
            .any(|event| matches!(event.update, Update::SignInStatus(_))),
        "{events:?}"
    );
    // Nothing is sent on request either.
    for error in [
        connection.sign_in_status().await.unwrap_err(),
        connection.list_providers().await.unwrap_err(),
        connection.set_provider(&gateway()).await.unwrap_err(),
    ] {
        assert!(
            matches!(error, Error::Failure(AgentFailure::Unsupported { .. })),
            "{error:?}"
        );
    }
    assert!(methods(&asked).is_empty(), "{:?}", methods(&asked));
}

// ----- providers/* -----

#[tokio::test]
async fn an_agent_advertising_providers_is_asked_them() {
    let auth = fake::Auth {
        providers: Some(providers()),
        ..fake::Auth::default()
    };

    let (connection, _, asked) = connected(auth, true).await;

    assert_eq!(
        connection.report().providers,
        Some(vec![
            main_provider("https://api.anthropic.com"),
            AgentProvider {
                id: "spare".into(),
                forms: vec![ProviderForm::OpenAi],
                required: false,
                current: None,
            },
        ])
    );
    // Not its sign-in state: it did not advertise it.
    assert_eq!(connection.report().sign_in_status, None);
    assert_eq!(methods(&asked), ["providers/list"]);
}

#[tokio::test]
async fn a_provider_is_set_with_its_form_url_and_every_header_then_listed_so() {
    let auth = fake::Auth {
        providers: Some(providers()),
        ..fake::Auth::default()
    };
    let (connection, _, asked) = connected(auth, true).await;

    connection.set_provider(&gateway()).await.unwrap();

    let set = asked.lock().unwrap_or_else(PoisonError::into_inner)[1].clone();
    assert_eq!(
        set,
        (
            "providers/set".to_owned(),
            json!({
                "providerId": "main",
                "apiType": "anthropic",
                "baseUrl": "https://gateway.example.com",
                "headers": { "x-api-key": KEY, "x-team": "widgets" },
            })
        )
    );
    let listed = connection.list_providers().await.unwrap();
    assert_eq!(listed[0], main_provider("https://gateway.example.com"));
}

#[tokio::test]
async fn a_provider_the_agent_cannot_use_fails_with_its_reason_never_a_header_value() {
    let auth = fake::Auth {
        providers: Some(providers()),
        set_fails: Some("cannot list the models of https://gateway.example.com: 502 Bad Gateway".into()),
        ..fake::Auth::default()
    };
    let (connection, _, _) = connected(auth, true).await;

    let error = connection.set_provider(&gateway()).await.unwrap_err();

    let Error::Failure(AgentFailure::ProviderRefused {
        provider,
        code,
        message,
    }) = &error
    else {
        panic!("{error:?}");
    };
    assert_eq!(provider, "main");
    assert_eq!(*code, Some(-32603));
    assert!(message.contains("502 Bad Gateway"), "{message}");
    for shown in [error.to_string(), format!("{error:?}")] {
        assert!(!shown.contains(KEY), "{shown}");
        assert!(shown.contains("main"), "{shown}");
    }
    // Not set.
    let listed = connection.list_providers().await.unwrap();
    assert_eq!(listed[0], main_provider("https://api.anthropic.com"));
}

#[tokio::test]
async fn a_provider_not_listed_or_a_form_it_does_not_take_is_refused_unsent() {
    let auth = fake::Auth {
        providers: Some(providers()),
        ..fake::Auth::default()
    };
    let (connection, _, asked) = connected(auth, true).await;

    for setting in [
        ProviderSetting {
            provider: "other".into(),
            ..gateway()
        },
        ProviderSetting {
            form: ProviderForm::OpenAi,
            ..gateway()
        },
        ProviderSetting {
            form: ProviderForm::Other("_gateway".into()),
            ..gateway()
        },
    ] {
        let error = connection.set_provider(&setting).await.unwrap_err();
        assert!(
            matches!(error, Error::Failure(AgentFailure::Unsupported { .. })),
            "{error:?}"
        );
        assert!(!format!("{error} {error:?}").contains(KEY), "{error:?}");
    }
    assert_eq!(methods(&asked), ["providers/list"]);
}

// ----- ACP v1 (deprecated): v2 only -----

#[tokio::test]
async fn an_agent_speaking_v1_is_asked_neither_even_advertising_them() {
    let auth = fake::Auth {
        status: Some(status("authenticated")),
        status_update: Some(status("unauthenticated")),
        providers: Some(providers()),
        ..fake::Auth::default()
    };
    let (connection, mut received, asked) = connected(auth, false).await;

    assert_eq!(connection.report().protocol_version, 1);
    assert_eq!(connection.report().sign_in_status, None);
    assert_eq!(connection.report().providers, None);
    let session = connection.new_session(&std::env::temp_dir()).await.unwrap();
    connection.prompt_text(&session, "sign-in-changed").await.unwrap();
    let events: Vec<Event> = std::iter::from_fn(|| received.try_recv().ok()).collect();
    assert!(
        !events
            .iter()
            .any(|event| matches!(event.update, Update::SignInStatus(_))),
        "{events:?}"
    );
    let error = connection.set_provider(&gateway()).await.unwrap_err();
    assert!(error.to_string().contains("ACP v2 only"), "{error}");
    assert!(methods(&asked).is_empty(), "{:?}", methods(&asked));
}

#[tokio::test]
async fn a_provider_refused_as_signed_out_is_refused_with_its_reason() {
    let auth = fake::Auth {
        providers: Some(providers()),
        set_fails: Some("the gateway asks for a login".into()),
        set_fails_code: Some(-32000),
        ..fake::Auth::default()
    };
    let (connection, _, _) = connected(auth, true).await;

    let error = connection.set_provider(&gateway()).await.unwrap_err();

    let Error::Failure(AgentFailure::ProviderRefused {
        provider,
        code,
        message,
    }) = &error
    else {
        panic!("{error:?}");
    };
    assert_eq!(provider, "main");
    assert_eq!(*code, Some(-32000));
    assert!(message.contains("the gateway asks for a login"), "{message}");
    assert!(!format!("{error} {error:?}").contains(KEY), "{error:?}");
}

#[tokio::test]
async fn a_form_of_a_later_version_is_shown_never_set() {
    let auth = fake::Auth {
        providers: Some(json!([{ "providerId": "next", "supported": ["gemini"], "required": false, "current": null }])),
        ..fake::Auth::default()
    };
    let (connection, _, asked) = connected(auth, true).await;
    let gemini = ProviderForm::Other("gemini".into());
    assert_eq!(
        connection.report().providers.as_ref().unwrap()[0].forms,
        std::slice::from_ref(&gemini)
    );

    let error = connection
        .set_provider(&ProviderSetting {
            provider: "next".into(),
            form: gemini,
            ..gateway()
        })
        .await
        .unwrap_err();

    assert!(
        matches!(error, Error::Failure(AgentFailure::Unsupported { .. })),
        "{error:?}"
    );
    assert_eq!(methods(&asked), ["providers/list"]);
}
