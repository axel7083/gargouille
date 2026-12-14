//! A session's setting whose choices are found by typing, in a window: its button, which says
//! whether they are open, opens them in a named popover, the focus in its field and the arrows on
//! the current one; typing is heard, Enter or a click takes one and closes it, Escape closes it
//! at once, a click outside too; the focus back on the button, and every choice there again the
//! next time it opens, however it closed. In a low window the popover stays in it.

use std::rc::Rc;

use gargouille_ui::{
    IconName, SearchList, SearchListEvent, SearchListLabels, SearchListRow, SearchListState, SessionSetting,
};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Context, ElementId, Entity, Role, SharedString, TestAppContext, VisualTestContext, Window, div};

/// The clones the list holds: real public repositories.
const CLONES: [&str; 3] = [
    "podman-desktop/podman-desktop",
    "podman-container-tools/podman",
    "kubernetes-sigs/kind",
];

/// Where a session runs, its choices found by name; it runs in `current`.
struct Place {
    list: Entity<SearchListState>,
    query: SharedString,
    current: &'static str,
    /// More clones than a low window holds.
    many: bool,
    events: Vec<SearchListEvent>,
}

impl Place {
    fn new(many: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let list = cx.new(|cx| SearchListState::new("Find a repository", window, cx));
        cx.subscribe(&list, |place, _, event: &SearchListEvent, cx| {
            match event {
                SearchListEvent::Query(query) => place.query = query.clone(),
                // The owner acts on the choice: the session runs there now.
                SearchListEvent::Confirm(at) => place.current = place.names()[*at],
                SearchListEvent::Dismiss => {}
            }
            place.events.push(event.clone());
            cx.notify();
        })
        .detach();
        Self {
            list,
            query: SharedString::default(),
            current: "podman-container-tools/podman",
            many,
            events: Vec::new(),
        }
    }

    /// The choices for what is typed, by name: Scratch folder first.
    fn names(&self) -> Vec<&'static str> {
        let query = self.query.to_lowercase();
        let more: &[&str] = if self.many { &MANY } else { &[] };
        let clones = CLONES.iter().chain(more).copied();
        std::iter::once("Scratch folder")
            .chain(clones)
            .filter(|name| query.is_empty() || name.to_lowercase().contains(query.as_str()))
            .collect()
    }

    /// What the owner last heard, but the field emptied.
    fn last(&self) -> Option<&SearchListEvent> {
        self.events
            .iter()
            .rev()
            .find(|event| !matches!(event, SearchListEvent::Query(_)))
    }
}

/// More clones, for a low window.
const MANY: [&str; 12] = [
    "containers/crun",
    "containers/buildah",
    "containers/skopeo",
    "containers/conmon",
    "containers/netavark",
    "containers/aardvark-dns",
    "containers/common",
    "containers/image",
    "containers/storage",
    "containers/toolbox",
    "containers/qm",
    "containers/composefs",
];

fn labels() -> SearchListLabels {
    SearchListLabels {
        field: "Find a repository".into(),
        results: "Repositories".into(),
        position: Rc::new(|at, count| format!("{at} of {count}").into()),
    }
}

impl Render for Place {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let list = self.list.clone();
        let (names, current) = (self.names(), self.current);
        let value = if current == "Scratch folder" {
            "Scratch folder"
        } else {
            current
        };
        let setting =
            SessionSetting::new("place", "Where it runs", IconName::Folder, value).search(&self.list, move |_, _| {
                let rows = names.iter().map(|name| {
                    let row = SearchListRow::new(*name).checked(*name == current);
                    if *name == current {
                        row.label(format!("{name}, current"))
                    } else {
                        row
                    }
                });
                SearchList::new("places", &list, labels()).rows(rows)
            });
        div().size_full().child(setting)
    }
}

fn open_window(many: bool, cx: &mut TestAppContext) -> (Entity<Place>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (place, cx) = cx.add_window_view(|window, cx| Place::new(many, window, cx));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (place, cx)
}

fn open(cx: &mut TestAppContext) -> (Entity<Place>, &mut VisualTestContext) {
    open_window(false, cx)
}

/// The choices shown.
fn choices(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, _| {
        window
            .find_all_by_role(Role::ListBoxOption)
            .into_iter()
            .filter_map(|option| option.label().map(str::to_owned))
            .collect()
    })
}

/// The choice the arrows are on.
fn on(cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|window, _| {
        window
            .find_all_by_role(Role::ListBoxOption)
            .into_iter()
            .find(|option| option.selected() == Some(true))
            .and_then(|option| option.label().map(str::to_owned))
    })
}

fn click_button(cx: &mut VisualTestContext) {
    let at = cx.update(|window, _| window.find("place").bounds().center());
    cx.simulate_click(at, gpui_kit::Modifiers::none());
    cx.run_until_parked();
}

