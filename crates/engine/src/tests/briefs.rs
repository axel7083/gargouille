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
    AgentsConfig, BriefGroup, BriefOutcome, BriefRule, BriefsStatus, Engine, EngineOptions, InboxQuery, InboxRow,
    SourcesConfig, Suggested, TokenStore,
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
        steps: Vec::new(),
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
fn a_round_calls_the_model_a_few_items_at_a_time_until_every_brief_is_written() {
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

    let written = rows(&engine)
        .iter()
        .filter(|row| row.brief.as_ref().is_some_and(|brief| brief.written.is_some()))
        .count();
    assert!(numbers.len() > crate::briefs::MAX_CALLS_PER_ROUND, "more than a batch");
    assert_eq!(provider.anthropic.sent().len(), 6, "one round, batch after batch");
    assert_eq!(written, 6);
    assert_eq!(
        engine.status().borrow().briefs,
        BriefsStatus::default(),
        "none left to write"
    );
}

/// Six items to brief whose answers each wait for a permit; the round runs in a thread.
fn held_round(numbers: &[u64]) -> (TempDir, Arc<Provider>, Arc<tokio::sync::Semaphore>, Arc<Engine>) {
    let dir = TempDir::new();
    providers(&dir, MODELS);
    let provider = Arc::new(Provider::default());
    for _ in numbers {
        provider.anthropic.on(
            Method::Post,
            "/v1/messages",
            answer(&written("Checks failed", "needs_you", &json!([]))),
        );
    }
    let permits = Arc::new(tokio::sync::Semaphore::new(0));
    *provider.permits.lock().unwrap() = Some(Arc::clone(&permits));
    let engine = Arc::new(start(&dir, &script(numbers, failed()), &provider));
    let syncing = Arc::clone(&engine);
    std::thread::spawn(move || sync(&syncing));
    (dir, provider, permits, engine)
}

/// The briefs' status once `check` holds (5 s at most).
fn briefs_when(engine: &Engine, check: impl Fn(&BriefsStatus) -> bool) -> BriefsStatus {
    super::eventually(|| check(&engine.status().borrow().briefs));
    engine.status().borrow().briefs.clone()
}

#[test]
fn the_briefs_progress_is_published_as_they_are_written() {
    let numbers: Vec<u64> = (1..=6).collect();
    let (_dir, _provider, permits, engine) = held_round(&numbers);

    let status = briefs_when(&engine, |status| status.writing.is_some());
    assert_eq!(status.writing, Some(key(6)), "the newest first");
    assert_eq!(status.queued, [key(5), key(4), key(3), key(2), key(1)]);
    assert_eq!((status.written, status.total()), (0, 6));

    permits.add_permits(1);
    let status = briefs_when(&engine, |status| status.written == 1);
    assert_eq!(status.writing, Some(key(5)));
    assert_eq!(status.total(), 6);

    // The next batch counts on.
    permits.add_permits(4);
    let status = briefs_when(&engine, |status| status.written == 5);
    assert_eq!((status.writing.clone(), status.total()), (Some(key(1)), 6));

    permits.add_permits(1);
    briefs_when(&engine, |status| *status == BriefsStatus::default());
    assert!(row(&engine, 1).brief.unwrap().written.is_some());
}

#[test]
fn an_item_asked_first_is_briefed_next_in_the_round_running() {
    let numbers: Vec<u64> = (1..=6).collect();
    let (_dir, _provider, permits, engine) = held_round(&numbers);
    briefs_when(&engine, |status| status.writing == Some(key(6)));

    engine.brief_first(key(1));
    permits.add_permits(1);
    let status = briefs_when(&engine, |status| status.written == 1);
    assert_eq!(status.writing, Some(key(1)), "taken next");
    assert_eq!(status.queued, [key(5), key(4), key(3), key(2)]);
    permits.add_permits(5);
    briefs_when(&engine, |status| *status == BriefsStatus::default());
}

