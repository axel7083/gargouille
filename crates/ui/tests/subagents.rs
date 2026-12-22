//! A session's sub-agents above its composer: the keyboard reaches each row and its cancel
//! button, each plan's bar says how far it is, and the rows past the most shown fold away.

use std::time::Duration;

use gargouille_model::agent::{PlanEntry, PlanPriority, PlanStatus};
use gargouille_ui::test_support::press;
use gargouille_ui::tokens::{Density, Row, Width, set_density};
use gargouille_ui::{LineStatus, SubagentList, SubagentRow};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Context, Entity, Role, TestAppContext, VisualTestContext, Window, div};

/// The end of the first todo of a plan, longer than its card is wide.
const LONG: &str = ", and everything else there is to do about it before the next one can start";

#[derive(Default)]
struct Session {
    opened: Vec<&'static str>,
    cancelled: Vec<&'static str>,
}

impl Render for Session {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let row = |id: &'static str, status, cx: &mut Context<Self>| {
            SubagentRow::new(id, id, status, "Status")
                .on_click(cx.listener(move |session, _, _, _| session.opened.push(id)))
                .when(status == LineStatus::Running, |row| {
                    row.on_cancel(
                        format!("Cancel {id}"),
                        cx.listener(move |session, _, _, _| session.cancelled.push(id)),
                    )
                })
        };
        let steps = |done: usize, rest: usize| {
            std::iter::repeat_n(PlanStatus::Completed, done)
                .chain(std::iter::repeat_n(PlanStatus::Pending, rest))
                .enumerate()
                .map(|(index, status)| PlanEntry {
                    content: format!(
                        "todo {} of {}{}",
                        index + 1,
                        done + rest,
                        if index == 0 { LONG } else { "" }
                    ),
                    priority: PlanPriority::Medium,
                    status,
                })
                .collect::<Vec<_>>()
        };
        let list = SubagentList::new("subagents", "Sub-agents")
            .row(row("fixtures", LineStatus::Running, cx).plan("fixtures: 2 of 3 todos done", &steps(2, 1)))
            .row(row("links", LineStatus::Running, cx).activity("Reading the guide"))
            .row(row("audit", LineStatus::Done, cx).plan("audit: 10 of 12 todos done", &steps(10, 2)))
            .row(row("empty", LineStatus::Failed, cx).plan("empty: no todos", &steps(0, 0)))
            .max_rows(3, |count| format!("+{count} more").into(), "Show fewer");
        div().size_full().child(list)
    }
}

fn session(cx: &mut TestAppContext) -> (Entity<Session>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (session, cx) = cx.add_window_view(|_, _| Session::default());
    cx.update(|window, cx| window.render_frame(cx));
    (session, cx)
}

/// Whether something named `label` is drawn.
fn shown(cx: &mut VisualTestContext, label: &str) -> bool {
    cx.update(|window, cx| {
        window.render_frame(cx);
        !window.find_all_by_label(label).is_empty()
    })
}

/// Tab until what is named `label` has the focus; whether it got there.
fn tab_to(cx: &mut VisualTestContext, label: &str) -> bool {
    tab_until(cx, label, |_| true)
}

/// Tab past the card's header, named as they are, until the rows have the focus.
fn tab_to_rows(cx: &mut VisualTestContext) -> bool {
    tab_until(cx, "Sub-agents", |role| role == Some(Role::ListBox))
}

/// Tab until what is named `label`, of a role that `is` right, has the focus.
fn tab_until(cx: &mut VisualTestContext, label: &str, is: impl Fn(Option<Role>) -> bool) -> bool {
    (0..8).any(|_| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.focus_next(cx);
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.render_frame(cx);
            window
                .find_all_by_label(label)
                .into_iter()
                .any(|element| element.focused() == Some(true) && is(element.role()))
        })
    })
}

#[gpui_kit::test]
fn the_keyboard_opens_a_row_and_reaches_its_cancel_button(cx: &mut TestAppContext) {
    let (session, cx) = session(cx);
    assert!(tab_to_rows(cx), "the rows are one tab stop");
    press(cx, "down");
    press(cx, "enter");
    assert!(tab_to(cx, "Cancel links"), "Tab goes on to the row's cancel button");
    press(cx, "enter");
    cx.read_entity(&session, |session, _| {
        assert_eq!(session.opened, ["links"], "Enter opened the row, cancelling did not");
        assert_eq!(session.cancelled, ["links"]);
    });
}

#[gpui_kit::test]
fn a_click_opens_a_row_and_one_on_cancel_only_cancels(cx: &mut TestAppContext) {
    let (session, cx) = session(cx);
    for label in ["audit, Status", "Cancel fixtures"] {
        let center = cx.update(|window, cx| {
            window.render_frame(cx);
            window.find_by_label(label).bounds().center()
        });
        cx.simulate_click(center, gpui_kit::Modifiers::none());
        cx.run_until_parked();
    }
    cx.read_entity(&session, |session, _| {
        assert_eq!(session.opened, ["audit"]);
        assert_eq!(session.cancelled, ["fixtures"]);
    });
    assert!(!shown(cx, "Cancel audit"), "what is over can't be cancelled");
}

