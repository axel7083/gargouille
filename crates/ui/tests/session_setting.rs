//! A session's setting whose choices are found by typing, in a window: its button opens them in a
//! popover, the focus in its field; typing is heard, Enter or a click takes one and closes it,
//! Escape empties the field then closes it; the focus back on the button each time.

use std::rc::Rc;

use gargouille_ui::{
    IconName, SearchList, SearchListEvent, SearchListLabels, SearchListRow, SearchListState, SessionSetting,
};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Context, Entity, Role, SharedString, TestAppContext, VisualTestContext, Window, div};

/// The clones the list holds: real public repositories.
const CLONES: [&str; 3] = [
    "podman-desktop/podman-desktop",
    "podman-container-tools/podman",
    "kubernetes-sigs/kind",
];

/// Where a session runs, its choices found by name.
struct Place {
    list: Entity<SearchListState>,
    query: SharedString,
    events: Vec<SearchListEvent>,
}

impl Place {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let list = cx.new(|cx| SearchListState::new("Find a repository", window, cx));
        cx.subscribe(&list, |place, _, event: &SearchListEvent, cx| {
            if let SearchListEvent::Query(query) = event {
                place.query = query.clone();
            }
            place.events.push(event.clone());
            cx.notify();
        })
        .detach();
        Self {
            list,
            query: SharedString::default(),
            events: Vec::new(),
        }
    }
}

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
        let query = self.query.to_lowercase();
        let setting = SessionSetting::new("place", "Where it runs", IconName::Folder, "Scratch folder").search(
            &self.list,
            move |_, _| {
                let scratch = query.is_empty().then(|| {
                    SearchListRow::new("Scratch folder")
                        .checked(true)
                        .label("Scratch folder, current")
                });
                let clones = CLONES
                    .iter()
                    .filter(|name| name.contains(query.as_str()))
                    .map(|name| SearchListRow::new(*name));
                SearchList::new("places", &list, labels()).rows(scratch.into_iter().chain(clones))
            },
        );
        div().size_full().child(setting)
    }
}

fn open(cx: &mut TestAppContext) -> (Entity<Place>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (place, cx) = cx.add_window_view(Place::new);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (place, cx)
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

#[gpui_kit::test]
fn its_button_opens_the_choices_the_focus_in_their_field(cx: &mut TestAppContext) {
    let (place, cx) = open(cx);
    assert!(choices(cx).is_empty(), "closed at first");
    cx.update(|window, _| {
        let button = window.find("place");
        assert_eq!(button.role(), Some(Role::Button));
        assert_eq!(button.label(), Some("Where it runs: Scratch folder"));
    });
    click_button(cx);
    assert_eq!(
        choices(cx),
        [
            "Scratch folder, current",
            "podman-desktop/podman-desktop",
            "podman-container-tools/podman",
            "kubernetes-sigs/kind"
        ]
    );
    assert!(field_focused(&place, cx), "the field has the focus");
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
    cx.update(|_, cx| {
        assert_eq!(place.read(cx).events.last(), Some(&SearchListEvent::Confirm(0)));
    });
    assert!(choices(cx).is_empty(), "closed");
    assert!(button_focused(cx), "the focus back on the button");
}

#[gpui_kit::test]
fn a_click_takes_a_choice_and_closes(cx: &mut TestAppContext) {
    let (place, cx) = open(cx);
    click_button(cx);
    let at = cx.update(|window, _| {
        window
            .find_all_by_label("podman-container-tools/podman")
            .into_iter()
            .find(|element| element.role() == Some(Role::ListBoxOption))
            .expect("the choice")
            .bounds()
            .center()
    });
    cx.simulate_click(at, gpui_kit::Modifiers::none());
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(place.read(cx).events.last(), Some(&SearchListEvent::Confirm(2)));
    });
    assert!(choices(cx).is_empty(), "closed");
}

#[gpui_kit::test]
fn escape_empties_the_field_then_closes(cx: &mut TestAppContext) {
    let (place, cx) = open(cx);
    click_button(cx);
    cx.simulate_input("pod");
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(choices(cx).len(), 4, "still open, the field emptied: all of them");
    assert!(field_focused(&place, cx));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(choices(cx).is_empty(), "closed");
    assert!(button_focused(cx), "the focus back on the button");
    cx.update(|_, cx| assert_eq!(place.read(cx).events.last(), Some(&SearchListEvent::Dismiss)));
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
