//! Gargouille's own model calls: every attempt recorded, its cost computed once from the price
//! known then, spend summed per day, role and provider.

use gargouille_model::Timestamp;

use super::{TempDir, open};
use crate::{LlmCallRow, NewLlmCall, NewPrice, SpendRow, Store};

/// 2026-12-09T10:00:00Z.
const DAY: i64 = 1_796_810_400_000;
const HOUR: i64 = 3_600_000;

fn attempt(at: i64, role: &str, outcome: &str, tokens: Option<(u64, u64)>) -> NewLlmCall {
    NewLlmCall {
        at: Timestamp(at),
        role: role.into(),
        provider: "company".into(),
        form: "anthropic".into(),
        model: "claude-haiku-5-5".into(),
        mode: "schema".into(),
        input_tokens: tokens.map(|(input, _)| input),
        output_tokens: tokens.map(|(_, output)| output),
        duration_ms: 800,
        outcome: outcome.into(),
        error: (outcome != "ok").then(|| format!("{outcome} happened")),
    }
}

fn price(at: i64, input: u64, output: u64) -> NewPrice {
    NewPrice {
        provider: "company".into(),
        model: "claude-haiku-5-5".into(),
        input_micros_per_mtok: input,
        output_micros_per_mtok: output,
        source: "user".into(),
        at: Timestamp(at),
    }
}

fn record(store: &Store, attempts: &[NewLlmCall]) -> i64 {
    store.write(|w| w.record_llm_call(attempts)).unwrap().0
}

#[test]
fn every_attempt_of_a_call_is_a_row_sharing_the_call() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let call = record(
        &store,
        &[
            attempt(DAY, "brief", "rate_limited", None),
            attempt(DAY + 1000, "brief", "invalid", Some((100, 20))),
            attempt(DAY + 2000, "brief", "ok", Some((130, 25))),
        ],
    );
    let other = record(&store, &[attempt(DAY + 5000, "suggestion", "timeout", None)]);
    assert_ne!(call, other);

    let rows = store.read(|r| r.llm_calls(10)).unwrap();
    assert_eq!(rows.len(), 4);
    // Newest first.
    assert_eq!(rows[0].call, other);
    assert_eq!(rows[0].attempt, 1);
    let first: Vec<&LlmCallRow> = rows.iter().filter(|row| row.call == call).collect();
    assert_eq!(
        first
            .iter()
            .map(|row| (row.attempt, row.outcome.as_str()))
            .collect::<Vec<_>>(),
        [(3, "ok"), (2, "invalid"), (1, "rate_limited")]
    );
    assert_eq!(first[2].id, call, "a call is named by its first attempt");
    assert_eq!(first[0].input_tokens, Some(130));
    assert_eq!(first[2].error.as_deref(), Some("rate_limited happened"));
    assert_eq!(first[0].cost_nanos, None, "no price known");
    assert_eq!(first[0].price, None);
}

#[test]
fn a_cost_is_computed_once_with_the_price_known_then() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    // $1 and $5 per million tokens, then dearer from an hour later.
    let cheap = store
        .write(|w| w.add_price(&price(DAY, 1_000_000, 5_000_000)))
        .unwrap()
        .0;
    record(&store, &[attempt(DAY + 10, "brief", "ok", Some((1000, 200)))]);
    let dear = store
        .write(|w| w.add_price(&price(DAY + HOUR, 2_000_000, 10_000_000)))
        .unwrap()
        .0;
    record(&store, &[attempt(DAY + 2 * HOUR, "brief", "ok", Some((1000, 200)))]);
    // A price added later does not change what was costed before.
    store
        .write(|w| w.add_price(&price(DAY - HOUR, 9_000_000, 9_000_000)))
        .unwrap();

    let rows = store.read(|r| r.llm_calls(10)).unwrap();
    assert_eq!(rows[1].price, Some(cheap));
    // 1000 × $1/M + 200 × $5/M = $0.002 = 2 000 000 nano-dollars.
    assert_eq!(rows[1].cost_nanos, Some(2_000_000));
    assert_eq!(rows[0].price, Some(dear));
    assert_eq!(rows[0].cost_nanos, Some(4_000_000));

    // An attempt without tokens costs nothing known, even priced.
    record(&store, &[attempt(DAY + 3 * HOUR, "brief", "timeout", None)]);
    let rows = store.read(|r| r.llm_calls(1)).unwrap();
    assert_eq!(rows[0].cost_nanos, None);
    assert_eq!(rows[0].price, None, "no cost was computed with it");
}

#[test]
fn spend_is_summed_per_day_role_and_provider() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    store.write(|w| w.add_price(&price(0, 1_000_000, 5_000_000))).unwrap();
    record(
        &store,
        &[
            attempt(DAY, "brief", "server_error", None),
            attempt(DAY + 1, "brief", "ok", Some((1000, 200))),
        ],
    );
    record(&store, &[attempt(DAY + HOUR, "brief", "ok", Some((1000, 200)))]);
    record(&store, &[attempt(DAY + HOUR, "suggestion", "ok", Some((500, 0)))]);
    let mut unpriced = attempt(DAY + HOUR, "brief", "ok", Some((10, 10)));
    unpriced.model = "unknown-model".into();
    record(&store, &[unpriced]);
    // The next day in UTC (midnight); in UTC+14, the whole of it is that day.
    record(&store, &[attempt(DAY + 14 * HOUR, "brief", "ok", Some((1000, 0)))]);

    let spend = store.read(|r| r.llm_spend(Timestamp(DAY - HOUR), 0)).unwrap();
    assert_eq!(
        spend,
        [
            SpendRow {
                day: "2026-12-09".into(),
                role: "brief".into(),
                provider: "company".into(),
                calls: 3,
                attempts: 4,
                failed: 1,
                input_tokens: 2010,
                output_tokens: 410,
                cost_nanos: 4_000_000,
                unpriced: 1,
            },
            SpendRow {
                day: "2026-12-09".into(),
                role: "suggestion".into(),
                provider: "company".into(),
                calls: 1,
                attempts: 1,
                failed: 0,
                input_tokens: 500,
                output_tokens: 0,
                cost_nanos: 500_000,
                unpriced: 0,
            },
            SpendRow {
                day: "2026-12-10".into(),
                role: "brief".into(),
                provider: "company".into(),
                calls: 1,
                attempts: 1,
                failed: 0,
                input_tokens: 1000,
                output_tokens: 0,
                cost_nanos: 1_000_000,
                unpriced: 0,
            },
        ]
    );

    let east = store.read(|r| r.llm_spend(Timestamp(DAY - HOUR), 14 * 3600)).unwrap();
    assert_eq!(
        east.iter().map(|row| row.day.as_str()).collect::<Vec<_>>(),
        ["2026-12-10", "2026-12-10"]
    );
    assert_eq!(east[0].calls, 4);
    let later = store.read(|r| r.llm_spend(Timestamp(DAY + 2 * HOUR), 0)).unwrap();
    assert_eq!(later.len(), 1, "only what was sent since");
}

#[test]
fn recording_publishes_nothing() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let (_, commit) = store
        .write(|w| w.record_llm_call(&[attempt(DAY, "brief", "ok", None)]))
        .unwrap();
    assert_eq!(commit.changes, []);
    assert!(
        store.write(|w| w.record_llm_call(&[])).is_err(),
        "a call has at least one attempt"
    );
}
