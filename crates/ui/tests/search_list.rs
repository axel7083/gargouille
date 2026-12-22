//! A search list in a window: the focus in its field opens its results, the arrows move through
//! them (bringing them into view) and Enter chooses one (a choice that opens something handing
//! it the focus), Escape empties the field then brings the focus back where it was, leaving the
//! list closes them; a failed section's Try again reached by the pointer and the keys; hanging,
//! no lower than the window; a combo box over a list box of its results, each an option even with
//! the same title. Hanging from its field, as the command palette's, or flat under it, as a
//! picker's in a popover.

use std::rc::Rc;

use gargouille_model::{ItemState, ItemType};
use gargouille_ui::{
    Button, Icon, IconName, IconSize, ItemMark, SearchList, SearchListEvent, SearchListLabels, SearchListRow,
    SearchListSection, SearchListState, SourceMark, samples,
};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::TestQueryExt as _;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Context, Entity, FocusHandle, Role, TestAppContext, VisualTestContext, Window, div};

/// What a test's list holds.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Hanging: three commands under a heading, GitHub coming.
    Hanging,
    /// Flat under its field, an action among the results: a picker's.
    Flat,
    /// Hanging: two sections of twelve under headings, four rows tall.
    Many,
    /// Hanging: two sections of twelve, as tall as it lets them be.
    Tall,
    /// Hanging: one result, GitHub failed.
    Failed,
    /// Flat: two results with the same title.
    Twins,
    /// Flat: rows led by an icon, a smaller icon, a source's mark, an item's mark, and an item's
    /// mark beside its icon, wider than an icon.
    Mixed,
    /// Flat: rows with a shortcut at their end.
    Keys,
    /// Flat: the same result twice, its title and detail on one line each, then over several.
    Lines,
}

struct Shell {
    list: Entity<SearchListState>,
    before: FocusHandle,
    /// What a choice opens, when it opens something: the focus handed to it.
    opened: FocusHandle,
    /// Whether a choice opens [`Shell::opened`], as the command palette opens an item.
    opens: bool,
    events: Vec<SearchListEvent>,
    kind: Kind,
    retried: Rc<std::cell::Cell<usize>>,
}

