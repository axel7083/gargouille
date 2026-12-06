//! The main window, driven like a user would: through roles, labels and clicks, on a real
//! engine reading a fake source.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::future::BoxFuture;
use gargouille::state::{LiveQuery, Row};
use gargouille::{CloseTab, NextTab, OpenSettings, Quit, Setup, Vault, Workspace};
use gargouille_engine::TokenStore;
use gargouille_model::{Action, Care, FeedEntry, Item, ItemKey, ItemState, ItemType, Reason, Section, Timestamp};
use gargouille_source::{
    Account, ConnectionConfig, Connector, FeedConfig, FeedKind, FeedState, Fetched, Poll, Receipt, Secrets, SourceKind,
    Target, Validator,
};
use gargouille_ui::SidePanelWidth;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{AnyWindowHandle, App, AppContext as _, Pixels, Rems, Role, TestAppContext, Window, base::Root, point};

// ----- a fake source: two items, details, done recorded -----

#[derive(Default)]
struct Fake {
    entries: Mutex<Vec<FeedEntry>>,
    done: Mutex<Vec<ItemKey>>,
}

struct FakeKind(Arc<Fake>);
struct FakeConnector(Arc<Fake>);

impl SourceKind for FakeKind {
    fn identity(&self) -> gargouille_model::SourceIdentity {
        gargouille_model::SourceIdentity {
            id: "fake",
            name: "Fake",
            mark: b"<svg/>",
            color_light: 0,
            color_dark: 0,
        }
    }

    fn id(&self) -> &'static str {
        "fake"
    }

    fn feed_kinds(&self) -> &'static [FeedKind] {
        &[FeedKind {
            id: "notifications",
            label: "Notifications",
        }]
    }

    fn feed_options(&self, _: &str) -> &'static [&'static str] {
        &["days"]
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

/// The keychain, in memory.
#[derive(Default)]
struct FakeVault(Mutex<HashMap<String, String>>);

impl TokenStore for FakeVault {
    fn get<'a>(&'a self, account: &'a str) -> BoxFuture<'a, gargouille_engine::Result<Option<String>>> {
        let token = self.0.lock().unwrap().get(account).cloned();
        Box::pin(async move { Ok(token) })
    }
}

impl Vault for FakeVault {
    fn set(&self, account: String, secret: String) -> BoxFuture<'static, Result<(), String>> {
        self.0.lock().unwrap().insert(account, secret);
        Box::pin(async { Ok(()) })
    }

    fn delete(&self, account: String) -> BoxFuture<'static, Result<(), String>> {
        self.0.lock().unwrap().remove(&account);
        Box::pin(async { Ok(()) })
    }

    fn has(&self, account: String) -> BoxFuture<'static, Result<bool, String>> {
        let has = self.0.lock().unwrap().contains_key(&account);
        Box::pin(async move { Ok(has) })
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

/// The app's files in `dir`, with `sources` as `sources.toml`; the fake source, an in-memory vault.
fn setup(dir: &TempDir, fake: &Arc<Fake>, sources: &str) -> Arc<Setup> {
    let path = dir.0.join("sources.toml");
    std::fs::write(&path, sources).unwrap();
    Arc::new(Setup {
        sources: path,
        agents: dir.0.join("agents.toml"),
        database: dir.0.join("gargouille.db"),
        ui_state: dir.0.join("state").join("ui.toml"),
        kinds: vec![Arc::new(FakeKind(Arc::clone(fake)))],
        vault: Arc::new(FakeVault::default()),
        poll_interval: Duration::from_secs(3600),
    })
}

// ----- driving the window -----

fn open(cx: &mut TestAppContext, setup: Arc<Setup>) -> AnyWindowHandle {
    open_workspace(cx, setup).0
}

fn open_workspace(cx: &mut TestAppContext, setup: Arc<Setup>) -> (AnyWindowHandle, gpui_kit::Entity<Workspace>) {
    // The engine answers from its own threads, in real time: the test is not deterministic in
    // that, and says so.
    cx.executor().allow_parking();
    cx.update(|cx| {
        gargouille::init(cx).expect("the app sets up");
        // No motion: toasts appear at once instead of sliding in on the test clock.
        cx.set_reduce_motion(true);
        let (window, workspace) = gargouille::open_main_window(setup, cx).expect("the main window opens");
        assert!(window.downcast::<Root>().is_some(), "a gpui-kit Root");
        (window, workspace)
    })
}

