//! The agent's plan above its composer: one line that folds, its steps from the keyboard, on the
//! same columns as the sub-agents' and the background work's cards.

use gargouille_model::agent::{PlanEntry, PlanPriority, PlanStatus};
use gargouille_ui::test_support::press;
use gargouille_ui::tokens::Width;
use gargouille_ui::{BackgroundTask, BackgroundTasks, LineStatus, PlanCard, SubagentList, SubagentRow};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Context, Entity, Role, TestAppContext, VisualTestContext, Window, div};

/// A session with a plan of `total` steps, `done` of them done, and a sub-agent.
struct Session {
    done: usize,
    total: usize,
    /// The end of each step's text.
    more: &'static str,
}

impl Render for Session {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let steps: Vec<_> = (0..self.total)
            .map(|step| PlanEntry {
                content: format!("step {}{}", step + 1, self.more),
                priority: PlanPriority::Medium,
                status: match step.cmp(&self.done) {
                    std::cmp::Ordering::Less => PlanStatus::Completed,
                    std::cmp::Ordering::Equal => PlanStatus::InProgress,
                    std::cmp::Ordering::Greater => PlanStatus::Pending,
                },
            })
            .collect();
        div()
            .size_full()
            .child(
                PlanCard::new("plan", "Plan", "the plan's progress")
                    .entries(&steps)
                    .done("every step done"),
            )
            .child(
                SubagentList::new("subagents", "Sub-agents").row(
                    SubagentRow::new("fixtures", "fixtures", LineStatus::Running, "Running")
                        .on_click(|_, _, _| {})
                        .on_cancel("Cancel fixtures", |_, _, _| {})
                        .plan("the sub-agent's progress", &steps),
                ),
            )
            .child(
                BackgroundTasks::new("background", "Background")
                    .open(true)
                    .task(BackgroundTask::new("tests", "cargo test", LineStatus::Running).detail("2m")),
            )
    }
}

fn session(done: usize, total: usize, cx: &mut TestAppContext) -> (Entity<Session>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (session, cx) = cx.add_window_view(|_, _| Session { done, total, more: "" });
    cx.update(|window, cx| window.render_frame(cx));
    (session, cx)
}

/// Whether a step of the plan named `label` is drawn.
fn step(cx: &mut VisualTestContext, label: &str) -> bool {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window
            .find_all_by_label(label)
            .into_iter()
            .any(|element| element.role() == Some(Role::ListItem))
    })
}

fn shown(cx: &mut VisualTestContext, label: &str) -> bool {
    cx.update(|window, cx| {
        window.render_frame(cx);
        !window.find_all_by_label(label).is_empty()
    })
}

#[gpui_kit::test]
fn the_plan_is_folded_and_its_header_unfolds_it_from_the_keyboard(cx: &mut TestAppContext) {
    let (_, cx) = session(3, 6, cx);
    assert!(shown(cx, "the plan's progress"), "folded, its bar shows");
    assert!(!step(cx, "step 1"));
    cx.update(|window, cx| window.focus_next(cx));
    press(cx, "enter");
    assert!(step(cx, "step 1") && step(cx, "step 6"), "Enter unfolds its steps");
    press(cx, "space");
    assert!(!step(cx, "step 1"), "Space folds them");
}

#[gpui_kit::test]
fn the_bars_of_the_plan_and_of_the_sub_agents_line_up(cx: &mut TestAppContext) {
    // Counts of different lengths too.
    for (done, total) in [(3, 6), (10, 12)] {
        let (_, cx) = session(done, total, cx);
        cx.update(|window, cx| {
            window.render_frame(cx);
            let plan = window.find_by_label("the plan's progress").bounds();
            let subagent = window.find_by_label("the sub-agent's progress").bounds();
            assert_eq!(plan.left(), subagent.left());
            assert_eq!(plan.right(), subagent.right());
        });
    }
}

#[gpui_kit::test]
fn on_a_narrow_card_the_bars_are_half_as_wide_whatever_the_step(cx: &mut TestAppContext) {
    let (session, cx) = session(3, 6, cx);
    let narrow = cx.update(|window, _| {
        let rem = window.rem_size();
        gpui_kit::size(
            Width::Reading.rems().to_pixels(rem) * 0.6,
            window.viewport_size().height,
        )
    });
    let width = |cx: &mut gpui_kit::VisualTestContext| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.find_by_label("the plan's progress").bounds().size.width / window.rem_size()
        })
    };
    let wide = width(cx);
    assert!((wide - Width::PlanBar.rems().0).abs() < 0.05, "{wide}");
    cx.simulate_resize(narrow);
    session.update(cx, |session, cx| {
        session.more = ", and everything else there is to do about it before the next one can start, \
                        with what it needs, where it is kept and who has to know about it";
        cx.notify();
    });
    // Drawn once at its new width, it is measured; its bars then follow.
    width(cx);
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        let whole = Width::PlanBarNarrow.rems().to_pixels(window.rem_size());
        let plan = window.find_by_label("the plan's progress").bounds();
        assert!(
            f32::from(plan.size.width - whole).abs() < 0.5,
            "{plan:?}, not {whole:?}"
        );
        let subagent = window.find_by_label("the sub-agent's progress").bounds();
        assert_eq!(plan.left(), subagent.left());
        assert_eq!(plan.right(), subagent.right(), "its count keeps its place");
    });
}

#[gpui_kit::test]
fn once_every_step_is_done_the_line_says_so(cx: &mut TestAppContext) {
    let (session, cx) = session(6, 6, cx);
    assert!(!shown(cx, "the plan's progress"), "no bar any more");
    assert!(shown(cx, "Plan"), "the card stays, for its owner to remove");
    session.update(cx, |session, cx| {
        session.total = 0;
        cx.notify();
    });
    assert!(!shown(cx, "Plan"), "a plan of no steps draws nothing");
}

#[gpui_kit::test]
fn a_long_plan_opens_on_the_step_it_is_on(cx: &mut TestAppContext) {
    let (_, cx) = session(30, 40, cx);
    cx.update(|window, cx| window.focus_next(cx));
    press(cx, "enter");
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let steps = window
            .find_all_by_label("Plan")
            .into_iter()
            .find(|element| element.role() == Some(Role::List))
            .expect("the steps")
            .bounds();
        let current = window.find_by_label("step 31").bounds();
        assert!(
            current.top() >= steps.top() && current.bottom() <= steps.bottom(),
            "in sight: {current:?} in {steps:?}"
        );
        assert!(steps.size.height < window.viewport_size().height * 0.5, "{steps:?}");
    });
}
