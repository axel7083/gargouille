//! The main window, driven like a user would: through roles, labels and clicks, on a real
//! engine reading a fake source.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::future::BoxFuture;
use gargouille::state::{LiveQuery, Row};
use gargouille::{Quit, Workspace};
use gargouille_engine::{Engine, EngineOptions, SourcesConfig, TokenStore};
use gargouille_model::{Action, Care, FeedEntry, Item, ItemKey, ItemState, ItemType, Reason, Section, Timestamp};
use gargouille_source::{
    Account, ConnectionConfig, Connector, FeedConfig, FeedKind, FeedState, Fetched, Poll, Receipt, Secrets, SourceKind,
    Target, Validator,
};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{AnyWindowHandle, App, AppContext as _, Role, TestAppContext, Window, base::Root};

// ----- a fake source: two items, details, done recorded -----

#[derive(Default)]
struct Fake {
    entries: Mutex<Vec<FeedEntry>>,
    done: Mutex<Vec<ItemKey>>,
}

struct FakeKind(Arc<Fake>);
struct FakeConnector(Arc<Fake>);

impl SourceKind for FakeKind {
    fn id(&self) -> &'static str {
        "fake"
    }

    fn feed_kinds(&self) -> &'static [FeedKind] {
        &[FeedKind {
            id: "notifications",
            label: "Notifications",
        }]
    }

    fn connect(&self, _: &ConnectionConfig, _: &dyn Secrets) -> gargouille_source::Result<Arc<dyn Connector>> {
        Ok(Arc::new(FakeConnector(Arc::clone(&self.0))))
    }
}

impl Connector for FakeConnector {
    fn account(&self) -> BoxFuture<'_, gargouille_source::Result<Account>> {
        Box::pin(async { Err(gargouille_source::Error::Unsupported) })
    }

    fn poll<'a>(&'a self, _: &'a FeedConfig, state: &'a FeedState) -> BoxFuture<'a, gargouille_source::Result<Poll>> {
        let entries = self.0.entries.lock().unwrap().clone();
        let state = state.clone();
        Box::pin(async move {
            Ok(Poll {
                entries,
                unchanged: false,
                complete: true,
                state,
                next_poll_after: None,
                quota: None,
            })
        })
    }

    fn details<'a>(
        &'a self,
        _: &'a ItemKey,
        _: Option<&'a Validator>,
    ) -> BoxFuture<'a, gargouille_source::Result<Fetched<Vec<Section>>>> {
        Box::pin(async {
            Ok(Fetched::Fresh {
                value: vec![Section::Facts(vec![gargouille_model::Fact {
                    label: "base".into(),
                    value: "main".into(),
                }])],
                validator: None,
            })
        })
    }

    fn actions(&self, _: &Item, _: &[Section]) -> Vec<Action> {
        vec![Action::MarkDone]
    }

    fn perform<'a>(&'a self, target: &'a Target, _: &'a Action) -> BoxFuture<'a, gargouille_source::Result<Receipt>> {
        self.0.done.lock().unwrap().push(target.key.clone());
        Box::pin(async { Ok(Receipt::default()) })
    }
}

struct NoTokens;

impl TokenStore for NoTokens {
    fn get<'a>(&'a self, _: &'a str) -> BoxFuture<'a, gargouille_engine::Result<Option<String>>> {
        Box::pin(async { Ok(None) })
    }
}

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "gargouille-ui-{}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
            Timestamp::now().0
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn key(number: u64) -> ItemKey {
    ItemKey::change("fake", "example.com", "acme/widget", number)
}

fn entry(number: u64, reason: Reason) -> FeedEntry {
    FeedEntry {
        item: Item {
            key: key(number),
            connection: "fake".into(),
            item_type: ItemType::PullRequest,
            title: format!("Change {number}"),
            state: ItemState::Open,
            url: format!("https://example.com/acme/widget/pull/{number}"),
            author: Some("someone".into()),
            author_is_bot: false,
            created_at: None,
            updated_at: Timestamp(1000 + i64::try_from(number).unwrap()),
            labels: Vec::new(),
            ext: None,
        },
        thread: Some(format!("thread-{number}")),
        reason: Some(reason),
        unread: true,
        position: None,
        board_status: None,
        board_color: None,
        keep_stored_item: false,
    }
}

const SOURCES: &str = r#"
version = 1

[[connection]]
id = "fake"
kind = "fake"
url = "https://example.com"
auth = "none"

[[feed]]
id = "inbox"
connection = "fake"
kind = "notifications"
"#;

