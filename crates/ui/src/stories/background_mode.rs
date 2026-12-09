//! Mockups, round 7 (#270): background mode, as chosen. What the desktop draws (its top bar,
//! the tray's menu, a notification) is sketched here in the app's tokens: the system draws them in
//! its own style. Real public items only.
//!
//! The tray icon has a native menu (`DBusMenu`, `NSMenu`: no popover of our own): what needs you,
//! each item with its own submenu (open, done, snooze, open in the browser), the agents, pause,
//! quit. Notifications carry the work and open the item. The first close asks whether to keep
//! running (and says where Gargouille is when the desktop shows no tray); quitting while agents
//! work asks first.

#![expect(
    clippy::disallowed_methods,
    reason = "a story's canvas is a fixed size, not part of the interface"
)]

use gargouille_model::{ItemState, ItemType};
use gpui_kit::component::{ActiveTheme as _, Icon};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, ElementId, FontWeight, Rems, Size, Stateful, Window, div, rems, size};

use super::Story;
use super::fake::column;
use crate::samples;
use crate::theme::ActiveSurfaces as _;
use crate::tokens::{ControlSize, Radius, Space, Typography, TypographyExt as _, Width};
use crate::{Button, ButtonVariant, Checkbox, Dialog, IconName, ItemMark, Label, Separator};

fn desktop() -> Size<Rems> {
    size(rems(1440. / 14.), rems(900. / 14.))
}

pub(super) fn stories() -> Vec<Story> {
    let story = |name, render| Story {
        component: "Mockup",
        name,
        size: desktop(),
        render,
    };
    vec![
        story("background-tray", quiet),
        story("background-close-first", |w, cx| close(0, w, cx)),
        story("background-close-no-tray", |w, cx| close(1, w, cx)),
        story("background-quit-agents", |w, cx| close(2, w, cx)),
    ]
}

fn eid(a: &str, b: &str) -> ElementId {
    ElementId::Name(format!("{a}-{b}").into())
}

/// The desktop: its top bar (the clock, the tray at its end), then the wallpaper.
fn top_bar(id: &'static str, tray: Div) -> Div {
    div()
        .w_full()
        .h(ControlSize::Md.height())
        .flex_shrink_0()
        .flex()
        .items_center()
        .px(Space::Md)
        .bg(gpui_kit::black())
        .text_color(gpui_kit::white())
        .child(
            Label::new("Activities")
                .id(eid(id, "activities"))
                .typography(Typography::Sm)
                .text_color(gpui_kit::white())
                .flex_1(),
        )
        .child(
            Label::new("Wed 9 Dec  10:42")
                .id(eid(id, "clock"))
                .typography(Typography::Sm)
                .text_color(gpui_kit::white())
                .flex_1(),
        )
        .child(div().flex_1().flex().justify_end().gap(Space::Md).child(tray))
}

/// Gargouille's icon in the tray, a dot when something needs you.
fn tray_icon(id: &'static str, open: bool, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .relative()
        .p(Space::Xxs)
        .rounded(Radius::Sm.get(cx))
        .when(open, |icon| icon.bg(theme.muted_foreground))
        .child(Icon::new(IconName::Inbox).text_color(gpui_kit::white()))
        .child(
            div()
                .id(eid(id, "dot"))
                .absolute()
                .top_0()
                .right_0()
                .size(Space::Xs)
                .rounded_full()
                .bg(theme.primary),
        )
}

/// A native menu, as the desktop draws it.
fn menu(id: &'static str, rows: Vec<AnyElement>, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    column()
        .id(id)
        .w(Width::Side)
        .p(Space::Xs)
        .rounded(Radius::Lg.get(cx))
        .bg(theme.popover)
        .border_1()
        .border_color(theme.border)
        .shadow_lg()
        .children(rows)
}

/// A row of a native menu: its text, a submenu's arrow or a shortcut.
fn row(id: &'static str, text: &'static str, end: Option<&'static str>, highlighted: bool, cx: &App) -> AnyElement {
    let theme = cx.theme();
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(Space::Sm)
        .px(Space::Sm)
        .h(ControlSize::Md.height())
        .rounded(Radius::Md.get(cx))
        .when(highlighted, |row| row.bg(theme.accent))
        .child(Label::new(text).id(eid(id, "text")).typography(Typography::Sm).flex_1())
        .children(end.map(|end| Label::secondary(end).id(eid(id, "end")).typography(Typography::Sm)))
        .into_any_element()
}

