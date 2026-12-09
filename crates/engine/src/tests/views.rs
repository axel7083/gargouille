//! Views: the built-in ones over why the feeds bring items, a board feed's cards in columns.

use std::sync::Arc;
use std::time::Duration;

use futures::executor::block_on;
use gargouille_model::{FeedEntry, ItemState, Reason, Timestamp};

use super::{FakeKind, FakeTokens, Script, TempDir, entry, key};
use crate::{AgentsConfig, Engine, EngineOptions, Origin, SourcesConfig, ViewId};

/// A notifications feed and a board, read through one connection.
const SOURCES: &str = r#"
version = 1

[[connection]]
id = "fake"
kind = "fake"
url = "https://example.com"

[[feed]]
id = "inbox"
connection = "fake"
kind = "notifications"

[[feed]]
id = "roadmap"
connection = "fake"
kind = "board"
name = "Roadmap"
"#;

/// An engine on [`SOURCES`] that reads no feed: the tests store what the feeds said.
fn start(dir: &TempDir) -> Engine {
    Engine::start(EngineOptions {
        database: dir.0.join("gargouille.db"),
        sources: SourcesConfig::parse(SOURCES).unwrap(),
        agents: AgentsConfig::default(),
        providers: dir.0.join("providers.toml"),
        llm: Arc::new(gargouille_llm::HttpConnect),
        kinds: vec![Arc::new(FakeKind(Arc::new(Script::default())))],
        tokens: Arc::new(FakeTokens::default()),
        poll_interval: Duration::from_secs(3600),
        git: crate::GitOptions::new(dir.0.join("data")),
    })
    .unwrap()
}

/// Stores `entries` as what feed `feed` holds now.
fn put(engine: &Engine, feed: &str, entries: &[FeedEntry]) {
    engine
        .shared
        .store
        .write(|w| w.put_feed(feed, "fake", entries, true))
        .unwrap();
}

/// `number` as a card of column `status` at `position`.
fn card(number: u64, status: Option<&str>, position: u32) -> FeedEntry {
    FeedEntry {
        position: Some(position),
        board_status: status.map(str::to_owned),
        board_color: status.map(|_| "green".to_owned()),
        ..entry(number, Reason::Watching, Timestamp(100 + i64::from(position)))
    }
}

fn numbers(engine: &Engine, id: ViewId) -> Vec<u64> {
    block_on(engine.view(id))
        .unwrap()
        .into_iter()
        .map(|row| match row.row.item.key.item() {
            gargouille_model::ItemRef::Change(number) => *number,
            other => panic!("{other:?}"),
        })
        .collect()
}

#[test]
fn the_built_in_views_keep_items_by_why_the_feeds_bring_them() {
    let dir = TempDir::new();
    let engine = start(&dir);
    let merged = FeedEntry {
        item: gargouille_model::Item {
            state: ItemState::Merged,
            ..entry(5, Reason::ReviewRequested, Timestamp(50)).item
        },
        ..entry(5, Reason::ReviewRequested, Timestamp(50))
    };
    put(
        &engine,
        "inbox",
        &[
            entry(1, Reason::ReviewRequested, Timestamp(10)),
            entry(2, Reason::Author, Timestamp(20)),
            entry(3, Reason::Mention, Timestamp(30)),
            entry(4, Reason::ReviewRequested, Timestamp(40)),
            merged,
        ],
    );
    // Assigned on the board: a reason of another feed counts too.
    put(
        &engine,
        "roadmap",
        &[FeedEntry {
            reason: Some(Reason::Assigned),
            ..card(3, Some("Doing"), 1)
        }],
    );

    assert_eq!(
        numbers(&engine, ViewId::ReviewRequests),
        [4, 1],
        "newest first; a merged change is left out"
    );
    assert_eq!(numbers(&engine, ViewId::Authored), [2]);
    assert_eq!(numbers(&engine, ViewId::Assigned), [3]);

    // Done: out of the built-in views.
    block_on(engine.mark_done(key(4), Origin::Click)).unwrap();
    assert_eq!(numbers(&engine, ViewId::ReviewRequests), [1]);

    let counts: Vec<(ViewId, usize)> = block_on(engine.views())
        .unwrap()
        .into_iter()
        .map(|view| (view.id, view.count))
        .collect();
    assert_eq!(
        counts,
        [
            (ViewId::ReviewRequests, 1),
            (ViewId::Authored, 1),
            (ViewId::Assigned, 1),
            (ViewId::Board("roadmap".into()), 1),
        ]
    );
}

#[test]
fn a_board_feed_is_a_view_of_its_cards_in_the_boards_order() {
    let dir = TempDir::new();
    let engine = start(&dir);
    put(&engine, "inbox", &[entry(9, Reason::Mention, Timestamp(900))]);
    put(
        &engine,
        "roadmap",
        &[
            card(1, Some("Shipped"), 3),
            card(2, Some("Up next"), 1),
            card(3, None, 2),
            card(4, Some("Up next"), 0),
        ],
    );

    let views = block_on(engine.views()).unwrap();
    let board = views
        .iter()
        .find(|view| view.id == ViewId::Board("roadmap".into()))
        .expect("the board feed is a view");
    assert_eq!(board.count, 4);
    let feed = board.feed.as_ref().expect("with its feed");
    assert_eq!(
        (feed.name.as_deref(), feed.connection.as_str()),
        (Some("Roadmap"), "fake")
    );
    assert!(
        !views.iter().any(|view| view.id == ViewId::Board("inbox".into())),
        "a notifications feed is not a board"
    );

    let rows = block_on(engine.view(ViewId::Board("roadmap".into()))).unwrap();
    let cards: Vec<(u64, Option<String>)> = rows
        .iter()
        .map(|row| {
            let number = match row.row.item.key.item() {
                gargouille_model::ItemRef::Change(number) => *number,
                other => panic!("{other:?}"),
            };
            (number, row.card.as_ref().and_then(|card| card.status.clone()))
        })
        .collect();
    assert_eq!(
        cards,
        [
            (4, Some("Up next".into())),
            (2, Some("Up next".into())),
            (3, None),
            (1, Some("Shipped".into())),
        ],
        "by position, each with its column"
    );
    assert_eq!(
        rows[0].card.as_ref().and_then(|card| card.color.as_deref()),
        Some("green")
    );
    assert!(
        numbers(&engine, ViewId::Board("inbox".into())).is_empty(),
        "a feed that is not a board keeps nothing"
    );
}
