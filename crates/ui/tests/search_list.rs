//! A search list in a window: the focus in its field opens its results, the arrows move through
//! them and Enter chooses one, Escape brings the focus back where it was, leaving the field closes
//! them; a combo box over a list box of its results. Hanging from its field, as the command
//! palette's, or flat under it, as a picker's in a popover.

use std::rc::Rc;

use gargouille_ui::{
    Button, IconName, SearchList, SearchListEvent, SearchListLabels, SearchListRow, SearchListSection, SearchListState,
};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::TestQueryExt as _;
use gpui_kit::{Context, Entity, FocusHandle, Role, TestAppContext, VisualTestContext, Window, div};

struct Shell {
    list: Entity<SearchListState>,
    before: FocusHandle,
    events: Vec<SearchListEvent>,
    hanging: bool,
}

impl Shell {
    fn new(hanging: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let list = cx.new(|cx| SearchListState::new("Type a command or an item", window, cx));
        cx.subscribe(&list, |shell, _, event: &SearchListEvent, cx| {
            shell.events.push(event.clone());
            cx.notify();
        })
        .detach();
        Self {
            list,
            before: cx.focus_handle(),
            events: Vec::new(),
            hanging,
        }
    }
}

fn labels() -> SearchListLabels {
    SearchListLabels {
        field: "Search commands and items".into(),
        results: "Results".into(),
        position: Rc::new(|at, count| format!("{at} of {count}").into()),
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let list = SearchList::new("list", &self.list, labels()).status("3 results");
        let list = if self.hanging {
            // Sections under headings, one still coming.
            list.hanging()
                .section(
                    ["Go to the inbox", "Go to the agents", "Go to the views"]
                        .into_iter()
                        .fold(
                            SearchListSection::new("commands").title("Commands"),
                            |section, title| {
                                section.row(SearchListRow::new(title).icon(IconName::Inbox).detail("A place"))
                            },
                        ),
                )
                .section(
                    SearchListSection::new("github")
                        .title("GitHub")
                        .waiting("Searching GitHub…", 2),
                )
        } else {
            // Flat, an action among the results: a picker's.
            list.rows([
                SearchListRow::new("podman-desktop/podman-desktop"),
                SearchListRow::new("podman-container-tools/podman"),
                SearchListRow::new("Clone containers/podman").icon(IconName::Download),
            ])
        };
        div()
            .size_full()
            .child(div().w(gargouille_ui::tokens::Width::Dock.rems()).child(list))
            .child(div().track_focus(&self.before).child(Button::new("before", "Before")))
    }
}

fn open(hanging: bool, cx: &mut TestAppContext) -> (Entity<Shell>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(hanging, window, cx));
    cx.update(|window, cx| {
        // In front, as the platform puts a window just opened: focus changes are told.
        window.activate_window();
        let before = shell.read(cx).before.clone();
        window.focus(&before, cx);
    });
    cx.run_until_parked();
    (shell, cx)
}

fn focus(shell: &Entity<Shell>, cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        let list = shell.read(cx).list.clone();
        list.update(cx, |list, cx| list.focus(window, cx));
    });
    cx.run_until_parked();
}

