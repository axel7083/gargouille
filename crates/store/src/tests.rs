use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use gargouille_model::{Care, FeedEntry, Item, ItemKey, ItemState, ItemType, Label, Reason, Revision, Timestamp};

use crate::{CACHE_VERSION, Change, Entity, Error, Store};

/// A folder of its own under the system's temp directory, removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "gargouille-store-{}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
            Timestamp::now().0
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn db(&self) -> PathBuf {
        self.0.join("gargouille.db")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn key(number: u64) -> ItemKey {
    ItemKey::change("github", "github.com", "acme/widget", number)
}

fn item(number: u64, updated_at: i64) -> Item {
    Item {
        key: key(number),
        connection: "github".into(),
        item_type: ItemType::PullRequest,
        title: format!("Change {number}"),
        state: ItemState::Open,
        url: format!("https://github.com/acme/widget/pull/{number}"),
        author: Some("octocat".into()),
        author_is_bot: false,
        created_at: None,
        updated_at: Timestamp(updated_at),
        labels: vec![Label {
            name: "bug".into(),
            color: Some("d73a4a".into()),
        }],
        ext: Some(serde_json::json!({"draft": false})),
    }
}

fn entry(item: Item, reason: Reason) -> FeedEntry {
    FeedEntry {
        item,
        thread: Some("thread-1".into()),
        reason: Some(reason),
        unread: true,
        position: None,
        board_status: None,
        board_color: None,
        keep_stored_item: false,
    }
}

fn revision(store: &Store) -> Revision {
    store.read(|reader| reader.revision()).unwrap()
}

fn open(path: &Path) -> Store {
    Store::open(path).unwrap()
}

#[test]
fn a_new_store_starts_at_revision_zero_and_reopens() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    assert_eq!(revision(&store), Revision(0));
    drop(store);
    let store = open(&dir.db());
    assert_eq!(revision(&store), Revision(0));
}

#[test]
fn the_cache_survives_a_reopen() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    store
        .write(|w| w.put_feed("notifications", "github", &[entry(item(1, 100), Reason::Mention)], true))
        .unwrap();
    drop(store);
    let store = open(&dir.db());
    assert!(store.read(|r| r.item(&key(1))).unwrap().is_some());
    assert_eq!(
        store.read(|r| r.thread(&key(1), "github")).unwrap().as_deref(),
        Some("thread-1")
    );
}

#[test]
fn a_poll_is_stored_and_read_back_with_its_labels_and_reason() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let ((), commit) = store
        .write(|w| {
            w.put_feed(
                "notifications",
                "github",
                &[entry(item(1, 100), Reason::ReviewRequested)],
                true,
            )
        })
        .unwrap();

    assert_eq!(commit.revision, Revision(1));
    assert!(commit.changes.contains(&Change {
        entity: Entity::Item,
        key: key(1).to_string()
    }));
    assert!(commit.changes.contains(&Change {
        entity: Entity::Feed,
        key: "notifications".into()
    }));

    let rows = store.read(|r| r.feed("notifications")).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].item, item(1, 100));
    assert_eq!(rows[0].reason, Some(Reason::ReviewRequested));
    assert!(rows[0].unread);
}

#[test]
fn polling_the_same_data_again_changes_nothing() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let entries = [entry(item(1, 100), Reason::Mention)];
    store
        .write(|w| w.put_feed("notifications", "github", &entries, true))
        .unwrap();
    let ((), commit) = store
        .write(|w| w.put_feed("notifications", "github", &entries, true))
        .unwrap();
    assert!(commit.changes.is_empty(), "{:?}", commit.changes);
    assert_eq!(commit.revision, Revision(1), "no change, no new revision");
}

#[test]
fn a_complete_poll_drops_entries_that_left_the_feed() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    store
        .write(|w| {
            w.put_feed(
                "notifications",
                "github",
                &[
                    entry(item(1, 100), Reason::Mention),
                    entry(item(2, 100), Reason::Mention),
                ],
                true,
            )
        })
        .unwrap();
    store
        .write(|w| w.put_feed("notifications", "github", &[entry(item(2, 100), Reason::Mention)], true))
        .unwrap();
    let keys: Vec<_> = store
        .read(|r| r.feed("notifications"))
        .unwrap()
        .into_iter()
        .map(|row| row.item.key)
        .collect();
    assert_eq!(keys, [key(2)]);
    assert!(
        store.read(|r| r.item(&key(1))).unwrap().is_some(),
        "the item itself stays cached"
    );
}