/// A row with a leading element: an item's mark, an agent's state.
fn rich_row(id: &'static str, lead: AnyElement, text: &'static str, end: &'static str, cx: &App) -> AnyElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(Space::Sm)
        .px(Space::Sm)
        .h(ControlSize::Md.height())
        .rounded(Radius::Md.get(cx))
        .child(lead)
        .child(
            Label::new(text)
                .id(eid(id, "text"))
                .typography(Typography::Sm)
                .flex_1()
                .truncate(),
        )
        .child(Label::secondary(end).id(eid(id, "end")).typography(Typography::Sm))
        .into_any_element()
}

/// A header of a native menu: a line it can't choose.
fn header(id: &'static str, text: &'static str) -> AnyElement {
    div()
        .px(Space::Sm)
        .pt(Space::Xs)
        .pb(Space::Xxs)
        .child(Label::secondary(text).id(id).typography(Typography::Xs))
        .into_any_element()
}

fn rule(id: &'static str) -> AnyElement {
    div()
        .py(Space::Xxs)
        .child(Separator::horizontal().id(id))
        .into_any_element()
}

fn mark(item_type: ItemType) -> AnyElement {
    ItemMark::new(item_type, ItemState::Open, samples::GITHUB).into_any_element()
}

/// A notification, as GNOME draws it: the app, when, the title and body, up to three buttons.
fn notification(
    id: &'static str,
    title: &'static str,
    body: &'static str,
    when: &'static str,
    actions: &[&'static str],
    cx: &App,
) -> Div {
    let theme = cx.theme();
    column()
        .w(Width::Dialog)
        .p(Space::Md)
        .gap(Space::Sm)
        .rounded(Radius::Xl.get(cx))
        .bg(theme.popover)
        .border_1()
        .border_color(theme.border)
        .shadow_lg()
        .child(
            div()
                .flex()
                .items_center()
                .gap(Space::Xs)
                .child(Icon::new(IconName::Inbox).text_color(theme.muted_foreground))
                .child(
                    Label::secondary("Gargouille")
                        .id(eid(id, "app"))
                        .typography(Typography::Xs),
                )
                .child(Label::secondary(when).id(eid(id, "when")).typography(Typography::Xs)),
        )
        .child(Label::new(title).id(eid(id, "title")).font_weight(FontWeight::SEMIBOLD))
        .child(Label::new(body).id(eid(id, "body")).typography(Typography::Sm))
        .child(
            div()
                .flex()
                .gap(Space::Sm)
                .children(actions.iter().enumerate().map(|(index, action)| {
                    Button::new(
                        ElementId::NamedInteger(format!("{id}-action").into(), index as u64),
                        *action,
                    )
                    .size(ControlSize::Sm)
                    .variant(if index == 0 {
                        ButtonVariant::Secondary
                    } else {
                        ButtonVariant::Ghost
                    })
                    .flex_1()
                })),
        )
}

/// The wallpaper under the bar, holding what floats.
fn desktop_with(bar: Div, content: Div, cx: &App) -> AnyElement {
    column()
        .size_full()
        .bg(cx.surfaces().canvas)
        .child(bar)
        .child(div().flex_1().relative().child(content))
        .into_any_element()
}

/// A, the quiet notifier: a plain menu, notifications that open the item.
#[expect(
    clippy::too_many_lines,
    reason = "a mockup is a whole screen of public data, read top to bottom"
)]
fn quiet(_: &mut Window, cx: &mut App) -> AnyElement {
    let bar = top_bar("a", tray_icon("a-tray", true, cx));
    let tray_menu = menu(
        "a-menu",
        vec![
            header("a-h", "3 need you · 2 agents working"),
            row("a-needs", "Needs you", Some("3  ›"), true, cx),
            row("a-agents", "Agents", Some("2  ›"), false, cx),
            rule("a-r1"),
            row("a-pause", "Pause notifications", Some("›"), false, cx),
            row("a-sync", "Sync now", None, false, cx),
            rule("a-r2"),
            row("a-open", "Open Gargouille", None, false, cx),
            row("a-quit", "Quit Gargouille", Some("Ctrl+Q"), false, cx),
        ],
        cx,
    );
    let needs = menu(
        "a-needs-menu",
        vec![
            rich_row(
                "a-n1",
                mark(ItemType::PullRequest),
                "tokio#8870  rt: handle panicking LocalSet…",
                "›",
                cx,
            ),
            rich_row(
                "a-n2",
                mark(ItemType::PullRequest),
                "tokio#8819  Ensure that Waker::clone()…",
                "›",
                cx,
            ),
            rich_row(
                "a-n3",
                mark(ItemType::Issue),
                "tokio#8866  rt: waking a LocalSet task…",
                "›",
                cx,
            ),
            rule("a-nr"),
            row("a-n-all", "Open the inbox", None, false, cx),
        ],
        cx,
    );
    // Each item's own submenu, as B had it.
    let item_menu = menu(
        "a-item-menu",
        vec![
            row("a-i-open", "Open", None, true, cx),
            row("a-i-done", "Mark done", None, false, cx),
            row("a-i-snooze", "Snooze until tomorrow", None, false, cx),
            rule("a-ir"),
            row("a-i-browser", "Open in the browser", None, false, cx),
        ],
        cx,
    );
    let content = div()
        .size_full()
        .child(
            div()
                .absolute()
                .top(Space::Xs)
                .right(Space::Md)
                .flex()
                .items_start()
                .gap(Space::Xs)
                .child(div().pt(Space::Xl).child(item_menu))
                .child(div().pt(Space::Xl).child(needs))
                .child(tray_menu),
        )
        .child(
            div()
                .absolute()
                .bottom(Space::Xl)
                .left(Space::Xxl)
                .flex()
                .flex_col()
                .gap(Space::Md)
                .child(notification(
                    "a-review",
                    "Review requested: tokio-rs/tokio#8870",
                    "rt: handle panicking LocalSet waker in wake_by_val · Darksonn",
                    "now",
                    &["Open", "Snooze 1 h", "Mark done"],
                    cx,
                ))
                .child(notification(
                    "a-agent",
                    "Claude needs you on tokio-rs/tokio#8870",
                    "May I run cargo test -p tokio --test task_local_set?",
                    "2 min",
                    &["Open", "Allow once"],
                    cx,
                ))
                .child(notification(
                    "a-burst",
                    "4 items need you",
                    "tokio-rs/tokio#8819, #8753, #8752 and 1 more",
                    "10 min",
                    &["Open the inbox"],
                    cx,
                )),
        );
    desktop_with(bar, content, cx)
}