/// Renders until `check` holds; the engine answers from its own threads, in real time.
#[track_caller]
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
    let window = open(cx, setup(&dir, &fake, SOURCES));

    wait_until(cx, window, |window, _| window.try_find(row_id(1)).is_some());
    cx.update_window(window, |_, window, _| {
        let row = window.find(row_id(1));
        assert_eq!(row.role(), Some(Role::ListBoxOption));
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
    let window = open(cx, setup(&dir, &fake, SOURCES));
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
fn the_keyboard_moves_through_the_inbox_and_opens_what_it_is_on(cx: &mut TestAppContext) {
    let (dir, fake) = (TempDir::new(), Arc::new(Fake::default()));
    *fake.entries.lock().unwrap() = vec![entry(1, Reason::ReviewRequested), entry(3, Reason::Mention)];
    let window = open(cx, setup(&dir, &fake, SOURCES));
    wait_until(cx, window, |window, _| {
        window.try_find(row_id(1)).is_some() && window.try_find(row_id(3)).is_some()
    });

    // Tab reaches the list: one tab stop, its rows are not.
    for _ in 0..20 {
        let there = cx
            .update_window(window, |_, window, cx| {
                window.render_frame(cx);
                window.find("inbox-rows").focused() == Some(true)
            })
            .unwrap();
        if there {
            break;
        }
        cx.update_window(window, |_, window, cx| window.focus_next(cx)).unwrap();
        cx.run_until_parked();
    }
    let selected = |cx: &mut TestAppContext| {
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            [1, 3]
                .into_iter()
                .filter(|&number| window.find(row_id(number)).selected() == Some(true))
                .collect::<Vec<_>>()
        })
        .unwrap()
    };
    cx.update_window(window, |_, window, _| {
        assert_eq!(window.find("inbox-rows").role(), Some(Role::ListBox));
        assert_eq!(window.find("inbox-rows").focused(), Some(true), "Tab reaches the list");
    })
    .unwrap();
    assert_eq!(selected(cx), Vec::<u64>::new(), "nothing selected yet");

    cx.simulate_keystrokes(window, "down");
    cx.run_until_parked();
    let first = selected(cx);
    assert_eq!(first.len(), 1, "Down selects the first row");
    wait_until(cx, window, |window, _| window.try_find("item-done").is_some());

    cx.simulate_keystrokes(window, "down");
    cx.run_until_parked();
    let second = selected(cx);
    assert_eq!(second.len(), 1);
    assert_ne!(first, second, "Down again selects the next one");

    cx.simulate_keystrokes(window, "home");
    cx.run_until_parked();
    assert_eq!(selected(cx), first, "Home goes back to the first");
}

#[gpui_kit::test]
fn an_engine_that_cannot_start_is_shown(cx: &mut TestAppContext) {
    let (dir, fake) = (TempDir::new(), Arc::new(Fake::default()));
    let window = open(cx, setup(&dir, &fake, "[[connection]]\nid = \"x\"\n"));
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
    let (window, workspace) = open_workspace(cx, setup(&dir, &fake, SOURCES));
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
        cx.update(|cx| workspace.read(cx).inbox(cx).unwrap().read(cx).live_query().clone());
    cx.update(|cx| inbox.update(cx, |inbox, cx| inbox.set(rows, cx)));

    let started = std::time::Instant::now();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let drawn = window.find_all_by_role(Role::ListBoxOption).len();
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
    let window = open(cx, setup(&dir, &fake, SOURCES));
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
    let (dir, fake) = (TempDir::new(), Arc::new(Fake::default()));
    let _ = open(cx, setup(&dir, &fake, SOURCES));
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
    let window = open(cx, setup(&dir, &fake, SOURCES));

    // In the window (and the system's notification center), once it has slid in.
    wait_until(cx, window, |window, _| {
        window.try_find("notification").is_some_and(|note| note.visible())
    });
    // The row comes through the inbox's own update, which may land a frame after the notification.
    wait_until(cx, window, |window, _| window.try_find(row_id(4)).is_some());
    cx.update_window(window, |_, window, cx| window.click("notification", cx))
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
    assert_eq!(tabs(cx, window), [("acme/widget!4".to_owned(), true)], "in its tab");
}

#[gpui_kit::test]
fn the_status_bar_says_when_the_sources_were_read(cx: &mut TestAppContext) {
    let (dir, fake) = (TempDir::new(), Arc::new(Fake::default()));
    let window = open(cx, setup(&dir, &fake, SOURCES));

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

// ----- the frame: places, the list, tabs, details -----

/// The platform's modifier for the app's shortcuts.
#[cfg(target_os = "macos")]
const SECONDARY: &str = "cmd";
#[cfg(not(target_os = "macos"))]
const SECONDARY: &str = "ctrl";

/// The open tabs, in order: their names, and whether each is the active one.
fn tabs(cx: &mut TestAppContext, window: AnyWindowHandle) -> Vec<(String, bool)> {
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window
            .find_all_by_role(Role::Tab)
            .into_iter()
            .map(|tab| (tab.label().unwrap_or_default().to_owned(), tab.selected() == Some(true)))
            .collect()
    })
    .unwrap()
}

/// The place shown: the rail's selected entry.
fn place(cx: &mut TestAppContext, window: AnyWindowHandle) -> Vec<String> {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        ["place-inbox", "place-agents", "place-views"]
            .into_iter()
            .filter(|id| window.find(*id).selected() == Some(true))
            .map(str::to_owned)
            .collect()
    })
    .unwrap()
}

/// Drags the edge between the list and the centre by `by` pixels.
fn drag_list_edge(cx: &mut TestAppContext, window: AnyWindowHandle, by: f32) {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let list = window.find("inbox-panel").bounds();
        // The edge is the gap right of the list.
        let from = point(list.right() + Pixels::from(2.0), list.center().y);
        window.drag(from, point(from.x + Pixels::from(by), from.y), cx);
    })
    .unwrap();
}

/// Lets the window save what changed (it waits a moment, so a drag writes once).
fn let_it_save(cx: &mut TestAppContext) {
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
}

fn ui_state_file(dir: &TempDir) -> PathBuf {
    dir.0.join("state").join("ui.toml")
}

