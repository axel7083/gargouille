//! The window's frame: a side panel's header actions, hidden at rest, are reached from the
//! keyboard and act on Enter.

use gargouille_ui::{Button, ButtonVariant, PanelHeader, SidePanel};
use gpui_kit::assets::IconName;
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Context, TestAppContext, Window, div};

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
}

struct Sessions {
    added: usize,
}

impl Render for Sessions {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            SidePanel::new("sessions", "Sessions")
                .header(
                    PanelHeader::new("sessions-header", "Sessions").action(
                        Button::icon("new-session", IconName::Plus, "New session")
                            .variant(ButtonVariant::Ghost)
                            .on_click(cx.listener(|sessions, _, _, cx| {
                                sessions.added += 1;
                                cx.notify();
                            })),
                    ),
                )
                .child(div().child("No session yet")),
        )
    }
}

#[gpui_kit::test]
fn a_panels_hidden_actions_are_reached_by_tab_and_act_on_enter(cx: &mut TestAppContext) {
    init(cx);
    let (sessions, cx) = cx.add_window_view(|_, _| Sessions { added: 0 });
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.focus_next(cx);
        window.render_frame(cx);
        let action = window.find("new-session");
        assert_eq!(action.focused(), Some(true), "Tab reaches the action at rest");
        assert!(action.visible());
    });
    // gpui-kit's button acts as the key comes up.
    let enter = gpui_kit::Keystroke::parse("enter").expect("a keystroke");
    cx.simulate_event(gpui_kit::KeyDownEvent {
        keystroke: enter.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui_kit::KeyUpEvent { keystroke: enter });
    assert_eq!(cx.read_entity(&sessions, |sessions, _| sessions.added), 1);
}

struct Writing;

impl Render for Writing {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // Away from the window's corner, where the pointer rests: not hovered.
        div().size_full().pt(gargouille_ui::tokens::Space::Xxl).child(
            PanelHeader::new("inbox-header", "Inbox")
                .count(34)
                .status(gargouille_ui::Spinner::new("writing", "Writing briefs · 12 of 34"))
                .action(Button::icon("search", IconName::Search, "Search").variant(ButtonVariant::Ghost)),
        )
    }
}

#[gpui_kit::test]
fn a_panels_status_shows_at_rest_when_its_actions_do_not(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| Writing);
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(
            !window
                .find((gpui_kit::ElementId::from("inbox-header"), "actions"))
                .visible(),
            "the actions are quiet at rest"
        );
        let status = window.find((gpui_kit::ElementId::from("inbox-header"), "status"));
        assert!(status.visible(), "the status shows at rest");
        let count = window.find((gpui_kit::ElementId::from("inbox-header"), "count"));
        assert!(
            status.bounds().left() >= count.bounds().right(),
            "the status comes after the count"
        );
        assert!(window.try_find("writing").is_some(), "the spinner is drawn in it");
    });
}