fn open_now(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> bool {
    cx.update(|_, cx| shell.read(cx).list.read(cx).is_open())
}

fn results(cx: &mut VisualTestContext) -> usize {
    cx.update(|window, _| window.find_all_by_role(Role::ListBoxOption).len())
}

#[gpui_kit::test]
fn the_focus_in_the_field_opens_it_and_escape_brings_the_focus_back(cx: &mut TestAppContext) {
    let (shell, cx) = open(true, cx);
    assert_eq!(results(cx), 0, "hanging, its results wait for the focus");
    focus(&shell, cx);
    assert!(open_now(&shell, cx), "the results open");
    assert_eq!(results(cx), 3);
    cx.update(|window, cx| {
        let field = shell.read(cx).list.read(cx).focus_handle(cx);
        assert!(field.is_focused(window), "the field has the focus");
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!open_now(&shell, cx), "Escape closes them");
    assert_eq!(results(cx), 0);
    cx.update(|window, cx| {
        assert!(
            shell.read(cx).before.is_focused(window),
            "the focus is back where it was"
        );
        assert!(shell.read(cx).events.contains(&SearchListEvent::Dismiss));
    });
}

#[gpui_kit::test]
fn typing_is_heard_the_arrows_move_and_enter_chooses(cx: &mut TestAppContext) {
    let (shell, cx) = open(true, cx);
    focus(&shell, cx);
    cx.simulate_input("go");
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(
            shell.read(cx).events.contains(&SearchListEvent::Query("go".into())),
            "{:?}",
            shell.read(cx).events
        );
    });
    cx.simulate_keystrokes("down down down down up enter");
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(
            shell.read(cx).events.last(),
            Some(&SearchListEvent::Confirm(1)),
            "down stops at the last result, up goes back one"
        );
    });
}

#[gpui_kit::test]
fn leaving_the_field_closes_the_results(cx: &mut TestAppContext) {
    let (shell, cx) = open(true, cx);
    focus(&shell, cx);
    cx.update(|window, cx| {
        let before = shell.read(cx).before.clone();
        window.focus(&before, cx);
    });
    cx.run_until_parked();
    assert!(!open_now(&shell, cx), "closed as the focus leaves");
    assert_eq!(results(cx), 0);
}

#[gpui_kit::test]
fn a_click_on_a_result_chooses_it(cx: &mut TestAppContext) {
    let (shell, cx) = open(true, cx);
    focus(&shell, cx);
    let at = cx.update(|window, _| {
        window
            .find_all_by_label("Go to the views")
            .into_iter()
            .find(|element| element.role() == Some(Role::ListBoxOption))
            .expect("the third result is drawn")
            .bounds()
            .center()
    });
    cx.simulate_click(at, gpui_kit::Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(shell.read(cx).events.last(), Some(&SearchListEvent::Confirm(2)));
    });
}

#[gpui_kit::test]
fn a_combo_box_over_a_list_box_of_its_results(cx: &mut TestAppContext) {
    let (shell, cx) = open(true, cx);
    focus(&shell, cx);
    cx.update(|window, _| {
        let field = window
            .find_all_by_label("Search commands and items")
            .into_iter()
            .find(|element| element.role() == Some(Role::ComboBox));
        assert!(field.is_some(), "the field is a combo box");
        assert_eq!(
            window.find_by_label("Results").role(),
            Some(Role::ListBox),
            "its results are a list box"
        );
    });
    assert_eq!(results(cx), 3, "the results, not the headings nor the outlines");
}

#[gpui_kit::test]
fn flat_under_its_field_its_results_show_and_an_action_is_one_of_them(cx: &mut TestAppContext) {
    let (shell, cx) = open(false, cx);
    assert_eq!(results(cx), 3, "a picker's results show before the field has the focus");
    focus(&shell, cx);
    cx.simulate_keystrokes("down down enter");
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(
            shell.read(cx).events.last(),
            Some(&SearchListEvent::Confirm(2)),
            "the action, chosen as any result"
        );
    });
}

#[gpui_kit::test]
fn closed_the_arrows_open_it_again(cx: &mut TestAppContext) {
    let (shell, cx) = open(true, cx);
    focus(&shell, cx);
    cx.update(|_, cx| {
        let list = shell.read(cx).list.clone();
        list.update(cx, |list, cx| list.set_open(false, cx));
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(
            !shell
                .read(cx)
                .events
                .iter()
                .any(|event| matches!(event, SearchListEvent::Confirm(_))),
            "Enter chooses nothing it does not show"
        );
    });
    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    assert!(open_now(&shell, cx), "an arrow opens them");
}