#[gpui_kit::test]
fn the_window_is_frame_h(cx: &mut TestAppContext) {
    let (dir, fake) = (TempDir::new(), Arc::new(Fake::default()));
    let window = open(cx, setup(&dir, &fake, SOURCES));
    wait_until(cx, window, |window, _| window.try_find("inbox-empty").is_some());
    cx.update_window(window, |_, window, _| {
        let regions = [
            ("window", Role::Application, "Gargouille"),
            ("rail", Role::Navigation, "Places"),
            ("place-inbox", Role::Link, "Inbox"),
            ("place-agents", Role::Link, "Agents"),
            ("place-views", Role::Link, "Views"),
            ("place-settings", Role::Link, "Settings"),
            ("inbox-panel", Role::Region, "Inbox"),
            ("center", Role::Main, "Open item"),
            ("tabs", Role::TabList, "Open tabs"),
            ("details-region", Role::Complementary, "Details"),
            ("status", Role::Status, "Status"),
        ];
        for (id, role, label) in regions {
            let element = window.find(id);
            assert_eq!(element.role(), Some(role), "{id}");
            assert_eq!(element.label(), Some(label), "{id}");
        }
        assert_eq!(
            window.find("place-inbox").selected(),
            Some(true),
            "it opens on the inbox"
        );
        assert!(window.try_find("center-none").is_some(), "nothing open yet");
    })
    .unwrap();
}