#[test]
fn an_incomplete_poll_keeps_entries_it_did_not_reach() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    store
        .write(|w| w.put_feed("notifications", "github", &[entry(item(1, 100), Reason::Mention)], true))
        .unwrap();
    store
        .write(|w| {
            w.put_feed(
                "notifications",
                "github",
                &[entry(item(2, 100), Reason::Mention)],
                false,
            )
        })
        .unwrap();
    assert_eq!(store.read(|r| r.feed("notifications")).unwrap().len(), 2);
}

#[test]
fn a_done_item_comes_back_when_its_source_changes_it() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    store
        .write(|w| w.put_feed("notifications", "github", &[entry(item(1, 100), Reason::Mention)], true))
        .unwrap();
    let ((), commit) = store.write(|w| w.mark_done(&key(1), Timestamp(150))).unwrap();
    assert_eq!(
        commit.changes,
        [Change {
            entity: Entity::ItemState,
            key: key(1).to_string()
        }]
    );
    let state = store.read(|r| r.user_state(&key(1))).unwrap();
    assert!(state.is_done(Timestamp(100)));
    assert!(!state.is_done(Timestamp(200)), "a newer update brings it back");

    store.write(|w| w.reopen(&key(1))).unwrap();
    assert!(!store.read(|r| r.user_state(&key(1))).unwrap().is_done(Timestamp(100)));
}

#[test]
fn the_users_verdict_is_kept_and_can_be_cleared() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    store
        .write(|w| w.set_care(&key(1), Some(Care::Dismissed), Timestamp(1)))
        .unwrap();
    assert_eq!(
        store.read(|r| r.user_state(&key(1))).unwrap().care,
        Some(Care::Dismissed)
    );
    store.write(|w| w.set_care(&key(1), None, Timestamp(2))).unwrap();
    assert_eq!(store.read(|r| r.user_state(&key(1))).unwrap().care, None);
}

#[test]
fn a_cache_version_change_wipes_the_cache_but_keeps_user_data() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    store
        .write(|w| w.put_feed("notifications", "github", &[entry(item(1, 100), Reason::Mention)], true))
        .unwrap();
    store.write(|w| w.mark_done(&key(1), Timestamp(2))).unwrap();
    drop(store);

    let connection = rusqlite::Connection::open(dir.db()).unwrap();
    connection
        .execute(
            "UPDATE meta SET value = ?1 WHERE name = 'cache_version'",
            [(CACHE_VERSION - 1).to_string()],
        )
        .unwrap();
    drop(connection);

    let store = open(&dir.db());
    assert!(
        store.read(|r| r.item(&key(1))).unwrap().is_none(),
        "the cache was rebuilt"
    );
    assert!(
        store.read(|r| r.user_state(&key(1))).unwrap().done_at.is_some(),
        "user data survived"
    );
}

#[test]
fn changes_are_read_back_in_order_and_can_be_pruned() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    store.write(|w| w.mark_read(&key(1), Timestamp(1))).unwrap();
    store.write(|w| w.mark_read(&key(2), Timestamp(2))).unwrap();
    let changes = store.read(|r| r.changes_since(Revision(0))).unwrap();
    let keys: Vec<_> = changes
        .iter()
        .map(|(rev, change)| (rev.0, change.key.clone()))
        .collect();
    assert_eq!(keys, [(1, key(1).to_string()), (2, key(2).to_string())]);

    store.prune_changes(Revision(2)).unwrap();
    assert_eq!(store.read(|r| r.changes_since(Revision(0))).unwrap().len(), 1);
}

#[test]
fn a_failed_write_leaves_nothing_behind() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let failed = store.write(|w| {
        w.mark_done(&key(1), Timestamp(1))?;
        Err::<(), _>(Error::Corrupt {
            column: "test",
            reason: "abort".into(),
        })
    });
    assert!(failed.is_err());
    assert_eq!(revision(&store), Revision(0));
    assert!(store.read(|r| r.user_state(&key(1))).unwrap().done_at.is_none());
}

#[test]
fn a_database_from_a_newer_version_is_refused() {
    let dir = TempDir::new();
    drop(open(&dir.db()));
    let connection = rusqlite::Connection::open(dir.db()).unwrap();
    connection.pragma_update(None, "user_version", 99).unwrap();
    drop(connection);
    assert!(matches!(Store::open(&dir.db()), Err(Error::TooNew { found: 99, .. })));
}