fn button_focused(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, _| window.find("place").focused() == Some(true))
}

fn field_focused(place: &Entity<Place>, cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| place.read(cx).list.read(cx).focus_handle(cx).is_focused(window))
}

/// Every choice, the current one said so.
const ALL: [&str; 4] = [
    "Scratch folder",
    "podman-desktop/podman-desktop",
    "podman-container-tools/podman, current",
    "kubernetes-sigs/kind",
];

#[gpui_kit::test]
fn its_button_opens_the_choices_the_focus_in_their_field(cx: &mut TestAppContext) {
    let (place, cx) = open(cx);
    assert!(choices(cx).is_empty(), "closed at first");
    cx.update(|window, _| {
        let button = window.find("place");
        assert_eq!(button.role(), Some(Role::Button));
        assert_eq!(button.label(), Some("Where it runs: podman-container-tools/podman"));
        assert_eq!(button.expanded(), Some(false), "it says what it opens is closed");
    });
    click_button(cx);
    assert_eq!(choices(cx), ALL);
    assert!(field_focused(&place, cx), "the field has the focus");
    assert_eq!(on(cx).as_deref(), Some(ALL[2]), "the arrows on the current one");
    cx.update(|window, _| {
        assert_eq!(window.find("place").expanded(), Some(true), "and that it is open");
        let named = window.find_by_label("Where it runs");
        assert_eq!(named.role(), Some(Role::Group), "what is open is named");
    });
}

#[gpui_kit::test]
fn typing_is_heard_and_enter_takes_a_choice_and_closes(cx: &mut TestAppContext) {
    let (place, cx) = open(cx);
    click_button(cx);
    cx.simulate_input("kind");
    cx.run_until_parked();
    assert_eq!(choices(cx), ["kubernetes-sigs/kind"], "the owner filtered them");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(place.read(cx).last(), Some(&SearchListEvent::Confirm(0))));
    assert!(choices(cx).is_empty(), "closed");
    assert!(button_focused(cx), "the focus back on the button");
}

#[gpui_kit::test]
fn it_opens_again_with_every_choice_the_arrows_on_the_new_current_one(cx: &mut TestAppContext) {
    let (_, cx) = open(cx);
    click_button(cx);
    cx.simulate_input("kind");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    click_button(cx);
    assert_eq!(
        choices(cx),
        [
            "Scratch folder",
            "podman-desktop/podman-desktop",
            "podman-container-tools/podman",
            "kubernetes-sigs/kind, current"
        ],
        "nothing typed: every choice again"
    );
    assert_eq!(on(cx).as_deref(), Some("kubernetes-sigs/kind, current"));
}

#[gpui_kit::test]
fn a_click_takes_a_choice_closes_and_the_focus_is_on_the_button(cx: &mut TestAppContext) {
    let (place, cx) = open(cx);
    click_button(cx);
    let at = cx.update(|window, _| {
        window
            .find_all_by_label("podman-desktop/podman-desktop")
            .into_iter()
            .find(|element| element.role() == Some(Role::ListBoxOption))
            .expect("the choice")
            .bounds()
            .center()
    });
    cx.simulate_click(at, gpui_kit::Modifiers::none());
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(place.read(cx).last(), Some(&SearchListEvent::Confirm(1))));
    assert!(choices(cx).is_empty(), "closed");
    assert!(button_focused(cx), "the focus on the button");
}

#[gpui_kit::test]
fn escape_closes_at_once_what_was_typed_gone_with_it(cx: &mut TestAppContext) {
    let (place, cx) = open(cx);
    click_button(cx);
    cx.simulate_input("pod");
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(choices(cx).is_empty(), "closed with one press");
    assert!(button_focused(cx), "the focus back on the button");
    cx.update(|_, cx| {
        assert_eq!(place.read(cx).last(), Some(&SearchListEvent::Dismiss));
        assert_eq!(place.read(cx).query, "", "the owner told the field is empty");
    });
    click_button(cx);
    assert_eq!(choices(cx), ALL, "every choice again");
}

