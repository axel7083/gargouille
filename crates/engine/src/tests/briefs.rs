//! Briefs (#41): the rules first, then the `brief` role's model with a schema, then the guard.
//! Without a model only the rules run; an item is briefed again only when it changes, a few per
//! round; what the user does with a brief is recorded. Recorded model answers, a fake source: no
//! network, no real key.

use std::sync::Arc;

use futures::executor::block_on;
use gargouille_model::{Action, Check, CheckConclusion, CheckStatus, Reason, Review, ReviewState, Section, Timestamp};
use gargouille_source::http::{Method, Response};
use gargouille_source::replay::ok;
use serde_json::{Value, json};

use super::providers::{KEY, Keys, Provider, Reach};
use super::{FakeKind, SOURCES, Script, TempDir, entry, key, poll};
use crate::{
    AgentsConfig, BriefGroup, BriefOutcome, BriefRule, Engine, EngineOptions, InboxQuery, InboxRow, SourcesConfig,
    Suggested, TokenStore,
};

const MODELS: &str =
    "[models]\nbrief = { provider = \"company\", model = \"claude-haiku-5-5\", form = \"anthropic\" }\n";

/// `providers.toml` with the company's provider, and `models`.
fn providers(dir: &TempDir, models: &str) {
    std::fs::write(
        dir.0.join("providers.toml"),
        format!(
            "version = 1\n\n[[provider]]\nid = \"company\"\nname = \"Company\"\nurl = \"https://litellm.example.com\"\nforms = [\"anthropic\"]\n\n{models}"
        ),
    )
    .unwrap();
}

/// An engine on the fake source, its model calls going to `provider`.
fn start(dir: &TempDir, script: &Arc<Script>, provider: &Arc<Provider>) -> Engine {
    let keys = Arc::new(Keys::default());
    keys.0.lock().unwrap().insert("provider/company".into(), KEY.into());
    keys.0.lock().unwrap().insert("fake".into(), "read-token".into());
    Engine::start(EngineOptions {
        database: dir.0.join("gargouille.db"),
        sources: SourcesConfig::parse(SOURCES).unwrap(),
        agents: AgentsConfig::default(),
        providers: dir.0.join("providers.toml"),
        llm: Arc::new(Reach(Arc::clone(provider))),
        kinds: vec![Arc::new(FakeKind(Arc::clone(script)))],
        tokens: keys as Arc<dyn TokenStore>,
        poll_interval: std::time::Duration::from_secs(3600),
        git: crate::GitOptions::new(dir.0.join("data")),
    })
    .unwrap()
}

/// The model's answer `value`, in Anthropic's form.
fn answer(value: &Value) -> Response {
    ok(
        &json!({
            "content": [{"type": "text", "text": value.to_string()}],
            "stop_reason": "end_turn",
            "usage": {"input_tokens": 1000, "output_tokens": 100}
        })
        .to_string(),
        &[],
    )
}

fn written(title: &str, group: &str, actions: &Value) -> Value {
    json!({
        "title": title,
        "body": "The lint fails on a renamed task.",
        "why": "Why it is here: it is your change.",
        "group": group,
        "actions": actions
    })
}

/// Checks failed on the head commit.
fn failed() -> Vec<Section> {
    vec![Section::Checks(vec![Check {
        name: "lint".into(),
        status: CheckStatus::Completed,
        conclusion: Some(CheckConclusion::Failure),
        url: None,
        run_id: Some("7".into()),
        job_id: None,
        started_at: None,
        completed_at: None,
    }])]
}

/// The source lists `numbers` as review requests, their details `sections`, offering a rerun.
fn script(numbers: &[u64], sections: Vec<Section>) -> Arc<Script> {
    let script = Arc::new(Script::default());
    *script.refresh_every.lock().unwrap() = Some(std::time::Duration::from_mins(10));
    *script.details_always.lock().unwrap() = Some(sections);
    *script.actions.lock().unwrap() = Some(vec![
        Action::MarkDone,
        Action::Comment { body: String::new() },
        Action::RerunFailed { run_id: "7".into() },
    ]);
    let entries = numbers
        .iter()
        .map(|&number| {
            entry(
                number,
                Reason::ReviewRequested,
                Timestamp(100 + i64::try_from(number).unwrap()),
            )
        })
        .collect();
    script.polls.lock().unwrap().push_back(Ok(poll(entries, "e1")));
    script
}