impl Shell {
    fn new(kind: Kind, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let list = cx.new(|cx| SearchListState::new("Type a command or an item", window, cx));
        cx.subscribe_in(&list, window, |shell, list, event: &SearchListEvent, window, cx| {
            shell.events.push(event.clone());
            if shell.opens && matches!(event, SearchListEvent::Confirm(_)) {
                let opened = shell.opened.clone();
                list.update(cx, |list, cx| list.dismiss_to(&opened, window, cx));
            }
            cx.notify();
        })
        .detach();
        Self {
            list,
            before: cx.focus_handle(),
            opened: cx.focus_handle(),
            opens: false,
            events: Vec::new(),
            kind,
            retried: Rc::default(),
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
        let commands = |count: usize, id: &'static str| {
            let titles = ["Go to the inbox", "Go to the agents", "Go to the views"];
            (0..count).fold(SearchListSection::new(id).title("Commands"), |section, at| {
                let title = if count <= 3 {
                    titles[at].to_owned()
                } else {
                    format!("Command {id} {at}")
                };
                section.row(SearchListRow::new(title).icon(IconName::Inbox).detail("A place"))
            })
        };
        let list = match self.kind {
            Kind::Hanging => list.hanging().section(commands(3, "commands")).section(
                SearchListSection::new("github")
                    .title("GitHub")
                    .waiting("Searching GitHub…", 2),
            ),
            Kind::Flat => list.rows([
                SearchListRow::new("podman-desktop/podman-desktop"),
                SearchListRow::new("podman-container-tools/podman"),
                SearchListRow::new("Clone containers/podman").icon(IconName::Download),
            ]),
            Kind::Many => list
                .hanging()
                .max_rows(4)
                .section(commands(12, "first"))
                .section(commands(12, "second")),
            Kind::Tall => list
                .hanging()
                .section(commands(12, "first"))
                .section(commands(12, "second")),
            Kind::Failed => {
                let retried = self.retried.clone();
                list.hanging().section(commands(1, "commands")).section(
                    SearchListSection::new("github").title("GitHub").problem(
                        "GitHub refused the search.",
                        "Try again",
                        move |_, _| retried.set(retried.get() + 1),
                    ),
                )
            }
            Kind::Mixed => list.rows([
                SearchListRow::new("Scratch folder").icon(IconName::Folder),
                SearchListRow::new("podman-desktop/podman-desktop")
                    .media(|_, _| Icon::new(IconName::Github).size(IconSize::Sm))
                    .detail("~/src/podman-desktop"),
                SearchListRow::new("containers/crun").media(|_, _| SourceMark::new("crun", samples::GITHUB)),
                SearchListRow::new("podman auto-update stuck forever")
                    .media(|_, _| ItemMark::new(ItemType::Issue, ItemState::Open, samples::GITHUB)),
                SearchListRow::new("Clone containers/crun").icon(IconName::Download),
                // Wider than the room: it takes more, and pushes its title.
                SearchListRow::new("podman machine init hangs")
                    .media(|_, _| ItemMark::new(ItemType::Issue, ItemState::Open, samples::GITHUB).beside()),
            ]),
            Kind::Keys => list.rows(["Go to the inbox", "Go to the agents"].map(|title| {
                SearchListRow::new(title).shortcut(gpui_kit::Keystroke::parse("ctrl-1").expect("a keystroke"))
            })),
            Kind::Lines => list.rows([
                SearchListRow::new("Bump toml_edit").detail("In the description: 0.25.21 | --- ### Notes"),
                SearchListRow::new("Bump\ntoml_edit").detail("In the description: 0.25.21 |\r\n\n---\n\n### Notes"),
            ]),
            Kind::Twins => list.rows([
                SearchListRow::new("Bump dependencies").detail("podman-desktop#1"),
                SearchListRow::new("Bump dependencies").detail("podman#2"),
            ]),
        };
        div()
            .size_full()
            .child(div().w(gargouille_ui::tokens::Width::Dock.rems()).child(list))
            .child(div().track_focus(&self.before).child(Button::new("before", "Before")))
            .child(div().track_focus(&self.opened).child(Button::new("opened", "Opened")))
    }
}

fn open(kind: Kind, cx: &mut TestAppContext) -> (Entity<Shell>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(kind, window, cx));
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
    let (shell, cx) = open(Kind::Hanging, cx);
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
    let (shell, cx) = open(Kind::Hanging, cx);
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
fn a_choice_that_opens_something_hands_it_the_focus_and_escape_still_brings_it_back(cx: &mut TestAppContext) {
    let (shell, cx) = open(Kind::Hanging, cx);
    shell.update(cx, |shell, _| shell.opens = true);
    focus(&shell, cx);
    cx.simulate_input("go");
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    assert!(!open_now(&shell, cx), "the choice closes the results");
    assert_eq!(results(cx), 0);
    cx.update(|window, cx| {
        let shell = shell.read(cx);
        assert!(
            shell.opened.is_focused(window),
            "the focus is on what the choice opened"
        );
        assert!(!shell.before.is_focused(window), "not back where it was");
        assert!(shell.list.read(cx).query(cx).is_empty(), "the field is emptied");
        assert_eq!(
            shell.events[shell.events.len() - 2..],
            [SearchListEvent::Confirm(1), SearchListEvent::Query("".into())],
            "its owner, who closed it, hears the choice and the field emptied"
        );
        assert!(
            !shell.events.contains(&SearchListEvent::Dismiss),
            "nor Dismiss: the focus did not go back"
        );
    });

    // From where the focus was handed, the keys come in again: Escape brings it back there.
    focus(&shell, cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|window, cx| {
        assert!(
            shell.read(cx).opened.is_focused(window),
            "Escape brings it back where it was"
        );
    });

    // And from where it first was, as before.
    cx.update(|window, cx| {
        let before = shell.read(cx).before.clone();
        window.focus(&before, cx);
    });
    focus(&shell, cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|window, cx| {
        assert!(
            shell.read(cx).before.is_focused(window),
            "Escape still brings the focus back"
        );
        assert_eq!(shell.read(cx).events.last(), Some(&SearchListEvent::Dismiss));
    });
}