/// Closing the window the first time (with a tray, without one); quitting while agents work.
/// What the first close remembers, and where to change it: the same with a tray or without.
fn remember(_: &mut Window, _: &mut App) -> AnyElement {
    column()
        .gap(Space::Xs)
        .child(Checkbox::new("close-remember", "Don't ask again").checked(true))
        .child(
            Label::secondary("Settings › Notifications can change it.")
                .id("close-where")
                .typography(Typography::Sm),
        )
        .into_any_element()
}

fn close(which: usize, window: &mut Window, cx: &mut App) -> AnyElement {
    match which {
        0 => Dialog::new("Keep Gargouille running?")
            .description(
                "Closed, it keeps syncing and tells you when something needs you; your agents keep working. \
                 Its icon stays in the system tray.",
            )
            .body(remember)
            .action("Quit", false, |_, _, _| {})
            .action("Keep running", true, |_, _, _| {})
            .preview(window, cx),
        1 => Dialog::new("Keep Gargouille running?")
            .description(
                "Closed, it keeps syncing and tells you when something needs you. Your desktop shows no \
                 tray icon: open Gargouille from your apps, or quit it from the system's Background Apps.",
            )
            .body(remember)
            .action("Quit", false, |_, _, _| {})
            .action("Keep running", true, |_, _, _| {})
            .preview(window, cx),
        _ => Dialog::new("2 agents are working")
            .description(
                "Quitting stops them: \u{201c}Fix the flaky time test\u{201d} and \u{201c}Review tokio#8870 with \
                 me\u{201d}. They can be resumed later.",
            )
            .action("Quit anyway", false, |_, _, _| {})
            .action("Keep running in the background", true, |_, _, _| {})
            .preview(window, cx),
    }
}