fn sync(engine: &Engine) {
    block_on(engine.sync_once()).unwrap();
}

fn rows(engine: &Engine) -> Vec<InboxRow> {
    block_on(engine.inbox(InboxQuery::default())).unwrap()
}

fn row(engine: &Engine, number: u64) -> InboxRow {
    rows(engine)
        .into_iter()
        .find(|row| row.item.key == key(number))
        .unwrap()
}

#[test]
fn without_a_model_only_the_rules_run_and_nothing_is_sent() {
    let dir = TempDir::new();
    providers(&dir, "");
    let provider = Arc::new(Provider::default());
    let engine = start(&dir, &script(&[1], failed()), &provider);
    sync(&engine);

    let brief = row(&engine, 1).brief.expect("the rules' brief");
    assert_eq!(brief.rule, Some(BriefRule::ReviewRequested));
    assert_eq!(brief.group, Some(BriefGroup::NeedsYou));
    assert_eq!(brief.written, None, "no model, no text");
    assert!(provider.reached.lock().unwrap().is_empty());
    assert_eq!(engine.shared.store.read(|r| r.llm_calls(10)).unwrap(), []);
}

#[test]
fn a_model_writes_the_brief_its_actions_are_the_offered_ones_and_its_cost_is_linked() {
    let dir = TempDir::new();
    providers(&dir, MODELS);
    let provider = Arc::new(Provider::default());
    provider.anthropic.on(
        Method::Post,
        "/v1/messages",
        answer(&written(
            "Checks failed on a renamed task",
            "needs_you",
            &json!([{"id": "rerun_failed", "primary": true}]),
        )),
    );
    let engine = start(&dir, &script(&[1], failed()), &provider);
    sync(&engine);

    let brief = row(&engine, 1).brief.expect("a brief");
    let text = brief.written.clone().expect("the model's text");
    assert_eq!(text.title, "Checks failed on a renamed task");
    assert_eq!(text.why, "Why it is here: it is your change.");
    assert_eq!(text.model, "claude-haiku-5-5");
    assert_eq!(brief.rule, Some(BriefRule::ReviewRequested), "the rules ran first");
    assert_eq!(
        brief.actions,
        [Suggested {
            actions: vec![Action::RerunFailed { run_id: "7".into() }],
            primary: true
        }]
    );
    let sent = provider.anthropic.sent();
    assert_eq!(sent.len(), 1);
    let body = sent[0].body.as_ref().unwrap().to_string();
    assert!(
        body.contains("<untrusted kind=\\\"title\\\""),
        "the forge's text is fenced"
    );
    assert!(!body.contains("\\\"comment\\\""), "a comment is never offered");
    let stored = engine.shared.store.read(|r| r.brief(&key(1))).unwrap().unwrap();
    let calls = engine.shared.store.read(|r| r.llm_calls(10)).unwrap();
    assert_eq!(stored.call, Some(calls[0].call), "its cost is linked");
    assert_eq!(stored.written.unwrap().prompt_version, gargouille_brief::PROMPT_VERSION);

    // Nothing changed: no new call (the replay has no answer left: one would fail the test).
    sync(&engine);
    assert_eq!(provider.anthropic.sent().len(), 1);
    assert_eq!(row(&engine, 1).brief.unwrap().id, brief.id);
}

#[test]
fn an_answer_the_guard_refuses_leaves_the_rules_brief() {
    let dir = TempDir::new();
    providers(&dir, MODELS);
    let provider = Arc::new(Provider::default());
    provider.anthropic.on(
        Method::Post,
        "/v1/messages",
        answer(&written("  \n ", "handled", &json!([]))),
    );
    let engine = start(&dir, &script(&[1], failed()), &provider);
    sync(&engine);

    let brief = row(&engine, 1).brief.unwrap();
    assert_eq!(brief.written, None);
    assert_eq!(brief.group, Some(BriefGroup::NeedsYou), "the rules' group");
    let stored = engine.shared.store.read(|r| r.brief(&key(1))).unwrap().unwrap();
    assert_eq!(stored.failure.as_deref(), Some("guard"));
    assert_eq!(stored.rejected.as_deref(), Some("the answer has no title"));
}