#[gpui_kit::test]
fn leaving_the_field_closes_the_results(cx: &mut TestAppContext) {
    let (shell, cx) = open(Kind::Hanging, cx);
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
    let (shell, cx) = open(Kind::Hanging, cx);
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
    let (shell, cx) = open(Kind::Hanging, cx);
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
    let (shell, cx) = open(Kind::Flat, cx);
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
    let (shell, cx) = open(Kind::Hanging, cx);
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

#[gpui_kit::test]
fn the_arrows_bring_what_they_are_on_into_view(cx: &mut TestAppContext) {
    let (shell, cx) = open(Kind::Many, cx);
    focus(&shell, cx);
    // Past the fold, and past the second section's heading.
    for _ in 0..14 {
        cx.simulate_keystrokes("down");
    }
    cx.run_until_parked();
    cx.update(|window, cx| {
        assert_eq!(shell.read(cx).list.read(cx).selected(), Some(14));
        let list = window.find_by_label("Results").bounds();
        let option = window
            .find_all_by_label("Command second 2")
            .into_iter()
            .find(|element| element.role() == Some(Role::ListBoxOption))
            .expect("the option the arrows are on is drawn")
            .bounds();
        assert!(
            option.top() >= list.top() && option.bottom() <= list.bottom(),
            "in view: {option:?} in {list:?}"
        );
    });
}

#[gpui_kit::test]
fn a_failed_section_s_try_again_by_the_pointer_or_the_keys(cx: &mut TestAppContext) {
    let (shell, cx) = open(Kind::Failed, cx);
    focus(&shell, cx);
    let at = cx.update(|window, _| {
        window
            .find_all_by_label("Try again")
            .into_iter()
            .find(|element| element.role() == Some(Role::Button))
            .expect("Try again is drawn")
            .bounds()
            .center()
    });
    cx.simulate_click(at, gpui_kit::Modifiers::default());
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, cx| shell.read(cx).retried.get()),
        1,
        "the click tried again"
    );
    assert!(open_now(&shell, cx), "and the results stay open");
    cx.update(|window, cx| {
        let field = shell.read(cx).list.read(cx).focus_handle(cx);
        assert!(field.is_focused(window), "the keys back in the field");
    });
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, cx| shell.read(cx).retried.get()),
        2,
        "the arrows reach it, Enter tries again"
    );
    cx.update(|_, cx| {
        assert!(
            !shell
                .read(cx)
                .events
                .iter()
                .any(|event| matches!(event, SearchListEvent::Confirm(_))),
            "a Try again is not a result"
        );
    });
}

#[gpui_kit::test]
fn results_with_the_same_title_are_each_an_option(cx: &mut TestAppContext) {
    let (_, cx) = open(Kind::Twins, cx);
    cx.update(|window, _| {
        let twins = window
            .find_all_by_label("Bump dependencies")
            .into_iter()
            .filter(|element| element.role() == Some(Role::ListBoxOption))
            .count();
        assert_eq!(twins, 2);
    });
}

/// A row is as tall as its two lines, whatever its text: a description's line breaks don't draw
/// it over the rows around it.
#[gpui_kit::test]
fn a_text_over_several_lines_keeps_to_its_row(cx: &mut TestAppContext) {
    let (_, cx) = open(Kind::Lines, cx);
    cx.update(|window, _| {
        let rows: Vec<_> = window
            .find_all_by_role(Role::ListBoxOption)
            .iter()
            .map(|row| row.bounds())
            .collect();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].size, rows[0].size, "as tall as the same text on one line");
        assert!(rows[0].bottom() <= rows[1].top(), "one under the other: {rows:?}");
    });
}