fn engine(dir: &TempDir, fake: &Arc<Fake>) -> Arc<Engine> {
    Arc::new(
        Engine::start(EngineOptions {
            database: dir.0.join("gargouille.db"),
            sources: SourcesConfig::parse(SOURCES).unwrap(),
            kinds: vec![Arc::new(FakeKind(Arc::clone(fake)))],
            tokens: Arc::new(NoTokens),
            poll_interval: Duration::from_secs(3600),
            background_sync: false,
        })
        .unwrap(),
    )
}

// ----- driving the window -----

fn open(cx: &mut TestAppContext, engine: Result<Arc<Engine>, String>) -> AnyWindowHandle {
    open_workspace(cx, engine).0
}

fn open_workspace(
    cx: &mut TestAppContext,
    engine: Result<Arc<Engine>, String>,
) -> (AnyWindowHandle, gpui_kit::Entity<Workspace>) {
    // The engine answers from its own threads, in real time: the test is not deterministic in
    // that, and says so.
    cx.executor().allow_parking();
    cx.update(|cx| {
        gargouille::init(cx).expect("the app sets up");
        // No motion: toasts appear at once instead of sliding in on the test clock.
        cx.set_reduce_motion(true);
        let (window, workspace) = gargouille::open_main_window(engine, cx).expect("the main window opens");
        assert!(window.downcast::<Root>().is_some(), "a gpui-kit Root");
        (window, workspace)
    })
}

/// Renders until `check` holds; the engine answers from its own threads, in real time.
fn wait_until(cx: &mut TestAppContext, window: AnyWindowHandle, mut check: impl FnMut(&mut Window, &mut App) -> bool) {
    for _ in 0..500 {
        cx.run_until_parked();
        let holds = cx
            .update_window(window, |_, window, cx| {
                window.render_frame(cx);
                check(window, cx)
            })
            .unwrap();
        if holds {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the window never got there");
}

fn row_id(number: u64) -> gpui_kit::ElementId {
    gpui_kit::ElementId::Name(format!("row-{}", key(number)).into())
}

// ----- tests -----

#[gpui_kit::test]
fn the_inbox_shows_what_needs_me(cx: &mut TestAppContext) {
    let (dir, fake) = (TempDir::new(), Arc::new(Fake::default()));
    *fake.entries.lock().unwrap() = vec![entry(1, Reason::ReviewRequested), entry(2, Reason::Subscribed)];
    let window = open(cx, Ok(engine(&dir, &fake)));

    wait_until(cx, window, |window, _| window.try_find(row_id(1)).is_some());
    cx.update_window(window, |_, window, _| {
        let row = window.find(row_id(1));
        assert_eq!(row.role(), Some(Role::ListItem));
        assert_eq!(row.label(), Some("Change 1"));
        assert!(window.try_find(row_id(2)).is_none(), "subscribed: not in Needs me");
    })
    .unwrap();

    cx.update_window(window, |_, window, cx| window.click("bucket-all", cx))
        .unwrap();
    wait_until(cx, window, |window, _| window.try_find(row_id(2)).is_some());
}

#[gpui_kit::test]
fn done_in_the_item_panel_leaves_the_inbox_in_the_same_frame(cx: &mut TestAppContext) {
    let (dir, fake) = (TempDir::new(), Arc::new(Fake::default()));
    *fake.entries.lock().unwrap() = vec![entry(1, Reason::ReviewRequested), entry(3, Reason::Mention)];
    let window = open(cx, Ok(engine(&dir, &fake)));
    wait_until(cx, window, |window, _| window.try_find(row_id(1)).is_some());

    cx.update_window(window, |_, window, cx| window.click(row_id(1), cx))
        .unwrap();
    wait_until(cx, window, |window, _| window.try_find("item-done").is_some());
    cx.update_window(window, |_, window, _| {
        assert_eq!(window.find(row_id(1)).selected(), Some(true));
    })
    .unwrap();
    // The details come from the source, through the bridge.
    wait_until(cx, window, |window, _| window.try_find_by_label("Facts").is_some());

    cx.update_window(window, |_, window, cx| window.click("item-done", cx))
        .unwrap();
    wait_until(cx, window, |window, _| window.try_find(row_id(1)).is_none());
    cx.update_window(window, |_, window, _| {
        // The frame the row left is the frame the panel says it is done: one update for both.
        assert_eq!(window.find("item-done").label(), Some("Not done"));
        assert!(window.try_find(row_id(3)).is_some(), "the other item stays");
    })
    .unwrap();
    wait_until(cx, window, |_, _| fake.done.lock().unwrap().contains(&key(1)));
}

#[gpui_kit::test]
fn an_engine_that_cannot_start_is_shown(cx: &mut TestAppContext) {
    let window = open(cx, Err("sources.toml: connection \"x\" is declared twice".into()));
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let failed = window.find("engine-failed");
        assert_eq!(failed.label(), Some("Gargouille could not start"));
    })
    .unwrap();
}