#[gpui_kit::test]
fn escape_closes_it_with_nothing_typed(cx: &mut TestAppContext) {
    let (_, cx) = open(cx);
    click_button(cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(choices(cx).is_empty(), "closed with one press");
    assert!(button_focused(cx));
}

#[gpui_kit::test]
fn a_click_outside_closes_it_and_it_opens_again_with_every_choice(cx: &mut TestAppContext) {
    let (place, cx) = open(cx);
    click_button(cx);
    cx.simulate_input("pod");
    cx.run_until_parked();
    let outside = cx.update(|window, _| {
        let size = window.viewport_size();
        gpui_kit::point(size.width * 0.9, size.height * 0.9)
    });
    cx.simulate_click(outside, gpui_kit::Modifiers::none());
    cx.run_until_parked();
    assert!(choices(cx).is_empty(), "closed");
    cx.update(|_, cx| assert_eq!(place.read(cx).query, "", "the field emptied, the owner told"));
    click_button(cx);
    assert_eq!(choices(cx), ALL, "every choice again");
}

#[gpui_kit::test]
fn the_keyboard_opens_it_from_its_button(cx: &mut TestAppContext) {
    let (place, cx) = open(cx);
    cx.update(|window, cx| window.focus_next(cx));
    cx.run_until_parked();
    assert!(button_focused(cx), "Tab reaches the button");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(choices(cx).len(), 4, "Enter opens the choices");
    assert!(field_focused(&place, cx));
}

#[gpui_kit::test]
#[expect(
    clippy::disallowed_methods,
    reason = "a window of a given size, in pixels as a platform gives it"
)]
fn in_a_low_window_the_popover_stays_in_it(cx: &mut TestAppContext) {
    let (_, cx) = open_window(true, cx);
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(800.), gpui_kit::px(320.)));
    cx.run_until_parked();
    click_button(cx);
    cx.update(|window, _| {
        let height = window.viewport_size().height;
        let popup = window.find((ElementId::from("places"), "popup")).bounds();
        assert!(popup.size.height > gpui_kit::px(0.), "the choices show");
        assert!(popup.bottom() <= height, "its count in sight: {popup:?} in {height:?}");
    });
}

const STARTING: &str = "Can't be changed while the session starts";

/// Two settings of a session: a menu and a search, off for a reason while it starts.
struct Starting {
    list: Entity<SearchListState>,
    starting: bool,
}

impl Render for Starting {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let list = self.list.clone();
        let off = |setting: SessionSetting| {
            if self.starting {
                setting.disabled(STARTING)
            } else {
                setting
            }
        };
        div()
            .size_full()
            .flex()
            .child(
                SessionSetting::new("worktree", "Worktree", IconName::GitBranch, "New worktree")
                    .menu(|_, _| gargouille_ui::Menu::new().item(gargouille_ui::MenuItem::new("Local")))
                    .map(off),
            )
            .child(
                SessionSetting::new("place", "Where it runs", IconName::Folder, "kubernetes-sigs/kind")
                    .search(&self.list, move |_, _| {
                        SearchList::new("places", &list, labels()).rows([SearchListRow::new("Scratch folder")])
                    })
                    .map(off),
            )
    }
}

#[gpui_kit::test]
fn a_disabled_setting_says_why_and_opens_nothing(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (starting, cx) = cx.add_window_view(|window, cx| Starting {
        list: cx.new(|cx| SearchListState::new("Find a repository", window, cx)),
        starting: false,
    });
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let opened = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            !window.find_all_by_role(Role::Menu).is_empty() || !window.find_all_by_role(Role::ListBoxOption).is_empty()
        })
    };
    // The keyboard on the first setting as the session starts: it is turned off under it.
    cx.update(|window, cx| window.focus_next(cx));
    cx.run_until_parked();
    assert_eq!(
        cx.update(|window, _| window.find("worktree").focused()),
        Some(true),
        "Tab reaches it while it is on"
    );
    starting.update(cx, |starting, cx| {
        starting.starting = true;
        cx.notify();
    });
    cx.run_until_parked();
    for key in ["enter", "space"] {
        gargouille_ui::test_support::press(cx, key);
        cx.run_until_parked();
        assert!(!opened(cx), "{key} on it, off, opens nothing");
    }
    for (id, name, value) in [
        ("worktree", "Worktree: New worktree", "New worktree"),
        ("place", "Where it runs: kubernetes-sigs/kind", "kubernetes-sigs/kind"),
    ] {
        cx.update(|window, cx| {
            window.render_frame(cx);
            let button = window.find(id);
            assert_eq!(button.role(), Some(Role::Button));
            assert_eq!(button.label(), Some(name), "named as before");
            assert_eq!(button.disabled(), Some(true), "said disabled");
            // Its tooltip, and so its description: its whole value, then why.
            assert_eq!(
                button.description(),
                Some(format!("{value}\n{STARTING}").as_str()),
                "and why"
            );
        });
        let at = cx.update(|window, _| window.find(id).bounds().center());
        cx.simulate_click(at, gpui_kit::Modifiers::none());
        cx.run_until_parked();
        assert!(!opened(cx), "a click on {id} opens nothing");
    }
    // gpui-kit's disabled button is no tab stop: Tab leaves them (#723 keeps them focusable once
    // gpui-kit can).
    cx.update(|window, cx| window.focus_next(cx));
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_ne!(window.find("place").focused(), Some(true), "Tab passes the next one by");
    });
}