#[gpui_kit::test]
fn a_query_set_is_heard_and_escape_empties_the_field_before_it_leaves(cx: &mut TestAppContext) {
    let (shell, cx) = open(Kind::Hanging, cx);
    focus(&shell, cx);
    cx.update(|window, cx| {
        let list = shell.read(cx).list.clone();
        list.update(cx, |list, cx| {
            list.set_query(
                "https://github.com/podman-container-tools/podman/issues/30499",
                window,
                cx,
            );
        });
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(
            shell.read(cx).events.last(),
            Some(&SearchListEvent::Query(
                "https://github.com/podman-container-tools/podman/issues/30499".into()
            )),
            "its owner hears of a query set"
        );
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(open_now(&shell, cx), "the first Escape only empties the field");
    cx.update(|_, cx| {
        assert_eq!(shell.read(cx).events.last(), Some(&SearchListEvent::Query("".into())));
        assert!(shell.read(cx).list.read(cx).query(cx).is_empty());
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!open_now(&shell, cx), "the next leaves");
    cx.update(|window, cx| {
        assert!(shell.read(cx).before.is_focused(window), "the focus back where it was");
        assert_eq!(shell.read(cx).events.last(), Some(&SearchListEvent::Dismiss));
    });
}

#[gpui_kit::test]
#[expect(
    clippy::disallowed_methods,
    reason = "a window of a given size, in pixels as a platform gives it"
)]
fn hanging_its_results_are_no_lower_than_the_window(cx: &mut TestAppContext) {
    let (shell, cx) = open(Kind::Tall, cx);
    // A window lower than ten rows and the count under them.
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(800.), gpui_kit::px(300.)));
    focus(&shell, cx);
    cx.update(|window, _| {
        let bottom = window.viewport_size().height;
        let list = window.find_by_label("Results").bounds();
        // The count is the popup's last line.
        let count = window
            .try_find((gpui_kit::ElementId::from("list"), "popup"))
            .expect("the results are drawn")
            .bounds();
        assert!(list.size.height > gpui_kit::px(0.), "the list still shows: {list:?}");
        assert!(
            count.bottom() <= bottom,
            "the popup, the count at its end, stays in sight: {count:?}, the window {bottom:?}"
        );
    });
    // The arrows still bring a row past the fold into view, inside the window.
    for _ in 0..8 {
        cx.simulate_keystrokes("down");
    }
    cx.run_until_parked();
    cx.update(|window, _| {
        let option = window
            .find_all_by_label("Command first 8")
            .into_iter()
            .find(|element| element.role() == Some(Role::ListBoxOption))
            .expect("the option the arrows are on is drawn")
            .bounds();
        assert!(option.bottom() <= window.viewport_size().height, "in sight: {option:?}");
    });
}

#[gpui_kit::test]
fn titles_line_up_whatever_comes_before_them(cx: &mut TestAppContext) {
    let (shell, cx) = open(Kind::Mixed, cx);
    focus(&shell, cx);
    let (titles, rooms) = cx.update(|window, _| {
        let bounds = |id: &'static str| {
            window
                .find_all(id)
                .iter()
                .map(|found| found.bounds())
                .collect::<Vec<_>>()
        };
        (bounds("title"), bounds("leading"))
    });
    assert_eq!((titles.len(), rooms.len()), (6, 6), "a title and a room per row");
    // Up to an item's mark wide, every title starts at the same place: to the pixel, since at a
    // rem other than the base the layout rounds an item's mark and its margin each on its own.
    let starts: Vec<_> = titles[..5].iter().map(|title| title.left()).collect();
    assert!(
        starts
            .iter()
            .all(|start| (*start - starts[0]).abs() < gpui_kit::Pixels::from(1.)),
        "an icon, smaller marks, an item's mark: the titles start at the same place {starts:?}"
    );
    // Wider, the room grows: what leads the row never runs into its title.
    for (title, room) in titles.iter().zip(&rooms) {
        assert!(room.right() < title.left(), "{room:?} runs into {title:?}");
    }
    assert!(titles[5].left() > starts[0], "the wider mark pushes its title");
}

#[gpui_kit::test]
fn a_rows_shortcut_is_clear_of_where_the_scrollbar_is_caught(cx: &mut TestAppContext) {
    let (shell, cx) = open(Kind::Keys, cx);
    focus(&shell, cx);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let list = window.find((gpui_kit::ElementId::from("list"), "results")).bounds();
        let reach = gargouille_ui::tokens::ScrollbarWidth::Reach
            .rems()
            .to_pixels(window.rem_size());
        for row in 0..2 {
            let row = gpui_kit::ElementId::Name(format!("list-rows-0-{row}").into());
            let keys = window.find((row, "keys")).bounds();
            assert!(
                keys.right() <= list.right() - reach,
                "the shortcut ends {:?} before the list's edge, the scrollbar is caught {reach:?} wide",
                list.right() - keys.right()
            );
        }
    });
}