#[test]
fn a_write_is_logged_and_finished() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let (id, _) = store
        .write(|w| {
            w.start_write(
                &key(1),
                "github",
                "comment",
                Some(&serde_json::json!({"body": "hi"})),
                crate::Origin::Click,
                None,
                Timestamp(1),
            )
        })
        .unwrap();
    store
        .write(|w| w.finish_write(id, None, Some("https://example.com/c/1")))
        .unwrap();
    let writes = store.read(|r| r.writes(10)).unwrap();
    assert_eq!(writes.len(), 1);
    assert_eq!((writes[0].status.as_str(), writes[0].origin.as_str()), ("ok", "click"));
    assert_eq!(writes[0].link.as_deref(), Some("https://example.com/c/1"));
}

#[test]
fn notifications_are_remembered_per_version() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    store
        .write(|w| w.record_notified(&key(1), Timestamp(100), crate::Tier::Interrupt, Timestamp(1)))
        .unwrap();
    assert!(store.read(|r| r.was_notified(&key(1), Timestamp(100))).unwrap());
    assert!(
        !store.read(|r| r.was_notified(&key(1), Timestamp(200))).unwrap(),
        "a newer version is news again"
    );
}

#[test]
fn connection_status_merges_instead_of_wiping() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let quota = gargouille_model::Quota {
        remaining: 4000,
        limit: 5000,
        reset_at: None,
    };
    let quota_of = |store: &Store| {
        let row = store.read(|r| r.connection_status("github")).unwrap().unwrap();
        (
            row.quota.map(|quota| quota.remaining),
            row.offline_since.map(|at| at.0),
            row.last_error,
        )
    };
    let ((), first) = store.write(|w| w.connection_reached("github", Some(quota))).unwrap();
    let ((), again) = store.write(|w| w.connection_reached("github", Some(quota))).unwrap();
    assert_eq!((first.changes.len(), again.changes.len()), (1, 0));

    // A 304 has no quota: the stored one stays.
    store.write(|w| w.connection_reached("github", None)).unwrap();
    assert_eq!(quota_of(&store), (Some(4000), None, None));

    // Offline twice: the first failure is when it went offline; the quota stays.
    store
        .write(|w| w.connection_failed("github", "VPN down", true, Timestamp(10)))
        .unwrap();
    store
        .write(|w| w.connection_failed("github", "VPN down", true, Timestamp(20)))
        .unwrap();
    assert_eq!(quota_of(&store), (Some(4000), Some(10), Some("VPN down".into())));

    store.write(|w| w.connection_reached("github", None)).unwrap();
    assert_eq!(quota_of(&store), (Some(4000), None, None));
}

#[test]
fn a_notification_is_recorded_once() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let record = |store: &Store| {
        store
            .write(|w| w.record_notified(&key(1), Timestamp(100), crate::Tier::Interrupt, Timestamp(1)))
            .unwrap()
            .0
    };
    assert!(record(&store));
    assert!(!record(&store), "the second caller is told it is not new");
}

#[test]
fn an_entry_missing_from_a_complete_poll_leaves_whatever_the_clock_says() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let both = [
        entry(item(1, 100), Reason::Mention),
        entry(item(2, 100), Reason::Mention),
    ];
    store
        .write(|w| w.put_feed("notifications", "github", &both, true))
        .unwrap();
    store
        .write(|w| w.put_feed("notifications", "github", &both[..1], true))
        .unwrap();
    assert_eq!(store.read(|r| r.feed("notifications")).unwrap().len(), 1);
}

#[test]
fn done_on_an_item_not_cached_yet_still_comes_back() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    store.write(|w| w.mark_done(&key(1), Timestamp(50))).unwrap();
    let state = store.read(|r| r.user_state(&key(1))).unwrap();
    assert!(state.is_done(Timestamp(40)));
    assert!(!state.is_done(Timestamp(60)), "a later update brings it back");
}

#[test]
fn a_feed_cursor_round_trips_and_entries_span_feeds() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let cursor = crate::FeedCursor {
        etag: Some("W/\"1\"".into()),
        next_poll_at: Some(Timestamp(60)),
        ..crate::FeedCursor::default()
    };
    store
        .write(|w| {
            w.put_feed("notifications", "github", &[entry(item(1, 100), Reason::Mention)], true)?;
            w.put_feed("board", "github", &[entry(item(2, 200), Reason::Assigned)], true)?;
            w.put_feed_cursor("notifications", "github", &cursor)
        })
        .unwrap();
    assert_eq!(store.read(|r| r.feed_cursor("notifications")).unwrap(), Some(cursor));
    let feeds: Vec<_> = store
        .read(|r| r.entries())
        .unwrap()
        .into_iter()
        .map(|entry| entry.feed)
        .collect();
    assert_eq!(feeds, ["board", "notifications"], "newest item first");
}