#[gpui_kit::test]
fn a_plans_bar_is_named_and_the_bars_line_up(cx: &mut TestAppContext) {
    let (_, cx) = session(cx);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let short = window.find_by_label("fixtures: 2 of 3 todos done");
        let long = window.find_by_label("audit: 10 of 12 todos done");
        assert_eq!(short.role(), Some(Role::ProgressIndicator));
        // One count is longer, one row has no cancel button: neither moves its bar.
        assert_eq!(short.bounds().left(), long.bounds().left());
        assert_eq!(short.bounds().right(), long.bounds().right());
    });
}

#[gpui_kit::test]
fn the_card_is_open_and_its_header_folds_it_from_the_keyboard(cx: &mut TestAppContext) {
    let (_, cx) = session(cx);
    assert!(shown(cx, "fixtures, Status"), "open by default");
    assert!(tab_until(cx, "Sub-agents", |role| role == Some(Role::Button)));
    press(cx, "enter");
    assert!(!shown(cx, "fixtures, Status"), "Enter folds it");
    press(cx, "space");
    assert!(shown(cx, "fixtures, Status"), "Space unfolds it");
}

#[gpui_kit::test]
fn a_rows_cancel_button_is_in_its_counts_place(cx: &mut TestAppContext) {
    let (_, cx) = session(cx);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let bar = window.find_by_label("fixtures: 2 of 3 todos done").bounds();
        let row = window.find_by_label("fixtures, Status").bounds();
        let cancel = window.find_by_label("Cancel fixtures").bounds();
        assert!(cancel.left() > bar.right() && cancel.right() < row.right());
        // No more room than a row without one leaves after its bar.
        let other = window.find_by_label("audit: 10 of 12 todos done").bounds();
        assert_eq!(bar.right(), other.right());
    });
}

#[gpui_kit::test]
fn rows_past_the_most_shown_fold_behind_a_button(cx: &mut TestAppContext) {
    let (_, cx) = session(cx);
    assert!(!shown(cx, "empty, Status"), "the fourth row is folded away");
    assert!(tab_to(cx, "+1 more"), "its button is a tab stop");
    press(cx, "enter");
    assert!(shown(cx, "empty, Status"));
    assert!(!shown(cx, "empty: no todos"), "a plan of no todos has no bar");
    assert!(shown(cx, "Show fewer"));
    press(cx, "enter");
    assert!(!shown(cx, "empty, Status"), "and folds back");
}

#[gpui_kit::test]
fn a_row_is_as_high_as_every_lists_rows_of_two_lines(cx: &mut TestAppContext) {
    let (_, cx) = session(cx);
    for density in [Density::Compact, Density::Comfortable] {
        cx.update(|window, cx| {
            set_density(density, cx);
            window.render_frame(cx);
            let height = density.row_height(Row::TwoLines).to_pixels(window.rem_size());
            for row in ["fixtures, Status", "links, Status"] {
                let drawn = window.find_by_label(row).bounds().size.height;
                // Drawn on the window's half pixels.
                assert!(
                    f32::from(drawn - height).abs() < 0.5,
                    "{density:?}: {drawn:?}, not {height:?}"
                );
            }
        });
    }
}

/// Longer than a hover card's delays.
fn wait(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    // The card opens in a frame, its content laid out in the next.
    cx.update(|window, cx| window.render_frame(cx));
}

#[gpui_kit::test]
fn resting_on_a_bar_shows_its_todos_and_a_click_there_opens_nothing(cx: &mut TestAppContext) {
    let (session, cx) = session(cx);
    assert!(!shown(cx, "todo 3 of 3"));
    let bar = cx.update(|window, cx| {
        window.render_frame(cx);
        window.find_by_label("fixtures: 2 of 3 todos done").bounds().center()
    });
    cx.simulate_mouse_move(bar, None, gpui_kit::Modifiers::none());
    wait(cx);
    assert!(shown(cx, "todo 3 of 3"), "every todo of the row is in the card");
    assert!(!shown(cx, "todo 12 of 12"), "and none of another's");
    let todo = cx.update(|window, cx| {
        window.render_frame(cx);
        window.find_by_label("todo 3 of 3").bounds().center()
    });
    cx.simulate_mouse_move(todo, None, gpui_kit::Modifiers::none());
    wait(cx);
    cx.simulate_click(todo, gpui_kit::Modifiers::none());
    cx.run_until_parked();
    assert!(shown(cx, "todo 3 of 3"), "the pointer can reach the card");
    cx.read_entity(&session, |session, _| {
        assert!(session.opened.is_empty(), "a click in the card opens no row");
    });
}

