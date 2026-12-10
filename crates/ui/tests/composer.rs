//! The composer, typed into and clicked in a window: Enter sends, Shift+Enter starts a line, Stop
//! stops, an attachment is removed.

use std::cell::Cell;
use std::rc::Rc;

use gargouille_ui::{Composer, ComposerEvent, ComposerState, ComposerStatus, ContextChip, Prompt};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Context, ElementId, Entity, TestAppContext, Window, div};

struct Session {
    composer: Entity<ComposerState>,
    working: bool,
    events: Vec<ComposerEvent>,
    removed: Rc<Cell<bool>>,
}

impl Session {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let composer = cx.new(|cx| ComposerState::new("Ask Claude", window, cx));
        cx.subscribe(&composer, |session, _, event: &ComposerEvent, _| {
            session.events.push(event.clone());
        })
        .detach();
        Self {
            composer,
            working: false,
            events: Vec::new(),
            removed: Rc::default(),
        }
    }
}

impl Render for Session {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let removed = self.removed.clone();
        div().size_full().child(
            Composer::new("composer", &self.composer, "Message to Claude", "Send", "Stop")
                .status(if self.working {
                    ComposerStatus::Working
                } else {
                    ComposerStatus::Ready
                })
                .attachment(
                    ContextChip::new("file", "release.yaml")
                        .on_remove("Remove release.yaml", move |_, _, _| removed.set(true)),
                ),
        )
    }
}

fn open(cx: &mut TestAppContext) -> (Entity<Session>, &mut gpui_kit::VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (session, cx) = cx.add_window_view(Session::new);
    cx.update(|window, cx| {
        let input = session.read(cx).composer.read(cx).input().clone();
        input.update(cx, |input, cx| input.focus(window, cx));
    });
    cx.run_until_parked();
    (session, cx)
}

#[gpui_kit::test]
fn enter_sends_and_shift_enter_starts_a_line(cx: &mut TestAppContext) {
    let (session, cx) = open(cx);
    cx.simulate_input("first line");
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("second");
    cx.run_until_parked();
    cx.read(|cx| {
        assert!(session.read(cx).events.is_empty(), "Shift+Enter sends nothing");
        let text = session.read(cx).composer.read(cx).input().read(cx).value();
        assert_eq!(text.as_ref(), "first line\nsecond");
    });

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.read(|cx| {
        let session = session.read(cx);
        assert_eq!(
            session.events,
            [ComposerEvent::Send(Prompt {
                text: "first line\nsecond".into(),
                items: Vec::new(),
            })]
        );
        assert!(session.composer.read(cx).is_empty(cx), "sent, the field is empty");
    });
}

#[gpui_kit::test]
fn stop_stops_the_running_turn_and_a_chip_is_removed(cx: &mut TestAppContext) {
    let (session, cx) = open(cx);
    session.update(cx, |session, cx| {
        session.working = true;
        cx.notify();
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click((ElementId::from("composer"), "stop"), cx);
        window.click((ElementId::from("file"), "remove"), cx);
    });
    cx.run_until_parked();
    cx.read(|cx| {
        assert_eq!(session.read(cx).events, [ComposerEvent::Stop]);
        assert!(session.read(cx).removed.get(), "the chip's remove button was clicked");
    });
}

/// A story, drawn in a window as the gallery draws it: at the base rem, with its padding.
struct StoryView {
    render: fn(&mut Window, &mut gpui_kit::App) -> gpui_kit::AnyElement,
}

impl Render for StoryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(gargouille_ui::tokens::base_font_size());
        div()
            .size_full()
            .p(gargouille_ui::tokens::Space::Sm)
            .child((self.render)(window, cx))
    }
}

#[gpui_kit::test]
fn the_mention_list_stays_over_a_narrow_composer(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let story = gargouille_ui::stories::stories()
        .into_iter()
        .find(|story| story.name == "composer-mention-narrow")
        .expect("the story");
    let window = cx.add_window(|window, cx| {
        let view = cx.new(|_| StoryView { render: story.render });
        gpui_kit::base::Root::new(view, window, cx)
    });
    let cx = &mut gpui_kit::VisualTestContext::from_window(window.into(), cx);
    for _ in 0..3 {
        cx.update(|window, cx| {
            window.refresh();
            window.render_frame(cx);
        });
        cx.run_until_parked();
    }
    cx.update(|window, _| {
        let composer = window.find("composer-mention-narrow").bounds();
        let list = window
            .find(ElementId::from((
                ElementId::from("composer-mention-narrow"),
                "suggestion-list",
            )))
            .bounds();
        // The popover's surface around the list: gpui-kit's padding (0.75 rem) and its border.
        let around = window.rem_size() * 0.75 + gpui_kit::Pixels::from(1.);
        assert!(
            list.left() - around >= composer.left() && list.right() + around <= composer.right(),
            "the popover around {list:?} stays over the composer {composer:?}"
        );
    });
}
