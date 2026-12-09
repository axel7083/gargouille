//! Gargouille's own model calls through the engine: the role's model from `providers.toml`, the
//! key from a fake keychain, recorded answers. Every attempt is in the store. No network, no real
//! key.

use std::sync::Arc;

use futures::executor::block_on;
use gargouille_model::Timestamp;
use gargouille_source::http::{Authorization, Method, Response};
use gargouille_source::replay::ok;
use serde_json::json;

use super::TempDir;
use super::providers::{KEY, Keys, Provider, start};
use crate::{CallError, Error, NewPrice, Prompt, Role, Schema};

fn providers(dir: &TempDir, models: &str) {
    std::fs::write(
        dir.0.join("providers.toml"),
        format!(
            "version = 1\n\n[[provider]]\nid = \"company\"\nname = \"Company\"\nurl = \"https://litellm.example.com\"\nforms = [\"openai\", \"anthropic\"]\n\n{models}"
        ),
    )
    .unwrap();
}

fn keys() -> Arc<Keys> {
    let keys = Arc::new(Keys::default());
    keys.0.lock().unwrap().insert("provider/company".into(), KEY.into());
    keys
}

fn prompt() -> Prompt {
    Prompt {
        system: "Write the item's brief.".into(),
        user: "CI fails on main.".into(),
    }
}

fn schema() -> Schema {
    Schema::new(
        "brief",
        json!({
            "type": "object",
            "properties": {"headline": {"type": "string"}},
            "required": ["headline"],
            "additionalProperties": false
        }),
    )
    .unwrap()
}

fn anthropic(text: &str) -> Response {
    ok(
        &json!({
            "content": [{"type": "text", "text": text}],
            "stop_reason": "end_turn",
            "usage": {"input_tokens": 1000, "output_tokens": 200}
        })
        .to_string(),
        &[],
    )
}

const MODELS: &str = "[models]\ndefault = { provider = \"company\", model = \"gpt-5-mini\" }\nbrief = { provider = \"company\", model = \"claude-haiku-5-5\", form = \"anthropic\", max_tokens = 800 }\n";

#[test]
fn without_a_model_a_roles_calls_are_off_and_nothing_is_sent() {
    let dir = TempDir::new();
    providers(&dir, "");
    let provider = Arc::new(Provider::default());
    let engine = start(&dir, &provider, &keys());

    assert_eq!(block_on(engine.model(Role::Brief)).unwrap(), None);
    let off = block_on(engine.complete(Role::Brief, prompt(), schema())).unwrap_err();
    assert!(matches!(off, Error::NoModel(Role::Brief)), "{off}");
    assert!(provider.reached.lock().unwrap().is_empty());
    assert_eq!(engine.shared.store.read(|r| r.llm_calls(10)).unwrap(), []);
}

#[test]
fn a_call_goes_to_the_roles_model_and_every_attempt_is_recorded_with_its_cost() {
    let dir = TempDir::new();
    providers(&dir, MODELS);
    let provider = Arc::new(Provider::default());
    provider
        .anthropic
        .on(Method::Post, "/v1/messages", anthropic(r#"{"headline": 3}"#))
        .on(Method::Post, "/v1/messages", anthropic(r#"{"headline":"CI fails"}"#));
    let engine = start(&dir, &provider, &keys());
    block_on(engine.add_price(NewPrice {
        provider: "company".into(),
        model: "claude-haiku-5-5".into(),
        input_micros_per_mtok: 1_000_000,
        output_micros_per_mtok: 5_000_000,
        source: "user".into(),
        at: Timestamp(0),
    }))
    .unwrap();

    let value = block_on(engine.complete(Role::Brief, prompt(), schema())).unwrap();
    assert_eq!(value, json!({"headline": "CI fails"}));

    let reached = provider.reached.lock().unwrap().clone();
    assert_eq!(reached.len(), 1);
    assert_eq!(reached[0].0, "https://litellm.example.com");
    assert!(
        reached[0].1
            == Some(Authorization::Header {
                name: "x-api-key".into(),
                value: KEY.into()
            }),
        "Anthropic's form authenticates with x-api-key"
    );
    let sent = provider.anthropic.sent();
    assert_eq!(sent[0].body.as_ref().unwrap()["model"], "claude-haiku-5-5");
    assert_eq!(sent[0].body.as_ref().unwrap()["max_tokens"], 800);

    let rows = engine.shared.store.read(|r| r.llm_calls(10)).unwrap();
    assert_eq!(
        rows.iter()
            .map(|row| (
                row.attempt,
                row.outcome.as_str(),
                row.role.as_str(),
                row.form.as_str(),
                row.mode.as_str()
            ))
            .collect::<Vec<_>>(),
        [
            (2, "ok", "brief", "anthropic", "schema"),
            (1, "invalid", "brief", "anthropic", "schema")
        ]
    );
    assert_eq!(rows[0].call, rows[1].call);
    assert_eq!(rows[0].model, "claude-haiku-5-5");
    assert_eq!(rows[0].cost_nanos, Some(2_000_000));
    assert!(rows[1].at.0 > 0);

    let spend = block_on(engine.llm_spend(Timestamp(0), 0)).unwrap();
    assert_eq!(spend.len(), 1);
    assert_eq!(
        (spend[0].calls, spend[0].attempts, spend[0].cost_nanos),
        (1, 2, 4_000_000)
    );
}

#[test]
fn a_role_without_its_own_model_takes_the_default() {
    let dir = TempDir::new();
    providers(&dir, MODELS);
    let provider = Arc::new(Provider::default());
    provider.openai.on(
        Method::Post,
        "/v1/chat/completions",
        ok(
            &json!({
                "choices": [{"message": {"content": "{\"headline\":\"x\"}", "refusal": null}, "finish_reason": "stop"}],
                "usage": {"prompt_tokens": 3, "completion_tokens": 2}
            })
            .to_string(),
            &[],
        ),
    );
    let engine = start(&dir, &provider, &keys());

    assert_eq!(
        block_on(engine.model(Role::Suggestion)).unwrap().unwrap().model,
        "gpt-5-mini"
    );
    block_on(engine.complete(Role::Suggestion, prompt(), schema())).unwrap();
    assert!(
        provider.reached.lock().unwrap()[0].1 == Some(Authorization::Bearer(KEY.into())),
        "the provider's first form, OpenAI's, with a bearer key"
    );
    let rows = engine.shared.store.read(|r| r.llm_calls(10)).unwrap();
    assert_eq!((rows[0].role.as_str(), rows[0].form.as_str()), ("suggestion", "openai"));
    assert_eq!(rows[0].cost_nanos, None, "no price known");
}

#[test]
fn a_refused_key_is_recorded_and_never_shows() {
    let dir = TempDir::new();
    providers(&dir, MODELS);
    let provider = Arc::new(Provider::default());
    provider.anthropic.on(
        Method::Post,
        "/v1/messages",
        Response {
            status: 401,
            headers: Vec::new(),
            body: json!({"error": {"message": format!("invalid x-api-key {KEY}")}})
                .to_string()
                .into_bytes(),
        },
    );
    let engine = start(&dir, &provider, &keys());

    let error = block_on(engine.complete(Role::Brief, prompt(), schema())).unwrap_err();
    assert!(
        matches!(error, Error::Model(CallError::Unauthorized(_))),
        "not a refused key"
    );
    assert!(!error.to_string().contains(KEY), "the key shows in the error");
    let rows = engine.shared.store.read(|r| r.llm_calls(10)).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].outcome, "unauthorized");
    assert!(
        !rows[0].error.as_deref().unwrap_or_default().contains(KEY),
        "the key is stored"
    );
}