#[gpui_kit::test]
fn the_keys_on_a_row_show_its_todos_and_escape_hides_them(cx: &mut TestAppContext) {
    let (_, cx) = session(cx);
    // A key first: the list then has the focus from the keyboard.
    press(cx, "down");
    assert!(tab_to_rows(cx));
    wait(cx);
    assert!(shown(cx, "todo 3 of 3"), "the keys resting on a row show its todos");
    press(cx, "escape");
    assert!(!shown(cx, "todo 3 of 3"), "Escape hides them");
    wait(cx);
    assert!(!shown(cx, "todo 3 of 3"), "until the keys move");
    press(cx, "end");
    wait(cx);
    assert!(shown(cx, "todo 12 of 12"), "to a row with a plan");
}

#[gpui_kit::test]
fn in_a_narrow_list_the_bar_shrinks_and_a_long_todo_wraps(cx: &mut TestAppContext) {
    let (_, cx) = session(cx);
    let narrow = cx.update(|window, _| {
        let rem = window.rem_size();
        gpui_kit::size(Width::Side.rems().to_pixels(rem), window.viewport_size().height)
    });
    cx.simulate_resize(narrow);
    let bar = cx.update(|window, cx| {
        window.render_frame(cx);
        let bar = window.find_by_label("fixtures: 2 of 3 todos done").bounds();
        assert!(
            bar.size.width < Width::PlanBar.rems().to_pixels(window.rem_size()),
            "the bar gives way with its row, rather than go over its title: {bar:?}"
        );
        bar.center()
    });
    cx.simulate_mouse_move(bar, None, gpui_kit::Modifiers::none());
    wait(cx);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let height = |label: &str| window.find_by_label(label).bounds().size.height;
        assert!(
            height(&format!("todo 1 of 3{LONG}")) > height("todo 2 of 3") * 1.5,
            "a long todo is on several lines"
        );
    });
}

/// A list of twenty sub-agents at the foot of its window, each on step 31 of 40.
struct Crowded;

impl Render for Crowded {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let steps: Vec<_> = (1..=40)
            .map(|step| PlanEntry {
                content: format!("step {step}"),
                priority: PlanPriority::Medium,
                status: match step {
                    ..31 => PlanStatus::Completed,
                    31 => PlanStatus::InProgress,
                    _ => PlanStatus::Pending,
                },
            })
            .collect();
        let list = (1..=20).fold(SubagentList::new("subagents", "Sub-agents"), |list, agent| {
            list.row(
                SubagentRow::new(
                    format!("agent-{agent}"),
                    format!("agent {agent}"),
                    LineStatus::Running,
                    "Running",
                )
                .on_click(|_, _, _| {})
                .plan(format!("plan {agent}"), &steps),
            )
        });
        div().size_full().flex().flex_col().justify_end().child(list)
    }
}

fn crowded(cx: &mut TestAppContext) -> &mut VisualTestContext {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| Crowded);
    cx.update(|window, cx| window.render_frame(cx));
    cx
}

#[gpui_kit::test]
fn many_rows_scroll_and_the_keys_bring_theirs_into_view(cx: &mut TestAppContext) {
    let cx = crowded(cx);
    let (rows, last) = cx.update(|window, cx| {
        window.render_frame(cx);
        let rows = window
            .find_all_by_label("Sub-agents")
            .into_iter()
            .find(|element| element.role() == Some(Role::ListBox))
            .expect("the rows")
            .bounds();
        let height = Density::Compact
            .rows_height(Row::TwoLines, 9)
            .to_pixels(window.rem_size());
        assert!(rows.size.height < height, "eight rows at most: {rows:?}");
        (rows, window.find_by_label("agent 20, Running").bounds())
    });
    assert!(last.top() > rows.bottom(), "the last row is further down");
    assert!(tab_to_rows(cx));
    press(cx, "end");
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let last = window.find_by_label("agent 20, Running").bounds();
        assert!(last.bottom() <= rows.bottom(), "End brings it into view: {last:?}");
    });
}

#[gpui_kit::test]
fn a_long_plans_card_leaves_its_bar_in_sight_and_shows_the_step_it_is_on(cx: &mut TestAppContext) {
    let cx = crowded(cx);
    assert!(tab_to_rows(cx));
    press(cx, "end");
    press(cx, "up");
    wait(cx);
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let bar = window.find_by_label("plan 19").bounds();
        let steps = window
            .find_all_by_label("agent 19")
            .into_iter()
            .find(|element| element.role() == Some(Role::List))
            .expect("the card's plan")
            .bounds();
        assert!(
            steps.bottom() <= bar.top(),
            "over the bar, which has no room under it: {steps:?}, {bar:?}"
        );
        for step in ["step 30", "step 31", "step 32"] {
            let step = window.find_by_label(step).bounds();
            assert!(
                step.top() >= steps.top() && step.bottom() <= steps.bottom(),
                "in sight: {step:?} in {steps:?}"
            );
        }
    });
}
