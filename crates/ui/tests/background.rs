//! A session's background work above its composer: the card folds from the keyboard, each
//! task's Output and, while it runs, Stop are buttons the keyboard reaches.

use gargouille_ui::test_support::press;
use gargouille_ui::{BackgroundTask, BackgroundTasks, LineStatus};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Context, Entity, Role, TestAppContext, VisualTestContext, Window, div};

struct Session {
    stopped: Vec<&'static str>,
    opened: Vec<&'static str>,
    /// The tasks asked to stop, not stopped yet.
    stopping: Vec<&'static str>,
}

impl Render for Session {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let stopping = self.stopping.clone();
        let task = |id: &'static str, name: &'static str, status, cx: &mut Context<Self>| {
            BackgroundTask::new(id, name, status)
                .when(stopping.contains(&id), |task| task.stopping(format!("Stopping {name}")))
                .on_output(
                    format!("Output of {name}"),
                    cx.listener(move |session, _, _, cx| {
                        session.opened.push(id);
                        cx.notify();
                    }),
                )
                .on_stop(
                    format!("Stop {name}"),
                    cx.listener(move |session, _, _, cx| {
                        session.stopped.push(id);
                        cx.notify();
                    }),
                )
        };
        div().size_full().child(
            BackgroundTasks::new("background", "Background")
                .summary("1 running")
                .task(task("tests", "cargo test", LineStatus::Running, cx))
                .task(task("lint", "cargo clippy", LineStatus::Done, cx)),
        )
    }
}

fn session(cx: &mut TestAppContext) -> (Entity<Session>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (session, cx) = cx.add_window_view(|_, _| Session {
        stopped: Vec::new(),
        opened: Vec::new(),
        stopping: Vec::new(),
    });
    cx.update(|window, cx| window.render_frame(cx));
    (session, cx)
}

/// Tab until the button named `label` has the focus; whether it got there.
fn tab_to(cx: &mut VisualTestContext, label: &str) -> bool {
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
                .any(|element| element.focused() == Some(true))
        })
    })
}

fn tasks_shown(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window
            .find_all_by_label("Background")
            .into_iter()
            .any(|element| element.role() == Some(Role::List))
    })
}

#[gpui_kit::test]
fn the_card_is_folded_and_its_header_unfolds_it_from_the_keyboard(cx: &mut TestAppContext) {
    let (_, cx) = session(cx);
    assert!(!tasks_shown(cx), "folded by default");
    assert!(tab_to(cx, "Background"), "the header is a tab stop");
    press(cx, "enter");
    assert!(tasks_shown(cx), "Enter unfolds it");
    press(cx, "space");
    assert!(!tasks_shown(cx), "Space folds it again");
}

#[gpui_kit::test]
fn stop_is_offered_while_a_task_runs_only(cx: &mut TestAppContext) {
    let (_, cx) = session(cx);
    assert!(tab_to(cx, "Background"));
    press(cx, "enter");
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find_by_label("Stop cargo test").is_some(),
            "a running task can be stopped"
        );
        assert!(
            window.try_find_by_label("Stop cargo clippy").is_none(),
            "a finished one cannot"
        );
        assert!(
            window.try_find_by_label("Output of cargo clippy").is_some(),
            "its output stays"
        );
    });
}

#[gpui_kit::test]
fn output_and_stop_are_buttons_the_keyboard_reaches(cx: &mut TestAppContext) {
    let (session, cx) = session(cx);
    assert!(tab_to(cx, "Background"));
    press(cx, "enter");
    assert!(tab_to(cx, "Output of cargo test"), "Tab reaches Output");
    press(cx, "enter");
    assert!(tab_to(cx, "Stop cargo test"), "then Stop");
    press(cx, "enter");
    let (opened, stopped) = cx.read_entity(&session, |session, _| (session.opened.clone(), session.stopped.clone()));
    assert_eq!(opened, ["tests"]);
    assert_eq!(stopped, ["tests"]);
}

#[gpui_kit::test]
fn a_running_tasks_spinner_is_named_after_the_task(cx: &mut TestAppContext) {
    let (_, cx) = session(cx);
    assert!(tab_to(cx, "Background"));
    press(cx, "enter");
    cx.update(|window, cx| {
        window.render_frame(cx);
        let spinner = window
            .find_all_by_label("cargo test")
            .into_iter()
            .any(|element| element.role() == Some(Role::ProgressIndicator));
        assert!(spinner, "the spinner says which task runs, in the app's words");
    });
}

#[gpui_kit::test]
fn a_stop_in_flight_is_a_disabled_button_named_by_the_owner(cx: &mut TestAppContext) {
    let (session, cx) = session(cx);
    assert!(tab_to(cx, "Background"));
    press(cx, "enter");
    cx.update(|_, cx| {
        session.update(cx, |session, cx| {
            session.stopping.push("tests");
            cx.notify();
        });
    });
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find_by_label("Stop cargo test").is_none(),
            "Stop gives way to the owner's words"
        );
        let stopping = window.find_by_label("Stopping cargo test");
        assert_eq!(stopping.role(), Some(Role::Button));
        assert_eq!(stopping.disabled(), Some(true), "a second click does nothing");
        let row = window
            .find_all_by_label("cargo test")
            .into_iter()
            .find(|element| element.role() == Some(Role::ListItem))
            .expect("the task's row");
        assert_eq!(
            row.description(),
            Some("Stopping cargo test"),
            "its row says it is busy stopping"
        );
    });
    let center = cx.update(|window, cx| {
        window.render_frame(cx);
        window.find_by_label("Stopping cargo test").bounds().center()
    });
    cx.simulate_click(center, gpui_kit::Modifiers::none());
    cx.run_until_parked();
    let stopped = cx.read_entity(&session, |session, _| session.stopped.clone());
    assert!(stopped.is_empty(), "a click on it stops nothing twice");
}

#[gpui_kit::test]
fn the_headers_hover_band_sits_in_the_card_as_far_from_each_edge(cx: &mut TestAppContext) {
    let (_, cx) = session(cx);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let card = window.find("background").bounds();
        let band = window
            .find((
                gpui_kit::ElementId::from((gpui_kit::ElementId::from("background"), "strip")),
                "band",
            ))
            .bounds();
        let (left, right, top) = (
            band.left() - card.left(),
            card.right() - band.right(),
            band.top() - card.top(),
        );
        assert_eq!(left, right, "as far from both sides");
        assert_eq!(top, left, "and from the top: {band:?} in {card:?}");
    });
}