#[test]
fn an_entry_that_keeps_the_stored_item_does_not_replace_it() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    store
        .write(|w| w.put_feed("notifications", "github", &[entry(item(1, 100), Reason::Mention)], true))
        .unwrap();
    let mut stand_in = entry(item(1, 50), Reason::Mention);
    stand_in.item.title = "stand-in".into();
    stand_in.keep_stored_item = true;
    store
        .write(|w| w.put_feed("notifications", "github", &[stand_in], true))
        .unwrap();
    let stored = store.read(|r| r.item(&key(1))).unwrap().unwrap();
    assert_eq!((stored.title.as_str(), stored.updated_at), ("Change 1", Timestamp(100)));
    assert_eq!(
        store.read(|r| r.feed_versions("notifications")).unwrap()[&key(1)],
        Timestamp(100)
    );
}

#[test]
fn details_are_stored_and_touch_only_when_they_change() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    store
        .write(|w| w.put_feed("notifications", "github", &[entry(item(1, 100), Reason::Mention)], true))
        .unwrap();
    let sections = vec![gargouille_model::Section::Facts(vec![gargouille_model::Fact {
        label: "base".into(),
        value: "main".into(),
    }])];
    let ((), first) = store
        .write(|w| w.put_details(&key(1), &sections, Some("e1"), Timestamp(5)))
        .unwrap();
    assert!(first.changes.contains(&Change {
        entity: Entity::Details,
        key: key(1).to_string()
    }));
    let ((), again) = store
        .write(|w| w.put_details(&key(1), &sections, Some("e2"), Timestamp(6)))
        .unwrap();
    assert!(again.changes.is_empty(), "the same sections change nothing visible");
    let details = store.read(|r| r.details(&key(1))).unwrap().unwrap();
    assert_eq!(
        (details.sections, details.validator.as_deref(), details.fetched_at),
        (sections, Some("e2"), Timestamp(6))
    );
}

#[test]
fn an_agents_choices_are_remembered_replaced_and_kept_per_agent() {
    use gargouille_model::agent::ConfigValue;

    let dir = TempDir::new();
    let store = open(&dir.db());
    let choose = |agent: &str, id: &str, value: ConfigValue| {
        store
            .write(|w| w.set_agent_choice(agent, id, &value, Timestamp(1)))
            .unwrap()
    };
    choose("claude", "model", ConfigValue::Id("opus".into()));
    choose("claude", "fast", ConfigValue::Boolean(true));
    choose("codex", "model", ConfigValue::Id("gpt".into()));
    let ((), commit) = choose("claude", "model", ConfigValue::Id("sonnet".into()));
    // Nothing lists them.
    assert_eq!(commit.changes, []);

    drop(store);
    let store = open(&dir.db());
    assert_eq!(
        store.read(|r| r.agent_choices("claude")).unwrap(),
        [
            ("fast".to_owned(), ConfigValue::Boolean(true)),
            ("model".to_owned(), ConfigValue::Id("sonnet".into())),
        ]
    );
    assert_eq!(
        store.read(|r| r.agent_choices("codex")).unwrap(),
        [("model".to_owned(), ConfigValue::Id("gpt".into()))]
    );
    assert_eq!(store.read(|r| r.agent_choices("opencode")).unwrap(), []);
}

#[test]
fn a_database_at_the_first_migration_gains_agent_choices_and_keeps_its_data() {
    use gargouille_model::agent::ConfigValue;

    let dir = TempDir::new();
    let mut connection = rusqlite::Connection::open(dir.db()).unwrap();
    let transaction = connection.transaction().unwrap();
    transaction.execute_batch(crate::MIGRATIONS[0]).unwrap();
    transaction.pragma_update(None, "user_version", 1).unwrap();
    transaction
        .execute(
            "INSERT INTO item_state (key, done_at, rev) VALUES (?1, 5, 1)",
            [key(1).to_string()],
        )
        .unwrap();
    transaction.commit().unwrap();
    drop(connection);

    let store = open(&dir.db());
    assert_eq!(
        store.read(|r| r.user_state(&key(1))).unwrap().done_at,
        Some(Timestamp(5))
    );
    store
        .write(|w| w.set_agent_choice("fake", "fast", &ConfigValue::Boolean(false), Timestamp(1)))
        .unwrap();
    assert_eq!(
        store.read(|r| r.agent_choices("fake")).unwrap(),
        [("fast".to_owned(), ConfigValue::Boolean(false))]
    );
}