#[gpui_kit::test]
fn ten_thousand_rows_render_only_what_is_visible(cx: &mut TestAppContext) {
    let (dir, fake) = (TempDir::new(), Arc::new(Fake::default()));
    let (window, workspace) = open_workspace(cx, Ok(engine(&dir, &fake)));
    wait_until(cx, window, |window, _| window.try_find("inbox-empty").is_some());

    let rows: Vec<Row> = (0..10_000)
        .map(|number| Row {
            key: key(number),
            title: format!("Change {number}").into(),
            item_type: ItemType::PullRequest,
            state: ItemState::Open,
            care: Care::NeedsMe,
            meta: "acme/widget · review requested".into(),
            done: false,
        })
        .collect();
    let inbox: gpui_kit::Entity<LiveQuery> =
        cx.update(|cx| workspace.read(cx).inbox().unwrap().read(cx).live_query().clone());
    cx.update(|cx| inbox.update(cx, |inbox, cx| inbox.set(rows, cx)));

    let started = std::time::Instant::now();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let drawn = window.find_all_by_role(Role::ListItem).len();
        assert!((1..100).contains(&drawn), "{drawn} rows drawn for 10 000");
    })
    .unwrap();
    // A generous bound for debug builds on CI; the frame budget is checked in release by hand.
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "a frame took {:?}",
        started.elapsed()
    );
}

#[gpui_kit::test]
fn every_label_comes_from_the_translations(cx: &mut TestAppContext) {
    // A missing key is shown as the key itself (`inbox.bucket.all`): no label may look like one.
    let (dir, fake) = (TempDir::new(), Arc::new(Fake::default()));
    let window = open(cx, Ok(engine(&dir, &fake)));
    wait_until(cx, window, |window, _| window.try_find("inbox-empty").is_some());
    cx.update_window(window, |_, window, _| {
        for element in window.elements() {
            let Some(label) = element.label() else { continue };
            assert!(
                label.contains(' ') || !label.contains('.'),
                "{:?} shows {label:?}, a missing translation key",
                element.path()
            );
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn quit_is_bound_to_the_platform_shortcut(cx: &mut TestAppContext) {
    let _ = open(cx, Err("not needed".into()));
    let bound = cx.update(|cx| {
        cx.key_bindings()
            .borrow()
            .bindings_for_action(&Quit)
            .any(|binding| format!("{:?}", binding.keystrokes()).contains('q'))
    });
    assert!(bound, "Quit has no key binding");
}

#[gpui_kit::test]
fn a_new_item_that_needs_me_is_told_and_a_click_opens_it(cx: &mut TestAppContext) {
    let (dir, fake) = (TempDir::new(), Arc::new(Fake::default()));
    let mut fresh = entry(4, Reason::ReviewRequested);
    // Updated after the engine started: new, so it is told.
    fresh.item.updated_at = Timestamp(Timestamp::now().0 + 60_000);
    *fake.entries.lock().unwrap() = vec![fresh];
    let window = open(cx, Ok(engine(&dir, &fake)));

    // In the window (and the system's notification center), once it has slid in.
    wait_until(cx, window, |window, _| {
        window.try_find("notification").is_some_and(|note| note.visible())
    });
    cx.update_window(window, |_, window, cx| {
        assert!(window.try_find(row_id(4)).is_some(), "and in the inbox");
        window.click("notification", cx);
    })
    .unwrap();

    wait_until(cx, window, |window, _| window.try_find("item-done").is_some());
    cx.update_window(window, |_, window, _| {
        assert_eq!(
            window.find(row_id(4)).selected(),
            Some(true),
            "the item it told about is open"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn the_status_bar_says_when_the_sources_were_read(cx: &mut TestAppContext) {
    let (dir, fake) = (TempDir::new(), Arc::new(Fake::default()));
    let window = open(cx, Ok(engine(&dir, &fake)));

    wait_until(cx, window, |window, _| {
        window
            .try_find("status-sync")
            .and_then(|line| line.value().map(str::to_owned))
            .as_deref()
            == Some("Read just now")
    });
    cx.update_window(window, |_, window, _| {
        assert!(window.try_find("status-problem").is_none(), "nothing went wrong");
        assert!(window.try_find("status-read-now").is_some());
    })
    .unwrap();
}