#[test]
fn failed_briefs_are_told_and_written_again_on_retry() {
    let dir = TempDir::new();
    providers(&dir, MODELS);
    let provider = Arc::new(Provider::default());
    // The newest first: 2's answer is refused, 1's is written.
    provider
        .anthropic
        .on(
            Method::Post,
            "/v1/messages",
            answer(&written("  \n ", "handled", &json!([]))),
        )
        .on(
            Method::Post,
            "/v1/messages",
            answer(&written("Checks failed", "needs_you", &json!([]))),
        );
    let engine = start(&dir, &script(&[1, 2], failed()), &provider);
    sync(&engine);
    assert_eq!(engine.status().borrow().briefs.failed, [key(2)]);
    assert_eq!(engine.status().borrow().briefs.total(), 0, "none being written");

    provider.anthropic.on(
        Method::Post,
        "/v1/messages",
        answer(&written("Checks failed", "needs_you", &json!([]))),
    );
    block_on(engine.retry_briefs()).unwrap();
    assert!(row(&engine, 2).brief.unwrap().written.is_some(), "written this time");
    assert_eq!(provider.anthropic.sent().len(), 3, "1's brief holds: not asked again");
    assert_eq!(engine.status().borrow().briefs, BriefsStatus::default());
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

/// Checks failed, and a merge box whose merge is for head commit `head`.
fn mergeable_at(head: &str) -> Vec<Section> {
    let mut sections = failed();
    sections.push(Section::Merge(gargouille_model::Mergeability {
        status: gargouille_model::MergeStatus::Clean,
        can_merge: true,
        can_bypass: false,
        can_update_branch: false,
        methods: vec![gargouille_model::MergeMethod::Squash],
        head_sha: head.into(),
        auto_merge: false,
        queue: None,
        auto_merge_allowed: true,
        requirements: Vec::new(),
        messages: Vec::new(),
        delete_branch: None,
        can_push: None,
    }));
    sections
}

fn merge_at(head: &str) -> Action {
    Action::Merge {
        method: gargouille_model::MergeMethod::Squash,
        head_sha: head.into(),
        message: None,
        delete_branch: None,
    }
}

#[test]
fn a_push_writes_the_brief_again_with_the_merge_for_the_new_head() {
    let dir = TempDir::new();
    providers(&dir, MODELS);
    let provider = Arc::new(Provider::default());
    for _ in 0..2 {
        provider.anthropic.on(
            Method::Post,
            "/v1/messages",
            answer(&written(
                "Ready",
                "needs_you",
                &json!([{"id": "merge_squash", "primary": true}]),
            )),
        );
    }
    let script = script(&[1], mergeable_at("abc"));
    *script.actions.lock().unwrap() = Some(vec![merge_at("abc")]);
    let engine = start(&dir, &script, &provider);
    sync(&engine);
    assert_eq!(row(&engine, 1).brief.unwrap().actions[0].actions, [merge_at("abc")]);

    // Pushed: the same text, another head commit.
    *script.details_always.lock().unwrap() = Some(mergeable_at("def"));
    *script.actions.lock().unwrap() = Some(vec![merge_at("def")]);
    block_on(engine.refresh_details(key(1))).unwrap();
    sync(&engine);
    assert_eq!(provider.anthropic.sent().len(), 2, "briefed again");
    assert_eq!(row(&engine, 1).brief.unwrap().actions[0].actions, [merge_at("def")]);
}

#[test]
fn an_item_whose_connection_is_not_connected_keeps_its_brief() {
    let dir = TempDir::new();
    providers(&dir, "");
    let provider = Arc::new(Provider::default());
    let script = script(&[1], failed());
    let first = {
        let engine = start(&dir, &script, &provider);
        sync(&engine);
        row(&engine, 1).brief.unwrap().id
    };
    // Started again with a model, the connection refused: nothing to brief it with.
    providers(&dir, MODELS);
    script.refused.lock().unwrap().push("fake".into());
    let engine = start(&dir, &script, &provider);
    sync(&engine);
    assert!(provider.anthropic.sent().is_empty(), "no call");
    assert_eq!(
        engine.shared.store.read(|r| r.brief(&key(1))).unwrap().unwrap().id,
        first,
        "the brief stays"
    );
}

#[test]
fn the_item_just_opened_is_briefed_first() {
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
    // The oldest, which a round would reach last.
    crate::briefs::opened(&engine.shared, key(1));
    sync(&engine);
    assert!(
        row(&engine, 1).brief.unwrap().written.is_some(),
        "briefed in the first round"
    );
}

#[test]
fn a_call_goes_to_the_model_it_was_given_and_records_it() {
    let dir = TempDir::new();
    providers(&dir, MODELS);
    let provider = Arc::new(Provider::default());
    provider.anthropic.on(
        Method::Post,
        "/v1/messages",
        answer(&written("Checks failed", "needs_you", &json!([]))),
    );
    let engine = start(&dir, &script(&[], Vec::new()), &provider);
    // `providers.toml` says claude-haiku-5-5; the round chose another before it changed.
    let chosen = crate::ModelChoice {
        provider: "company".into(),
        model: "claude-opus-5-5".into(),
        form: Some(crate::ApiForm::Anthropic),
        max_tokens: None,
    };
    let offered = gargouille_brief::offered(&[], &[]);
    let prompt = gargouille_brief::prompt("a#1", "text", None, &offered);
    let schema = gargouille_brief::schema(&offered);
    let answer = block_on(engine.spawn(move |shared| {
        Box::pin(async move {
            let answer = crate::models::call(&shared, crate::Role::Brief, &chosen, prompt, schema).await;
            Ok(answer.result.is_ok())
        })
    }))
    .unwrap();
    assert!(answer);
    assert_eq!(
        provider.anthropic.sent()[0].body.as_ref().unwrap()["model"],
        "claude-opus-5-5"
    );
    assert_eq!(
        engine.shared.store.read(|r| r.llm_calls(1)).unwrap()[0].model,
        "claude-opus-5-5"
    );
}

#[test]
fn briefs_are_on_with_a_brief_model() {
    let dir = TempDir::new();
    providers(&dir, "");
    let provider = Arc::new(Provider::default());
    let engine = start(&dir, &script(&[], Vec::new()), &provider);
    assert!(!block_on(engine.briefs_on()).unwrap());
    providers(&dir, MODELS);
    assert!(block_on(engine.briefs_on()).unwrap(), "read anew at each call");
}

#[test]
fn a_model_chosen_briefs_at_once_and_none_stops_it() {
    let dir = TempDir::new();
    providers(&dir, "");
    let provider = Arc::new(Provider::default());
    provider.anthropic.on(
        Method::Post,
        "/v1/messages",
        answer(&written("Checks failed on a renamed task", "needs_you", &json!([]))),
    );
    let engine = start(&dir, &script(&[1], failed()), &provider);
    sync(&engine);
    assert_eq!(row(&engine, 1).brief.unwrap().written, None, "the rules only");
    let mut changes = engine.changes();

    let chosen = crate::ModelChoice {
        provider: "company".into(),
        model: "claude-haiku-5-5".into(),
        form: Some(crate::ApiForm::Anthropic),
        max_tokens: None,
    };
    block_on(engine.set_model(None, Some(chosen.clone()))).unwrap();
    assert_eq!(block_on(engine.models()).unwrap().default, Some(chosen));
    let text = std::fs::read_to_string(dir.0.join("providers.toml")).unwrap();
    assert!(
        text.contains(
            "[models]\ndefault = { provider = \"company\", model = \"claude-haiku-5-5\", form = \"anthropic\" }"
        ),
        "{text}"
    );
    assert!(block_on(engine.briefs_on()).unwrap());
    // Told, so that what follows the briefs reads them again; and briefed without a sync.
    let told = changes.try_recv().unwrap();
    assert_eq!(told.changes[0].entity, crate::Changed::Models);
    super::eventually(|| row(&engine, 1).brief.unwrap().written.is_some());
    assert_eq!(provider.anthropic.sent().len(), 1);

    block_on(engine.set_model(None, None)).unwrap();
    assert!(!block_on(engine.briefs_on()).unwrap());
    let text = std::fs::read_to_string(dir.0.join("providers.toml")).unwrap();
    assert!(!text.contains("[models]"), "{text}");
    // Rules only again: the model's brief is replaced.
    super::eventually(|| row(&engine, 1).brief.unwrap().written.is_none());

    let unknown = crate::ModelChoice {
        provider: "gone".into(),
        model: "m".into(),
        form: None,
        max_tokens: None,
    };
    assert!(matches!(
        block_on(engine.set_model(Some(crate::Role::Brief), Some(unknown))),
        Err(crate::Error::UnknownProvider(id)) if id == "gone"
    ));
}

#[test]
fn removing_a_provider_tells_the_models_changed_only_when_it_had_one() {
    let dir = TempDir::new();
    providers(
        &dir,
        "[[provider]]\nid = \"other\"\nname = \"Other\"\nurl = \"http://localhost:11434\"\n\n[models]\nbrief = { provider = \"company\", model = \"claude-haiku-5-5\" }\n",
    );
    let engine = start(&dir, &script(&[1], failed()), &Arc::new(Provider::default()));
    let mut changes = engine.changes();
    let models_told = |changes: &mut tokio::sync::broadcast::Receiver<crate::Commit>| {
        std::iter::from_fn(|| changes.try_recv().ok()).any(|commit| {
            commit
                .changes
                .iter()
                .any(|change| change.entity == crate::Changed::Models)
        })
    };

    block_on(engine.remove_provider("other".into())).unwrap();
    assert!(!models_told(&mut changes), "no model named it: nothing to brief again");
    block_on(engine.remove_provider("company".into())).unwrap();
    assert!(models_told(&mut changes), "its model went with it");
    assert!(!block_on(engine.briefs_on()).unwrap());
}

#[test]
fn moving_an_item_elsewhere_than_its_brief_says_corrects_it_and_holds() {
    let dir = TempDir::new();
    providers(&dir, MODELS);
    let provider = Arc::new(Provider::default());
    provider.anthropic.on(
        Method::Post,
        "/v1/messages",
        answer(&written("Waits on the release pipeline", "handled", &json!([]))),
    );
    let engine = start(&dir, &script(&[1], failed()), &provider);
    sync(&engine);
    let brief = row(&engine, 1).brief.unwrap();
    assert!(!row(&engine, 1).moved);

    block_on(engine.move_to(key(1), crate::Care::NeedsMe)).unwrap();
    let outcomes = engine.shared.store.read(|r| r.outcomes(brief.id)).unwrap();
    assert_eq!(
        outcomes
            .iter()
            .map(|outcome| (outcome.kind.as_str(), outcome.detail.as_deref()))
            .collect::<Vec<_>>(),
        [("corrected", Some("needs_you"))]
    );
    assert!(row(&engine, 1).moved, "the user's move holds");

    // From handled to for your information: corrected too.
    block_on(engine.move_to(key(1), crate::Care::Later)).unwrap();
    // Moved where the brief says (not for the user: handled): nothing to correct.
    block_on(engine.move_to(key(1), crate::Care::Dismissed)).unwrap();
    let outcomes = engine.shared.store.read(|r| r.outcomes(brief.id)).unwrap();
    assert_eq!(
        outcomes
            .iter()
            .map(|outcome| (outcome.kind.as_str(), outcome.detail.as_deref()))
            .collect::<Vec<_>>(),
        [("corrected", Some("needs_you")), ("corrected", Some("fyi"))]
    );
}

#[test]
fn a_brief_the_item_changed_since_is_not_corrected() {
    let dir = TempDir::new();
    providers(&dir, MODELS);
    let provider = Arc::new(Provider::default());
    provider.anthropic.on(
        Method::Post,
        "/v1/messages",
        answer(&written("Checks failed", "needs_you", &json!([]))),
    );
    let script = script(&[1], failed());
    let engine = start(&dir, &script, &provider);
    sync(&engine);
    let brief = row(&engine, 1).brief.unwrap();

    // The source changed the item: its brief no longer holds (none is written yet).
    script
        .polls
        .lock()
        .unwrap()
        .push_back(Ok(poll(vec![entry(1, Reason::ReviewRequested, Timestamp(500))], "e2")));
    super::read_feed(&engine, "inbox");
    assert_eq!(row(&engine, 1).brief, None);
    block_on(engine.move_to(key(1), crate::Care::Later)).unwrap();
    assert_eq!(engine.shared.store.read(|r| r.outcomes(brief.id)).unwrap(), []);
}

#[test]
fn a_round_that_writes_a_brief_prunes_the_earlier_ones_no_eval_set_needs() {
    let dir = TempDir::new();
    providers(&dir, "");
    let provider = Arc::new(Provider::default());
    let engine = start(&dir, &script(&[1], failed()), &provider);
    // Item 1's earlier briefs, asked from what it was: one rated, the others let be.
    let earlier = |fingerprint: &str, at: i64| gargouille_store::NewBrief {
        item: key(1),
        version: Timestamp(1),
        fingerprint: fingerprint.into(),
        rule: Some("review_requested".into()),
        group: Some("needs_you".into()),
        actions: "[]".into(),
        written: None,
        call: None,
        failure: None,
        rejected: None,
        at: Timestamp(at),
    };
    let put = |brief| engine.shared.store.write(|w| w.put_brief(&brief)).unwrap().0;
    let rated = put(earlier("a", 1));
    engine
        .shared
        .store
        .write(|w| w.record_outcome(rated, "down", None, Timestamp(2)))
        .unwrap();
    for (at, fingerprint) in ["b", "c", "d", "e"].into_iter().enumerate() {
        put(earlier(fingerprint, 3 + i64::try_from(at).unwrap()));
    }
    let ids = || -> Vec<i64> {
        engine
            .shared
            .store
            .read(|r| r.item_briefs(&key(1)))
            .unwrap()
            .into_iter()
            .map(|brief| brief.id)
            .collect()
    };
    assert_eq!(ids().len(), 5);

    sync(&engine);
    let latest = row(&engine, 1).brief.expect("briefed again").id;
    let kept = ids();
    assert_eq!(
        kept.len(),
        1 + crate::briefs::KEPT_PER_ITEM,
        "the rated one and the latest few"
    );
    assert_eq!(kept[0], rated);
    assert_eq!(kept.last(), Some(&latest));
}

#[test]
fn an_approval_a_push_made_out_of_date_is_briefed() {
    let dir = TempDir::new();
    providers(&dir, "");
    let provider = Arc::new(Provider::default());
    // My approval, on an earlier commit; no review asked of me.
    let reviews = vec![Section::Reviews(vec![Review {
        reviewer: "me".into(),
        state: ReviewState::Approved,
        body: None,
        at: None,
        mine: true,
        outdated: true,
    }])];
    let engine = start(&dir, &script(&[1], reviews), &provider);
    sync(&engine);

    let row = row(&engine, 1);
    assert_eq!(row.care, gargouille_model::Care::NeedsMe);
    let brief = row.brief.expect("briefed: it needs me");
    assert_eq!(brief.rule, Some(BriefRule::ApprovalReset));
    assert_eq!(brief.group, Some(BriefGroup::NeedsYou));
}