#[test]
fn an_answer_off_the_schema_is_no_brief_and_is_tried_again_later() {
    let dir = TempDir::new();
    providers(&dir, MODELS);
    let provider = Arc::new(Provider::default());
    let off = answer(&json!({"title": "No group", "body": "", "why": "", "actions": []}));
    // Asked again once on an invalid answer: both off the schema.
    provider
        .anthropic
        .on(Method::Post, "/v1/messages", off.clone())
        .on(Method::Post, "/v1/messages", off);
    let engine = start(&dir, &script(&[1], failed()), &provider);
    sync(&engine);

    assert_eq!(row(&engine, 1).brief.unwrap().written, None);
    let stored = engine.shared.store.read(|r| r.brief(&key(1))).unwrap().unwrap();
    assert_eq!(stored.failure.as_deref(), Some("call"));
    // Not tried again on the next round: later.
    sync(&engine);
    assert_eq!(provider.anthropic.sent().len(), 2);
}

#[test]
fn a_round_calls_the_model_for_a_few_items_and_the_next_one_for_the_rest() {
    let dir = TempDir::new();
    providers(&dir, MODELS);
    let provider = Arc::new(Provider::default());
    let numbers: Vec<u64> = (1..=6).collect();
    for _ in &numbers {
        provider.anthropic.on(
            Method::Post,
            "/v1/messages",
            answer(&written("Checks failed", "needs_you", &json!([]))),
        );
    }
    let engine = start(&dir, &script(&numbers, failed()), &provider);
    sync(&engine);

    let written = |engine: &Engine| {
        rows(engine)
            .iter()
            .filter(|row| row.brief.as_ref().is_some_and(|brief| brief.written.is_some()))
            .count()
    };
    assert_eq!(provider.anthropic.sent().len(), crate::briefs::MAX_CALLS_PER_ROUND);
    assert_eq!(written(&engine), crate::briefs::MAX_CALLS_PER_ROUND);
    let waiting = engine.shared.store.read(|r| r.brief(&key(1))).unwrap().unwrap();
    assert_eq!(waiting.failure.as_deref(), Some("budget"), "the oldest wait");
    assert!(row(&engine, 1).brief.unwrap().rule.is_some(), "with the rules' brief");

    sync(&engine);
    assert_eq!(provider.anthropic.sent().len(), 6);
    assert_eq!(written(&engine), 6);
}

#[test]
fn a_model_brief_can_move_its_item_out_of_needs_you() {
    let dir = TempDir::new();
    providers(&dir, MODELS);
    let provider = Arc::new(Provider::default());
    provider.anthropic.on(
        Method::Post,
        "/v1/messages",
        answer(&written("Waits on the release pipeline", "handled", &json!([]))),
    );
    // A review I gave: no rule holds.
    let given = vec![Section::Reviews(vec![Review {
        reviewer: "me".into(),
        state: ReviewState::Commented,
        body: None,
        at: None,
        mine: true,
        outdated: false,
    }])];
    let script = script(&[1], given);
    script.polls.lock().unwrap().clear();
    script
        .polls
        .lock()
        .unwrap()
        .push_back(Ok(poll(vec![entry(1, Reason::Mention, Timestamp(101))], "e1")));
    let engine = start(&dir, &script, &provider);
    sync(&engine);

    let brief = row(&engine, 1).brief.unwrap();
    assert_eq!(brief.rule, None);
    assert_eq!(brief.group, Some(BriefGroup::Handled));
}

#[test]
fn what_the_user_does_with_a_brief_is_recorded() {
    let dir = TempDir::new();
    providers(&dir, MODELS);
    let provider = Arc::new(Provider::default());
    provider.anthropic.on(
        Method::Post,
        "/v1/messages",
        answer(&written("Checks failed", "needs_you", &json!([]))),
    );
    let engine = start(&dir, &script(&[1], failed()), &provider);
    sync(&engine);
    let brief = row(&engine, 1).brief.unwrap();

    block_on(engine.record_outcome(brief.id, BriefOutcome::Up)).unwrap();
    block_on(engine.record_outcome(brief.id, BriefOutcome::Accepted("rerun_failed".into()))).unwrap();
    let outcomes = engine.shared.store.read(|r| r.outcomes(brief.id)).unwrap();
    assert_eq!(
        outcomes
            .iter()
            .map(|outcome| (outcome.kind.as_str(), outcome.detail.as_deref()))
            .collect::<Vec<_>>(),
        [("up", None), ("accepted", Some("rerun_failed"))]
    );
    assert!(block_on(engine.record_outcome(brief.id + 100, BriefOutcome::Down)).is_err());
}