#[gpui_kit::test]
fn switching_places_moves_nothing(cx: &mut TestAppContext) {
    let (dir, fake) = (TempDir::new(), Arc::new(Fake::default()));
    *fake.entries.lock().unwrap() = vec![entry(1, Reason::ReviewRequested)];
    let window = open(cx, setup(&dir, &fake, SOURCES));
    wait_until(cx, window, |window, _| window.try_find(row_id(1)).is_some());
    cx.update_window(window, |_, window, cx| window.click(row_id(1), cx))
        .unwrap();
    assert_eq!(tabs(cx, window), [("acme/widget!1".to_owned(), true)]);
    wait_until(cx, window, |window, _| window.try_find("item-done").is_some());
    let before = cx
        .update_window(window, |_, window, _| {
            (
                window.find("inbox-panel").bounds(),
                window.find("tabs").bounds(),
                window.find("details-region").bounds(),
            )
        })
        .unwrap();

    for (place_id, panel, empty) in [
        ("place-agents", "agents-panel", "agents-empty"),
        ("place-views", "views-panel", "views-empty"),
    ] {
        cx.update_window(window, |_, window, cx| window.click(place_id, cx))
            .unwrap();
        assert_eq!(place(cx, window), [place_id]);
        assert_eq!(tabs(cx, window), [("acme/widget!1".to_owned(), true)], "the same tabs");
        cx.update_window(window, |_, window, _| {
            assert!(window.try_find(empty).is_some(), "{place_id} says it is empty");
            assert!(window.try_find("inbox-panel").is_none(), "the inbox's list is gone");
            assert_eq!(
                window.find(panel).bounds(),
                before.0,
                "{panel}: the list keeps its place and width"
            );
            assert_eq!(window.find("tabs").bounds(), before.1, "the tab bar does not move");
            assert_eq!(window.find("details-region").bounds(), before.2, "nor the details");
            assert!(window.try_find("item-done").is_some(), "the item stays open");
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn an_item_opens_in_one_tab_and_its_tab_closes(cx: &mut TestAppContext) {
    let (dir, fake) = (TempDir::new(), Arc::new(Fake::default()));
    *fake.entries.lock().unwrap() = vec![entry(1, Reason::ReviewRequested), entry(3, Reason::Mention)];
    let window = open(cx, setup(&dir, &fake, SOURCES));
    wait_until(cx, window, |window, _| {
        window.try_find(row_id(1)).is_some() && window.try_find(row_id(3)).is_some()
    });
    let (one, three) = ("acme/widget!1".to_owned(), "acme/widget!3".to_owned());

    cx.update_window(window, |_, window, cx| window.click(row_id(1), cx))
        .unwrap();
    assert_eq!(tabs(cx, window), [(one.clone(), true)]);
    cx.update_window(window, |_, window, cx| window.click(row_id(3), cx))
        .unwrap();
    assert_eq!(tabs(cx, window), [(one.clone(), false), (three.clone(), true)]);
    cx.update_window(window, |_, window, cx| window.click(row_id(1), cx))
        .unwrap();
    assert_eq!(
        tabs(cx, window),
        [(one.clone(), true), (three.clone(), false)],
        "opened again: its tab, not another"
    );
    cx.update_window(window, |_, window, _| {
        assert_eq!(window.find("tabs-close-0").label(), Some("Close acme/widget!1"));
        let linked = window.find_by_label("Linked");
        assert_eq!(linked.expanded(), Some(true), "the details start with the linked items");
    })
    .unwrap();

    // A click on the active tab's close button: the next one becomes active.
    cx.update_window(window, |_, window, cx| window.click("tabs-close-0", cx))
        .unwrap();
    assert_eq!(tabs(cx, window), [(three.clone(), true)]);
    cx.update_window(window, |_, window, _| {
        assert_eq!(
            window.find(row_id(3)).selected(),
            Some(true),
            "the list follows the tab"
        );
    })
    .unwrap();

    // The keyboard closes the active tab.
    cx.simulate_keystrokes(window, &format!("{SECONDARY}-w"));
    assert_eq!(tabs(cx, window), Vec::<(String, bool)>::new());
    cx.update_window(window, |_, window, _| {
        assert!(window.try_find("center-none").is_some(), "nothing open");
        assert!(window.try_find("tabs").is_some(), "the tab bar stays");
    })
    .unwrap();
    let bound = cx.update(|cx| {
        cx.key_bindings()
            .borrow()
            .bindings_for_action(&CloseTab)
            .next()
            .is_some()
            && cx
                .key_bindings()
                .borrow()
                .bindings_for_action(&NextTab)
                .next()
                .is_some()
    });
    assert!(bound, "closing and moving through tabs have shortcuts");
}

#[gpui_kit::test]
fn the_keyboard_moves_through_places_and_tabs(cx: &mut TestAppContext) {
    let (dir, fake) = (TempDir::new(), Arc::new(Fake::default()));
    *fake.entries.lock().unwrap() = vec![entry(1, Reason::ReviewRequested), entry(3, Reason::Mention)];
    let window = open(cx, setup(&dir, &fake, SOURCES));
    wait_until(cx, window, |window, _| {
        window.try_find(row_id(1)).is_some() && window.try_find(row_id(3)).is_some()
    });

    cx.simulate_keystrokes(window, &format!("{SECONDARY}-2"));
    assert_eq!(place(cx, window), ["place-agents"]);
    cx.simulate_keystrokes(window, &format!("{SECONDARY}-3"));
    assert_eq!(place(cx, window), ["place-views"]);
    cx.simulate_keystrokes(window, &format!("{SECONDARY}-1"));
    assert_eq!(place(cx, window), ["place-inbox"]);

    for number in [1, 3] {
        cx.update_window(window, |_, window, cx| window.click(row_id(number), cx))
            .unwrap();
    }
    let active = |cx: &mut TestAppContext| tabs(cx, window).into_iter().position(|(_, active)| active);
    assert_eq!(active(cx), Some(1));
    cx.simulate_keystrokes(window, "ctrl-tab");
    assert_eq!(active(cx), Some(0), "past the last, the first");
    cx.simulate_keystrokes(window, "ctrl-tab");
    assert_eq!(active(cx), Some(1));
    cx.simulate_keystrokes(window, "ctrl-shift-tab");
    assert_eq!(active(cx), Some(0));
    cx.update_window(window, |_, window, _| {
        assert_eq!(
            window.find(row_id(1)).selected(),
            Some(true),
            "the list follows the tab"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn the_list_width_is_stored_and_read_at_start(cx: &mut TestAppContext) {
    let (dir, fake) = (TempDir::new(), Arc::new(Fake::default()));
    let setup = setup(&dir, &fake, SOURCES);
    let window = open(cx, Arc::clone(&setup));
    wait_until(cx, window, |window, _| window.try_find("inbox-empty").is_some());
    let default = cx.update(|cx| SidePanelWidth::get(cx));

    drag_list_edge(cx, window, 60.0);
    let dragged = cx.update(|cx| SidePanelWidth::get(cx));
    assert!(dragged.0 > default.0, "the drag widened the list: {dragged:?}");
    let_it_save(cx);
    let written = std::fs::read_to_string(ui_state_file(&dir)).expect("ui.toml is written");
    let (version, width) = written.split_once('\n').unwrap();
    assert_eq!(version, "version = 1");
    let width: f32 = width.trim().trim_start_matches("side_panel_width = ").parse().unwrap();
    assert!((width - dragged.0).abs() < 0.01, "{written}");

    // The next start reads it: another window, on a file a previous run left.
    std::fs::write(ui_state_file(&dir), "version = 1\nside_panel_width = 25.0\n").unwrap();
    let next = open(cx, setup);
    wait_until(cx, next, |window, _| window.try_find("inbox-empty").is_some());
    assert_eq!(cx.update(|cx| SidePanelWidth::get(cx)), Rems(25.0));
}

/// Starts on a `ui.toml` saying `text`, which is not read; after a resize, the file is written
/// anew, or left as it is.
fn starts_without_reading(cx: &mut TestAppContext, text: &str, rewritten: bool) {
    let (dir, fake) = (TempDir::new(), Arc::new(Fake::default()));
    std::fs::create_dir_all(dir.0.join("state")).unwrap();
    std::fs::write(ui_state_file(&dir), text).unwrap();
    let window = open(cx, setup(&dir, &fake, SOURCES));
    wait_until(cx, window, |window, _| window.try_find("inbox-empty").is_some());
    assert_eq!(
        cx.update(|cx| SidePanelWidth::get(cx)),
        SidePanelWidth::default().0,
        "{text:?} is not read"
    );

    drag_list_edge(cx, window, 60.0);
    assert_ne!(cx.update(|cx| SidePanelWidth::get(cx)), SidePanelWidth::default().0);
    let_it_save(cx);
    let after = std::fs::read_to_string(ui_state_file(&dir)).unwrap();
    if rewritten {
        assert!(
            after.starts_with("version = 1\nside_panel_width = "),
            "{text:?}: {after}"
        );
    } else {
        assert_eq!(after, text, "a newer Gargouille's file is left as it is");
    }
}

#[gpui_kit::test]
fn a_ui_state_file_without_a_version_is_not_read_and_written_anew(cx: &mut TestAppContext) {
    starts_without_reading(cx, "side_panel_width = 25.0\n", true);
}

#[gpui_kit::test]
fn a_ui_state_file_of_an_older_version_is_not_read_and_written_anew(cx: &mut TestAppContext) {
    // Version 1 is the first: an older one is a version there is none of.
    starts_without_reading(cx, "version = 0\nside_panel_width = 25.0\n", true);
}

#[gpui_kit::test]
fn a_ui_state_file_of_a_newer_gargouille_is_not_read_and_left_alone(cx: &mut TestAppContext) {
    starts_without_reading(cx, "version = 2\nside_panel_width = 25.0\n", false);
}

// ----- the settings window -----

/// Opens the main window on `sources`, then the settings; both windows.
fn open_settings(
    cx: &mut TestAppContext,
    setup: Arc<Setup>,
) -> (AnyWindowHandle, gpui_kit::Entity<Workspace>, AnyWindowHandle) {
    let (main, workspace) = open_workspace(cx, setup);
    let settings = cx.update(|cx| {
        workspace.update(cx, |workspace, cx| workspace.open_settings(cx));
        workspace.read(cx).settings_window().expect("the settings window opens")
    });
    (main, workspace, settings)
}

fn engine_of(cx: &mut TestAppContext, workspace: &gpui_kit::Entity<Workspace>) -> Option<usize> {
    cx.update(|cx| workspace.read(cx).engine().map(|engine| Arc::as_ptr(engine) as usize))
}

#[gpui_kit::test]
fn a_connection_added_in_the_settings_is_saved_its_token_kept_and_the_engine_restarted(cx: &mut TestAppContext) {
    let (dir, fake) = (TempDir::new(), Arc::new(Fake::default()));
    let setup = setup(&dir, &fake, "# Mine.\nversion = 1\n");
    let (sources, vault) = (setup.sources.clone(), Arc::clone(&setup.vault));
    let (_, workspace, window) = open_settings(cx, setup);
    let before = engine_of(cx, &workspace);
    wait_until(cx, window, |window, _| window.try_find("settings-none").is_some());

    cx.update_window(window, |_, window, cx| {
        // The kind proposes its id, `fake`; the address is completed.
        window.click("add-url", cx);
        window.input("example.org", cx);
        window.click("add-token", cx);
        window.input("s3cret", cx);
        window.click("add-connection-button", cx);
    })
    .unwrap();

    wait_until(cx, window, |window, _| {
        window
            .try_find("token-fake")
            .is_some_and(|token| token.value() == Some("Token in the keychain"))
    });
    let written = std::fs::read_to_string(&sources).unwrap();
    assert!(
        written.starts_with("# Mine.\nversion = 1\n"),
        "what was there stays: {written}"
    );
    assert!(written.contains("url = \"https://example.org\""), "{written}");
    assert!(!written.contains("s3cret"), "the token is not in the file");
    let stored = cx.update(|_| futures::executor::block_on(vault.get("fake"))).unwrap();
    assert_eq!(stored.as_deref(), Some("s3cret"));
    cx.run_until_parked();
    assert_ne!(
        engine_of(cx, &workspace),
        before,
        "the main window runs on the new sources"
    );
}

#[gpui_kit::test]
fn a_connection_without_a_token_is_refused(cx: &mut TestAppContext) {
    let (dir, fake) = (TempDir::new(), Arc::new(Fake::default()));
    let setup = setup(&dir, &fake, "version = 1\n");
    let sources = setup.sources.clone();
    let (_, _, window) = open_settings(cx, setup);
    cx.update_window(window, |_, window, cx| {
        window.click("add-url", cx);
        window.input("example.org", cx);
        window.click("add-connection-button", cx);
    })
    .unwrap();
    wait_until(cx, window, |window, _| window.try_find("add-error").is_some());
    cx.update_window(window, |_, window, _| {
        assert_eq!(
            window.find("add-error").value(),
            Some("A token is needed, or choose public data only.")
        );
    })
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(&sources).unwrap(),
        "version = 1\n",
        "nothing written"
    );
}

#[gpui_kit::test]
fn removing_a_connection_removes_its_feeds_and_tokens_once_confirmed(cx: &mut TestAppContext) {
    let (dir, fake) = (TempDir::new(), Arc::new(Fake::default()));
    let setup = setup(&dir, &fake, SOURCES);
    let (sources, vault) = (setup.sources.clone(), Arc::clone(&setup.vault));
    cx.update(|_| futures::executor::block_on(vault.set("fake:write".into(), "w".into())))
        .unwrap();
    let (_, _, window) = open_settings(cx, setup);
    wait_until(cx, window, |window, _| {
        window
            .try_find("token-fake")
            .is_some_and(|token| token.value() == Some("Public data, no token"))
    });

    cx.update_window(window, |_, window, cx| window.click("remove-fake", cx))
        .unwrap();
    wait_until(cx, window, |window, _| window.try_find("ok").is_some());
    assert!(
        std::fs::read_to_string(&sources).unwrap().contains("[[connection]]"),
        "not before confirming"
    );
    cx.update_window(window, |_, window, cx| window.click("ok", cx))
        .unwrap();

    wait_until(cx, window, |window, _| window.try_find("settings-none").is_some());
    let written = std::fs::read_to_string(&sources).unwrap();
    assert!(
        !written.contains("[[connection]]") && !written.contains("[[feed]]"),
        "{written}"
    );
    wait_until(cx, window, |_, _| {
        !futures::executor::block_on(vault.has("fake:write".into())).unwrap()
    });
}

#[gpui_kit::test]
fn settings_open_from_a_failed_start(cx: &mut TestAppContext) {
    let (dir, fake) = (TempDir::new(), Arc::new(Fake::default()));
    let (main, workspace) = open_workspace(cx, setup(&dir, &fake, "[[connection]]\nid = \"x\"\n"));
    cx.update_window(main, |_, window, cx| window.click("engine-failed-settings", cx))
        .unwrap();
    let settings = cx.update(|cx| workspace.read(cx).settings_window());
    let settings = settings.expect("the settings window opens");
    wait_until(cx, settings, |window, _| {
        window.try_find("settings-unreadable").is_some()
    });
}

#[gpui_kit::test]
fn the_settings_shortcut_opens_one_settings_window(cx: &mut TestAppContext) {
    let (dir, fake) = (TempDir::new(), Arc::new(Fake::default()));
    let (main, workspace) = open_workspace(cx, setup(&dir, &fake, SOURCES));
    let windows = cx.update(|cx| cx.windows().len());
    for _ in 0..2 {
        cx.update_window(main, |_, window, cx| {
            window.render_frame(cx);
            window.dispatch_action(Box::new(OpenSettings), cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    assert!(cx.update(|cx| workspace.read(cx).settings_window()).is_some());
    assert_eq!(
        cx.update(|cx| cx.windows().len()),
        windows + 1,
        "the second time brings it forward"
    );
}

#[gpui_kit::test]
fn a_feed_added_in_the_settings_is_saved_with_its_settings(cx: &mut TestAppContext) {
    let (dir, fake) = (TempDir::new(), Arc::new(Fake::default()));
    let setup = setup(&dir, &fake, SOURCES);
    let sources = setup.sources.clone();
    let (_, workspace, window) = open_settings(cx, setup);
    let before = engine_of(cx, &workspace);
    wait_until(cx, window, |window, _| window.try_find("add-feed-fake").is_some());

    cx.update_window(window, |_, window, cx| window.click("add-feed-fake", cx))
        .unwrap();
    wait_until(cx, window, |window, _| window.try_find("feed-name").is_some());
    cx.update_window(window, |_, window, cx| {
        window.click("feed-add", cx);
    })
    .unwrap();
    wait_until(cx, window, |window, _| {
        window
            .try_find("feed-error")
            .and_then(|error| error.value().map(str::to_owned))
            .as_deref()
            == Some("The feed needs a name.")
    });

    cx.update_window(window, |_, window, cx| {
        window.click("feed-name", cx);
        window.input("Team inbox", cx);
        window.click("feed-option-days", cx);
        window.input("7", cx);
        window.click("feed-add", cx);
    })
    .unwrap();
    wait_until(cx, window, |window, _| window.try_find("feed-team-inbox").is_some());
    assert!(
        cx.update_window(window, |_, window, _| window.try_find("feed-name").is_none())
            .unwrap(),
        "the form closes"
    );
    let written = std::fs::read_to_string(&sources).unwrap();
    assert!(written.contains("id = \"team-inbox\""), "{written}");
    assert!(written.contains("name = \"Team inbox\""), "{written}");
    assert!(written.contains("days = 7"), "a number: {written}");
    cx.run_until_parked();
    assert_ne!(engine_of(cx, &workspace), before, "the main window reads the new feed");
}

#[gpui_kit::test]
fn a_feed_removed_in_the_settings_leaves_its_connection(cx: &mut TestAppContext) {
    let (dir, fake) = (TempDir::new(), Arc::new(Fake::default()));
    let setup = setup(&dir, &fake, SOURCES);
    let sources = setup.sources.clone();
    let (_, _, window) = open_settings(cx, setup);
    wait_until(cx, window, |window, _| window.try_find("remove-feed-inbox").is_some());

    cx.update_window(window, |_, window, _| {
        assert_eq!(
            window.find("feed-inbox").label(),
            Some("inbox"),
            "named by its id when it has no name"
        );
    })
    .unwrap();
    cx.update_window(window, |_, window, cx| window.click("remove-feed-inbox", cx))
        .unwrap();
    wait_until(cx, window, |window, _| window.try_find("feed-inbox").is_none());
    let written = std::fs::read_to_string(&sources).unwrap();
    assert!(
        !written.contains("[[feed]]") && written.contains("[[connection]]"),
        "{written}"
    );
}

// ----- review of #182: shortcuts across transitions, saving the width, breadcrumbs -----

/// The settings window, while it is open.
fn settings_window(cx: &mut TestAppContext, workspace: &gpui_kit::Entity<Workspace>) -> Option<AnyWindowHandle> {
    cx.update(|cx| workspace.read(cx).settings_window())
}

/// The window's shortcuts reach the workspace: the places, the tabs (with two open), closing a
/// tab, the settings.
#[track_caller]
fn the_shortcuts_work(cx: &mut TestAppContext, window: AnyWindowHandle, workspace: &gpui_kit::Entity<Workspace>) {
    // A frame first: keys go where the last frame put the focus.
    let _ = place(cx, window);
    cx.simulate_keystrokes(window, &format!("{SECONDARY}-3"));
    assert_eq!(place(cx, window), ["place-views"], "the places' shortcuts");
    cx.simulate_keystrokes(window, &format!("{SECONDARY}-1"));
    assert_eq!(place(cx, window), ["place-inbox"]);

    let open = tabs(cx, window);
    assert!(open.len() >= 2, "two tabs open: {open:?}");
    let active = |cx: &mut TestAppContext| tabs(cx, window).into_iter().position(|(_, active)| active);
    let before = active(cx);
    cx.simulate_keystrokes(window, "ctrl-tab");
    assert_ne!(active(cx), before, "the next tab");
    cx.simulate_keystrokes(window, "ctrl-shift-tab");
    assert_eq!(active(cx), before, "the previous tab");
    cx.simulate_keystrokes(window, &format!("{SECONDARY}-w"));
    assert_eq!(tabs(cx, window).len(), open.len() - 1, "closing the tab");

    assert!(settings_window(cx, workspace).is_none());
    let settings = if cfg!(target_os = "macos") { "cmd-," } else { "ctrl-," };
    cx.simulate_keystrokes(window, settings);
    cx.run_until_parked();
    assert!(settings_window(cx, workspace).is_some(), "the settings' shortcut");
}

/// Opens items 1 and 3 from the inbox, in two tabs: the inbox's list has the focus.
fn open_two(cx: &mut TestAppContext, window: AnyWindowHandle) {
    wait_until(cx, window, |window, _| {
        window.try_find(row_id(1)).is_some() && window.try_find(row_id(3)).is_some()
    });
    for number in [1, 3] {
        cx.update_window(window, |_, window, cx| window.click(row_id(number), cx))
            .unwrap();
    }
    wait_until(cx, window, |window, _| window.try_find("item-done").is_some());
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("inbox-rows").focused(),
            Some(true),
            "the click focused the list"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn the_shortcuts_survive_leaving_the_place_that_had_the_focus(cx: &mut TestAppContext) {
    let (dir, fake) = (TempDir::new(), Arc::new(Fake::default()));
    *fake.entries.lock().unwrap() = vec![entry(1, Reason::ReviewRequested), entry(3, Reason::Mention)];
    let (window, workspace) = open_workspace(cx, setup(&dir, &fake, SOURCES));
    open_two(cx, window);

    // The list goes with its place, and the focus with it.
    cx.simulate_keystrokes(window, &format!("{SECONDARY}-2"));
    assert_eq!(place(cx, window), ["place-agents"]);
    the_shortcuts_work(cx, window, &workspace);
}

#[gpui_kit::test]
fn the_shortcuts_survive_closing_the_tab_that_had_the_focus(cx: &mut TestAppContext) {
    let (dir, fake) = (TempDir::new(), Arc::new(Fake::default()));
    *fake.entries.lock().unwrap() = vec![
        entry(1, Reason::ReviewRequested),
        entry(3, Reason::Mention),
        entry(5, Reason::Mention),
    ];
    let (window, workspace) = open_workspace(cx, setup(&dir, &fake, SOURCES));
    wait_until(cx, window, |window, _| window.try_find(row_id(5)).is_some());
    cx.update_window(window, |_, window, cx| window.click(row_id(5), cx))
        .unwrap();
    open_two(cx, window);

    // Something in the item's tab takes the focus (Tab reaches it), then its tab closes.
    let mut there = false;
    for _ in 0..40 {
        there = cx
            .update_window(window, |_, window, cx| {
                window.render_frame(cx);
                window.find("item-done").focused() == Some(true)
            })
            .unwrap();
        if there {
            break;
        }
        cx.update_window(window, |_, window, cx| window.focus_next(cx)).unwrap();
        cx.run_until_parked();
    }
    assert!(there, "Tab reaches the item's button");
    cx.simulate_keystrokes(window, &format!("{SECONDARY}-w"));
    assert_eq!(tabs(cx, window).len(), 2);
    the_shortcuts_work(cx, window, &workspace);
}

#[gpui_kit::test]
fn the_shortcuts_survive_a_restart(cx: &mut TestAppContext) {
    let (dir, fake) = (TempDir::new(), Arc::new(Fake::default()));
    *fake.entries.lock().unwrap() = vec![entry(1, Reason::ReviewRequested), entry(3, Reason::Mention)];
    let (window, workspace) = open_workspace(cx, setup(&dir, &fake, SOURCES));
    open_two(cx, window);

    // As after the settings changed the files: a new frame, without the list that had the focus.
    let before = engine_of(cx, &workspace);
    cx.update(|cx| workspace.update(cx, Workspace::restart));
    cx.run_until_parked();
    assert_ne!(engine_of(cx, &workspace), before, "restarted");
    open_two_again(cx, window, &workspace);
    the_shortcuts_work(cx, window, &workspace);
}

/// After a restart: items 1 and 3 opened again, through the frame (a click would focus the list).
fn open_two_again(cx: &mut TestAppContext, window: AnyWindowHandle, workspace: &gpui_kit::Entity<Workspace>) {
    wait_until(cx, window, |window, _| {
        window.try_find(row_id(1)).is_some() && window.try_find(row_id(3)).is_some()
    });
    cx.update(|cx| {
        let shell = workspace.read(cx).shell().expect("the engine started").clone();
        shell.update(cx, |shell, cx| {
            shell.open_item(key(1), cx);
            shell.open_item(key(3), cx);
        });
    });
}

/// Sets the side panels' width, as a drag does.
fn set_width(cx: &mut TestAppContext, rems: f32) {
    cx.update(|cx| SidePanelWidth::set(Rems(rems), cx));
    cx.run_until_parked();
}

/// Opens the window on a `ui.toml` saying `text`, if any; waits for the inbox.
fn open_on_ui_state(
    cx: &mut TestAppContext,
    dir: &TempDir,
    text: Option<&str>,
) -> (AnyWindowHandle, gpui_kit::Entity<Workspace>) {
    let fake = Arc::new(Fake::default());
    if let Some(text) = text {
        std::fs::create_dir_all(dir.0.join("state")).unwrap();
        std::fs::write(ui_state_file(dir), text).unwrap();
    }
    let (window, workspace) = open_workspace(cx, setup(dir, &fake, SOURCES));
    wait_until(cx, window, |window, _| window.try_find("inbox-empty").is_some());
    (window, workspace)
}

const SAVED_25: &str = "version = 1\nside_panel_width = 25.0\n";

#[gpui_kit::test]
fn resizing_away_and_back_before_it_saves_writes_nothing(cx: &mut TestAppContext) {
    let dir = TempDir::new();
    let _window = open_on_ui_state(cx, &dir, Some(SAVED_25));
    set_width(cx, 28.0);
    set_width(cx, 25.0);
    let_it_save(cx);
    assert_eq!(std::fs::read_to_string(ui_state_file(&dir)).unwrap(), SAVED_25);
}

#[gpui_kit::test]
fn a_width_that_could_not_be_written_is_written_on_the_next_change(cx: &mut TestAppContext) {
    let dir = TempDir::new();
    let _window = open_on_ui_state(cx, &dir, None);
    // A file where the state directory should be, once it was read: nothing can be written in it.
    std::fs::write(dir.0.join("state"), "").unwrap();
    set_width(cx, 28.0);
    let_it_save(cx);
    assert!(!ui_state_file(&dir).exists());

    std::fs::remove_file(dir.0.join("state")).unwrap();
    // Away and back to the width that was not written: it still is not on disk.
    set_width(cx, 30.0);
    set_width(cx, 28.0);
    let_it_save(cx);
    assert_eq!(
        std::fs::read_to_string(ui_state_file(&dir)).unwrap(),
        "version = 1\nside_panel_width = 28.0\n"
    );
}

#[gpui_kit::test]
fn closing_the_window_before_it_saves_saves(cx: &mut TestAppContext) {
    let dir = TempDir::new();
    let (window, workspace) = open_on_ui_state(cx, &dir, Some(SAVED_25));
    set_width(cx, 28.0);
    cx.update_window(window, |_, window, _| window.remove_window()).unwrap();
    let gone = workspace.downgrade();
    drop(workspace);
    // The window goes once the update is over, and the workspace with it.
    cx.update(|_| ());
    cx.run_until_parked();
    assert!(gone.upgrade().is_none(), "the workspace is gone");
    assert_eq!(
        std::fs::read_to_string(ui_state_file(&dir)).unwrap(),
        "version = 1\nside_panel_width = 28.0\n"
    );
}

#[cfg(unix)]
#[gpui_kit::test]
fn a_ui_state_file_that_cannot_be_read_is_not_overwritten(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = TempDir::new();
    std::fs::create_dir_all(dir.0.join("state")).unwrap();
    std::fs::write(ui_state_file(&dir), SAVED_25).unwrap();
    let file = ui_state_file(&dir);
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&file).is_ok() {
        // Root reads anything: there is nothing to check.
        eprintln!("skipped: the file is readable without permissions");
        return;
    }
    let _window = open_on_ui_state(cx, &dir, None);
    set_width(cx, 28.0);
    let_it_save(cx);
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), SAVED_25, "left as it is");
}

#[gpui_kit::test]
fn a_window_without_a_stored_width_starts_at_the_default(cx: &mut TestAppContext) {
    let first = TempDir::new();
    let _first = open_on_ui_state(cx, &first, Some(SAVED_25));
    assert_eq!(cx.update(|cx| SidePanelWidth::get(cx)), Rems(25.0));
    let second = TempDir::new();
    let _second = open_on_ui_state(cx, &second, None);
    assert_eq!(
        cx.update(|cx| SidePanelWidth::get(cx)),
        SidePanelWidth::default().0,
        "not the other window's"
    );
}

#[gpui_kit::test]
fn a_ticket_says_where_it_lives(cx: &mut TestAppContext) {
    let (dir, fake) = (TempDir::new(), Arc::new(Fake::default()));
    let mut ticket = entry(1, Reason::ReviewRequested);
    ticket.item.key = ItemKey::ticket("fake", "example.com", "PROJ-1");
    ticket.item.item_type = ItemType::Ticket;
    *fake.entries.lock().unwrap() = vec![ticket];
    let window = open(cx, setup(&dir, &fake, SOURCES));
    let row = gpui_kit::ElementId::Name(format!("row-{}", ItemKey::ticket("fake", "example.com", "PROJ-1")).into());
    wait_until(cx, window, |window, _| window.try_find(row.clone()).is_some());
    cx.update_window(window, |_, window, cx| window.click(row.clone(), cx))
        .unwrap();
    wait_until(cx, window, |window, _| window.try_find("head-part-0").is_some());
    cx.update_window(window, |_, window, _| {
        let part = window.find("head-part-0");
        let said = part.value().or(part.label()).unwrap_or_default();
        assert_eq!(said, "example.com", "a ticket has no path: its host");
    })
    .unwrap();
}
