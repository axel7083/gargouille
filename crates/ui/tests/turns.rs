//! The parts of an agent's turn fold and unfold on a click, keeping their state.

use gargouille_model::agent::{ToolCall, ToolContent, ToolKind, ToolStatus};
use gargouille_ui::{Trace, TraceLine};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Context, ElementId, TestAppContext, Window, div};

struct Turn;

impl Render for Turn {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let call = ToolCall {
            id: "lint".into(),
            title: Some("Ran the lint".into()),
            kind: Some(ToolKind::Execute),
            status: Some(ToolStatus::Failed),
            raw_input: Some(r#"{"command":"lint"}"#.into()),
            content: Some(vec![ToolContent::Text("no such task".into())]),
            ..ToolCall::default()
        };
        div()
            .size_full()
            .child(Trace::new("trace", "Worked for 3s · 1 step").line(TraceLine::tool_call("lint", &call, None)))
    }
}

fn header() -> ElementId {
    (ElementId::from("trace"), "header").into()
}

fn line() -> ElementId {
    (ElementId::from("lint"), "row").into()
}

#[gpui_kit::test]
fn a_finished_turn_folds_and_its_lines_open_on_a_click(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let window = cx.add_window(|_, _| Turn);
    cx.run_until_parked();
    let window = window.into();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find(header()).expanded(), Some(false));
        assert!(window.try_find(line()).is_none(), "a finished turn is folded");

        window.click(header(), cx);
        window.render_frame(cx);
        assert_eq!(window.find(header()).expanded(), Some(true));
        assert_eq!(window.find(line()).expanded(), Some(false), "a line's detail is folded");

        window.click(line(), cx);
        window.render_frame(cx);
        assert_eq!(window.find(line()).expanded(), Some(true));
    })
    .unwrap();
}

struct Reply;

impl Render for Reply {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            gargouille_ui::Message::new("reply", gargouille_ui::Author::Agent, "Claude")
                .body(gargouille_ui::Label::new("Done."))
                .action(gargouille_ui::Button::icon(
                    "copy",
                    gargouille_ui::IconName::Copy,
                    "Copy",
                )),
        )
    }
}

#[gpui_kit::test]
fn a_message_shows_its_actions_to_the_keyboard(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| Reply);
    cx.run_until_parked();
    cx.update(|window, cx| window.focus_next(cx));
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        // Shown while focus is in the message: Tab reaches the action.
        assert_eq!(
            window.find("copy").focused(),
            Some(true),
            "Tab reaches the message's action"
        );
    });
}

/// A turn that runs, then ends.
struct Ending {
    running: bool,
}

impl Render for Ending {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            Trace::new("ending", "Working")
                .running(self.running)
                .line(TraceLine::new(
                    "step",
                    "Read the reader",
                    gargouille_ui::LineStatus::Done,
                )),
        )
    }
}

#[gpui_kit::test]
fn a_turn_that_ends_folds_into_its_summary(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (view, cx) = cx.add_window_view(|_, _| Ending { running: true });
    let step = || ElementId::from((ElementId::from("step"), "row"));
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(step()).is_some(), "running, its lines show");
    });
    view.update(cx, |view, cx| {
        view.running = false;
        cx.notify();
    });
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(step()).is_none(), "ended, it folds");
    });
}

struct Change;

impl Render for Change {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let patch = gargouille_ui::unified_patch("lib.rs", "a\n", "b\n");
        div()
            .size_full()
            .child(gargouille_ui::DiffStat::new("change", "lib.rs", "a\n", "b\n").patch(patch))
    }
}

#[gpui_kit::test]
fn a_change_shows_its_diff_on_a_click(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| Change);
    let row = || ElementId::from((ElementId::from("change"), "row"));
    let diff = || ElementId::from((ElementId::from("change"), "diff"));
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find(row()).expanded(), Some(false));
        assert!(window.try_find(diff()).is_none(), "folded at first");
        window.click(row(), cx);
        window.render_frame(cx);
        assert!(window.try_find(diff()).is_some(), "a click shows the change");
        window.click(row(), cx);
        window.render_frame(cx);
        assert!(window.try_find(diff()).is_none(), "a second click folds it");
    });
}

#[gpui_kit::test]
fn the_keyboard_unfolds_a_turn_and_its_lines(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| Turn);
    cx.run_until_parked();
    // Tab reaches the folded turn's header: Enter unfolds it.
    cx.update(|window, cx| window.focus_next(cx));
    cx.simulate_keystrokes("enter");
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find(header()).expanded(), Some(true), "Enter unfolds the turn");
        assert_eq!(window.find(line()).expanded(), Some(false));
    });
    // Tab reaches its line: Space shows what it gave.
    cx.update(|window, cx| window.focus_next(cx));
    cx.simulate_keystrokes("space");
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find(line()).expanded(),
            Some(true),
            "Space shows the line's detail"
        );
    });
}

struct Chat {
    state: gpui_kit::Entity<gpui_kit::component::message_scroller::MessageScrollerState>,
    loaded: usize,
}

impl Render for Chat {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            gargouille_ui::Conversation::new("chat", &self.state, "Jump to latest", |index, _, _| {
                gargouille_ui::Label::new(format!("Message {index}"))
            })
            .earlier(
                "Load earlier messages",
                cx.listener(|chat, _, _, cx| {
                    chat.loaded += 1;
                    cx.notify();
                }),
            ),
        )
    }
}

fn chat(cx: &mut TestAppContext, rows: usize) -> (gpui_kit::Entity<Chat>, &mut gpui_kit::VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    cx.add_window_view(move |_, cx| Chat {
        state: cx.new(|cx| gpui_kit::component::message_scroller::MessageScrollerState::new(rows, cx)),
        loaded: 0,
    })
}

fn earlier() -> ElementId {
    (ElementId::from("chat"), "earlier").into()
}

#[gpui_kit::test]
fn a_first_page_that_fits_shows_the_button_to_load_earlier_messages(cx: &mut TestAppContext) {
    let (chat, cx) = chat(cx, 2);
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(earlier()).is_some(), "everything fits: the start shows");
        window.click(earlier(), cx);
    });
    assert_eq!(cx.read_entity(&chat, |chat, _| chat.loaded), 1);
}

#[gpui_kit::test]
fn the_button_to_load_earlier_messages_shows_only_at_the_start(cx: &mut TestAppContext) {
    let (chat, cx) = chat(cx, 400);
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(window.try_find(earlier()).is_none(), "at the latest, not at the start");
    });
    let state = cx.read_entity(&chat, |chat, _| chat.state.clone());
    cx.update(|_, cx| state.update(cx, |state, cx| state.scroll_to_item(0, cx)));
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(earlier()).is_some(), "scrolled to the top");
    });
}
