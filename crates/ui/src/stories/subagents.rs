//! A session's sub-agents above its composer, and the bar of a plan.

#![expect(
    clippy::disallowed_methods,
    reason = "a story's canvas is a fixed size, not part of the interface"
)]

use gargouille_model::agent::{PlanEntry, PlanPriority, PlanStatus};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, rems, size};

use super::Story;
use crate::tokens::{Space, Width};
use crate::{Label, LineStatus, PlanBar, SubagentList, SubagentRow};

pub(super) fn stories() -> Vec<Story> {
    vec![
        Story {
            component: "SubagentList",
            name: "subagent-list",
            size: size(rems(48.), rems(20.)),
            render: list,
        },
        // The pointer on the first row: its cancel button shows, in its place.
        Story {
            component: "SubagentList",
            name: "subagent-list-hover",
            size: size(rems(48.), rems(20.)),
            render: list,
        },
        // The pointer resting on the first row's bar: its todos.
        Story {
            component: "SubagentList",
            name: "subagent-list-plan",
            size: size(rems(48.), rems(20.)),
            render: list,
        },
        Story {
            component: "SubagentList",
            name: "subagent-list-folded",
            size: size(rems(48.), rems(16.)),
            render: folded,
        },
        // As narrow as the side panel: the bars shrink with the texts, which are cut.
        Story {
            component: "SubagentList",
            name: "subagent-list-narrow",
            size: size(rems(24.), rems(20.)),
            render: narrow,
        },
        // At the foot of its window, the pointer resting on a bar: the card opens over it, a long
        // plan from the step it is on.
        Story {
            component: "SubagentList",
            name: "subagent-list-long-plan",
            size: size(rems(48.), rems(36.)),
            render: long_plan,
        },
        // Past eight rows, they scroll.
        Story {
            component: "SubagentList",
            name: "subagent-list-many",
            size: size(rems(48.), rems(30.)),
            render: many,
        },
        Story {
            component: "PlanBar",
            name: "plan-bars",
            size: size(rems(24.), rems(12.)),
            render: plan_bars,
        },
    ]
}

/// `done` steps done, `doing` in progress, `rest` to do.
fn steps(done: usize, doing: usize, rest: usize) -> Vec<PlanStatus> {
    let of = |status, count| std::iter::repeat_n(status, count);
    of(PlanStatus::Completed, done)
        .chain(of(PlanStatus::InProgress, doing))
        .chain(of(PlanStatus::Pending, rest))
        .collect()
}

/// A sub-agent's todos: as many as [`steps`].
fn todos(done: usize, doing: usize, rest: usize) -> Vec<PlanEntry> {
    const TODOS: [&str; 6] = [
        "Read the recorded sessions",
        "Record the background session again",
        "Replace the old fixtures",
        "Run the agent tests",
        "Update the testing docs, with the new recording's steps and where it is kept",
        "Remove what no test reads",
    ];
    steps(done, doing, rest)
        .into_iter()
        .zip(TODOS.into_iter().cycle())
        .map(|(status, content)| PlanEntry {
            content: content.to_owned(),
            priority: PlanPriority::Medium,
            status,
        })
        .collect()
}

/// A sub-agent with `plan` (done, in progress, to do), cancellable while it runs.
fn row(
    id: &'static str,
    title: &'static str,
    (status, status_label): (LineStatus, &'static str),
    activity: &'static str,
    plan: Option<(usize, usize, usize)>,
) -> SubagentRow {
    SubagentRow::new(id, title, status, status_label)
        .activity(activity)
        .on_click(|_, _, _| {})
        .when_some(plan, |row, (done, doing, rest)| {
            row.plan(
                format!("{title}: {done} of {} todos done", done + doing + rest),
                &todos(done, doing, rest),
            )
        })
        .when(status == LineStatus::Running, |row| {
            row.on_cancel(format!("Cancel {title}"), |_, _, _| {})
        })
}

/// Five sub-agents: plans of different lengths, one without a plan, one failed, one done.
fn five() -> SubagentList {
    let running = (LineStatus::Running, "Running");
    SubagentList::new("subagents", "Sub-agents")
        .summary("3 running · 1 failed · 1 done")
        .row(row(
            "sub-fixtures",
            "Update the ACP fixtures",
            running,
            "Running the agent tests",
            Some((3, 1, 2)),
        ))
        .row(row(
            "sub-settings",
            "Review the settings form",
            running,
            "Checking keyboard focus",
            Some((1, 1, 10)),
        ))
        .row(row(
            "sub-links",
            "Check the docs links",
            running,
            "Reading docs/configuration/agents.md",
            None,
        ))
        .row(row(
            "sub-screenshots",
            "Refresh the screenshots",
            (LineStatus::Failed, "Failed"),
            "Failed: no Vulkan driver found",
            Some((1, 1, 1)),
        ))
        .row(row(
            "sub-migrations",
            "Audit the store migrations",
            (LineStatus::Done, "Done"),
            "Done",
            Some((5, 0, 0)),
        ))
}

fn list(_: &mut Window, _: &mut App) -> AnyElement {
    div().size_full().child(five()).into_any_element()
}

fn folded(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .size_full()
        .child(five().max_rows(3, |count| format!("+{count} more").into(), "Show fewer"))
        .into_any_element()
}

fn narrow(_: &mut Window, _: &mut App) -> AnyElement {
    div().size_full().child(five().w(Width::Side.rems())).into_any_element()
}

/// `count` sub-agents, each on the 31st of its 40 todos.
fn busy(count: usize) -> SubagentList {
    (0..count).fold(
        SubagentList::new("subagents", "Sub-agents").summary(format!("{count} running")),
        |list, index| {
            list.row(
                SubagentRow::new(
                    gpui_kit::ElementId::Name(format!("sub-busy-{}", index + 1).into()),
                    format!("Migrate part {} of the settings", index + 1),
                    LineStatus::Running,
                    "Running",
                )
                .activity("Replacing the old fixtures")
                .on_click(|_, _, _| {})
                .plan("30 of 40 todos done", &todos(30, 1, 9)),
            )
        },
    )
}

fn long_plan(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .size_full()
        .flex()
        .flex_col()
        .justify_end()
        .child(busy(3))
        .into_any_element()
}

fn many(_: &mut Window, _: &mut App) -> AnyElement {
    div().size_full().child(busy(12)).into_any_element()
}

/// Bars of 3, 7, 24 and 60 steps, and one whose steps are not in order: past 24, the pieces of
/// steps that say the same join.
fn plan_bars(_: &mut Window, _: &mut App) -> AnyElement {
    let mixed = vec![
        PlanStatus::Completed,
        PlanStatus::Pending,
        PlanStatus::Completed,
        PlanStatus::InProgress,
        PlanStatus::Pending,
    ];
    let bars = [
        ("3 steps", steps(1, 1, 1)),
        ("7 steps", steps(7, 0, 0)),
        ("24 steps", steps(9, 1, 14)),
        ("60 steps", steps(31, 1, 28)),
        ("Out of order", mixed),
    ];
    div()
        .size_full()
        .flex()
        .flex_col()
        .gap(Space::Md)
        .children(bars.into_iter().map(|(name, steps)| {
            div()
                .flex()
                .items_center()
                .gap(Space::Md)
                .child(div().w(Width::RowBrief.rems()).child(Label::secondary(name)))
                .child(
                    div()
                        .w(Width::PlanBar.rems())
                        .child(PlanBar::new(format!("bar-{name}"), name, steps)),
                )
        }))
        .into_any_element()
}
