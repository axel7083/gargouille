//! The composer, typed into and clicked in a window: Enter sends, Shift+Enter starts a line, Stop
//! stops, an attachment is removed; a pasted image or dropped files are attached, pasted text is
//! written; the placeholder changes.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gargouille_ui::{
    Attached, AttachmentChip, Composer, ComposerEvent, ComposerState, ComposerStatus, ContextChip, Prompt,
};
use gpui_kit::component::input::Paste;
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    ClipboardItem, Context, ElementId, Entity, ExternalPaths, FileDropEvent, Image, ImageFormat, ImageSource,
    TestAppContext, Window, div,
};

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

/// A composer whose owner attaches whatever is pasted or dropped, each as a removable chip.
struct Attaching {
    composer: Entity<ComposerState>,
    attached: Vec<Attached>,
}

impl Attaching {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let composer = cx.new(|cx| ComposerState::new("Write to the agent", window, cx));
        cx.subscribe(&composer, |owner, _, event: &ComposerEvent, cx| {
            if let ComposerEvent::Attach(attached) = event {
                owner.attached.extend(attached.iter().cloned());
                cx.notify();
            }
        })
        .detach();
        Self {
            composer,
            attached: Vec::new(),
        }
    }
}

impl Render for Attaching {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let chips = self.attached.iter().enumerate().map(|(index, attached)| {
            let chip = match attached {
                Attached::Image(image) => {
                    AttachmentChip::image(("chip", index), "Pasted image", ImageSource::Image(image.clone()))
                        .problem("This agent doesn't take images")
                }
                Attached::File(path) => {
                    AttachmentChip::file(("chip", index), path.display().to_string()).detail("YAML · 2 KB")
                }
            };
            chip.on_remove(
                format!("Remove attachment {index}"),
                cx.listener(move |owner, _, _, cx| {
                    owner.attached.remove(index);
                    cx.notify();
                }),
            )
        });
        div().size_full().child(chips.fold(
            Composer::new("composer", &self.composer, "Message to Claude", "Send", "Stop"),
            Composer::attachment,
        ))
    }
}

fn attaching(cx: &mut TestAppContext) -> (Entity<Attaching>, &mut gpui_kit::VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (owner, cx) = cx.add_window_view(Attaching::new);
    cx.update(|window, cx| {
        let input = owner.read(cx).composer.read(cx).input().clone();
        input.update(cx, |input, cx| input.focus(window, cx));
    });
    cx.run_until_parked();
    (owner, cx)
}

fn png() -> Image {
    Image::from_bytes(
        ImageFormat::Png,
        include_bytes!("../assets/samples/screenshot.png").to_vec(),
    )
}

#[gpui_kit::test]
fn a_pasted_image_is_attached_not_written(cx: &mut TestAppContext) {
    let (owner, cx) = attaching(cx);
    cx.write_to_clipboard(ClipboardItem::new_image(&png()));
    cx.dispatch_action(Paste);
    cx.run_until_parked();
    cx.read(|cx| {
        let owner = owner.read(cx);
        assert_eq!(owner.attached, [Attached::Image(Arc::new(png()))]);
        assert!(owner.composer.read(cx).is_empty(cx), "nothing written");
    });
    cx.update(|window, cx| {
        window.render_frame(cx);
        let painted: Vec<String> = gpui_kit::base::test_support::texts(window)
            .iter()
            .map(|text| text.text().to_owned())
            .collect();
        assert!(
            painted.iter().any(|text| text == "This agent doesn't take images"),
            "what keeps it from being sent is said on it: {painted:?}"
        );
    });
}

#[gpui_kit::test]
fn pasted_text_is_written_and_attaches_nothing(cx: &mut TestAppContext) {
    let (owner, cx) = attaching(cx);
    cx.write_to_clipboard(ClipboardItem::new_string("release notes".into()));
    cx.dispatch_action(Paste);
    cx.run_until_parked();
    cx.read(|cx| {
        let owner = owner.read(cx);
        assert!(owner.attached.is_empty(), "nothing attached");
        assert_eq!(
            owner.composer.read(cx).input().read(cx).value().as_ref(),
            "release notes"
        );
    });
}

#[gpui_kit::test]
fn dropped_files_are_attached_and_a_chip_s_button_removes_one(cx: &mut TestAppContext) {
    let (owner, cx) = attaching(cx);
    let position = cx.update(|window, _| window.find("composer").bounds().center());
    let paths = ExternalPaths(vec![PathBuf::from("release.yaml"), PathBuf::from("notes.md")].into());
    cx.simulate_event(FileDropEvent::Entered { position, paths });
    cx.simulate_event(FileDropEvent::Submit { position });
    cx.run_until_parked();
    cx.read(|cx| {
        assert_eq!(
            owner.read(cx).attached,
            [
                Attached::File(PathBuf::from("release.yaml")),
                Attached::File(PathBuf::from("notes.md"))
            ]
        );
    });
    cx.update(|window, cx| {
        window.render_frame(cx);
        let remove = window.find(ElementId::from((ElementId::from(("chip", 0usize)), "remove")));
        assert_eq!(remove.role(), Some(gpui_kit::Role::Button));
        assert_eq!(remove.label(), Some("Remove attachment 0"));
        window.click(ElementId::from((ElementId::from(("chip", 0usize)), "remove")), cx);
    });
    cx.run_until_parked();
    cx.read(|cx| assert_eq!(owner.read(cx).attached, [Attached::File(PathBuf::from("notes.md"))]));
}

#[gpui_kit::test]
fn the_placeholder_changes_once_the_agent_is_known(cx: &mut TestAppContext) {
    let (owner, cx) = attaching(cx);
    cx.update(|window, cx| {
        let composer = owner.read(cx).composer.clone();
        composer.update(cx, |composer, cx| composer.set_placeholder("Ask Claude", window, cx));
    });
    cx.read(|cx| {
        let input = owner.read(cx).composer.read(cx).input().clone();
        assert_eq!(input.read(cx).presentation().placeholder().as_ref(), "Ask Claude");
    });
}
