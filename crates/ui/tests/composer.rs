//! The composer, typed into and clicked in a window: Enter sends, Shift+Enter starts a line, Stop
//! stops, an attachment is removed; a pasted image or dropped files are attached, pasted text is
//! written; the placeholder changes.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gargouille_ui::{
    Attached, AttachmentChip, ChipFoldLabels, Composer, ComposerChip, ComposerEvent, ComposerState, ComposerStatus,
    Prompt,
};
use gpui_kit::component::input::Paste;
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    ClipboardEntry, ClipboardItem, ClipboardString, Context, ElementId, Entity, ExternalPaths, FileDropEvent, Image,
    ImageFormat, ImageSource, TestAppContext, Window, div,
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
                .attachments(
                    labels(),
                    [AttachmentChip::file("file", "release.yaml")
                        .on_remove("Remove release.yaml", move |_, _, _| removed.set(true))],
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

    key(cx, "enter");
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
    /// Whether it takes attachments at all.
    takes: bool,
    /// Whether the agent can be written to.
    unavailable: bool,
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
            takes: true,
            unavailable: false,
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
        let composer = Composer::new("composer", &self.composer, "Message to Claude", "Send", "Stop")
            .takes_attachments(self.takes)
            .status(if self.unavailable {
                ComposerStatus::Unavailable {
                    reason: "Claude isn't signed in".into(),
                    action: None,
                }
            } else {
                ComposerStatus::Ready
            });
        div().size_full().child(composer.attachments(labels(), chips))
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
    drop_files(cx, &["release.yaml", "notes.md"]);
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

/// Drops `paths` in the middle of the composer.
fn drop_files(cx: &mut gpui_kit::VisualTestContext, paths: &[&str]) {
    let position = cx.update(|window, _| window.find("composer").bounds().center());
    let paths = ExternalPaths(paths.iter().map(PathBuf::from).collect());
    cx.simulate_event(FileDropEvent::Entered { position, paths });
    cx.simulate_event(FileDropEvent::Submit { position });
    cx.run_until_parked();
}

#[gpui_kit::test]
fn text_with_a_picture_of_it_is_written_not_attached(cx: &mut TestAppContext) {
    let (owner, cx) = attaching(cx);
    // As Windows gives cells copied from a spreadsheet: their text and a picture of them.
    cx.write_to_clipboard(ClipboardItem {
        entries: vec![
            ClipboardEntry::String(ClipboardString::new("A1 B1".into())),
            ClipboardEntry::Image(png()),
        ],
    });
    cx.dispatch_action(Paste);
    cx.run_until_parked();
    cx.read(|cx| {
        let owner = owner.read(cx);
        assert!(owner.attached.is_empty(), "nothing attached");
        assert_eq!(owner.composer.read(cx).input().read(cx).value().as_ref(), "A1 B1");
    });
}

#[gpui_kit::test]
fn copied_files_are_attached_not_their_names(cx: &mut TestAppContext) {
    let (owner, cx) = attaching(cx);
    // As macOS gives copied files: their paths, and their names as text.
    cx.write_to_clipboard(ClipboardItem {
        entries: vec![
            ClipboardEntry::ExternalPaths(ExternalPaths(vec![PathBuf::from("release.yaml")].into())),
            ClipboardEntry::String(ClipboardString::new("release.yaml".into())),
        ],
    });
    cx.dispatch_action(Paste);
    cx.run_until_parked();
    cx.read(|cx| {
        let owner = owner.read(cx);
        assert_eq!(owner.attached, [Attached::File(PathBuf::from("release.yaml"))]);
        assert!(owner.composer.read(cx).is_empty(cx), "nothing written");
    });
}

#[gpui_kit::test]
fn a_composer_that_takes_no_attachments_writes_a_paste_and_takes_no_drop(cx: &mut TestAppContext) {
    let (owner, cx) = attaching(cx);
    cx.update(|_, cx| {
        owner.update(cx, |owner, cx| {
            owner.takes = false;
            cx.notify();
        });
    });
    cx.run_until_parked();
    cx.write_to_clipboard(ClipboardItem {
        entries: vec![
            ClipboardEntry::ExternalPaths(ExternalPaths(vec![PathBuf::from("release.yaml")].into())),
            ClipboardEntry::String(ClipboardString::new("release.yaml".into())),
        ],
    });
    cx.dispatch_action(Paste);
    drop_files(cx, &["notes.md"]);
    cx.read(|cx| {
        let owner = owner.read(cx);
        assert!(owner.attached.is_empty(), "nothing taken that would be lost");
        assert_eq!(
            owner.composer.read(cx).input().read(cx).value().as_ref(),
            "release.yaml"
        );
    });
}

#[gpui_kit::test]
fn nothing_is_dropped_on_an_unavailable_composer(cx: &mut TestAppContext) {
    let (owner, cx) = attaching(cx);
    cx.update(|_, cx| {
        owner.update(cx, |owner, cx| {
            owner.unavailable = true;
            cx.notify();
        });
    });
    cx.run_until_parked();
    drop_files(cx, &["notes.md"]);
    cx.read(|cx| assert!(owner.read(cx).attached.is_empty(), "nothing attached"));
}

/// A composer with items attached, `width` wide, at the window's foot: a × removes its item.
struct Items {
    composer: Entity<ComposerState>,
    attached: Vec<usize>,
    width: gargouille_ui::tokens::Width,
    labels: ChipFoldLabels,
}

/// The reference of the `index`-th attached item: real and public, long ones among them.
fn item_reference(index: usize) -> String {
    match index % 3 {
        0 => format!("podman-desktop/podman-desktop#{}", 20500 + index),
        1 => format!("podman-desktop/extension-kubernetes-dashboard#{}", 1600 + index),
        _ => format!("containers/podman#{}", 30400 + index),
    }
}

impl Render for Items {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let chips = self.attached.iter().copied().map(|index| {
            let reference = item_reference(index);
            let this = this.clone();
            ComposerChip::from(
                gargouille_ui::ContextChip::new(("item", index), reference.clone()).on_remove(
                    format!("Leave out {reference}"),
                    move |_, _, cx| {
                        this.update(cx, |items, cx| {
                            items.attached.retain(|item| *item != index);
                            cx.notify();
                        })
                        .ok();
                    },
                ),
            )
        });
        let composer = Composer::new("composer", &self.composer, "Message to Claude", "Send", "Stop")
            .attachments(self.labels.clone(), chips);
        div()
            .size_full()
            .flex()
            .flex_col()
            .justify_end()
            .child(div().w(self.width).child(composer))
    }
}

/// The fold's words, as an app gives them: English here.
fn labels() -> ChipFoldLabels {
    ChipFoldLabels {
        more: Rc::new(|hidden| format!("+{hidden} more").into()),
        fewer: "Show fewer".into(),
    }
}

fn items(
    cx: &mut TestAppContext,
    count: usize,
    width: gargouille_ui::tokens::Width,
) -> (Entity<Items>, &mut gpui_kit::VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (view, cx) = cx.add_window_view(move |window, cx| Items {
        composer: cx.new(|cx| ComposerState::new("Ask Claude", window, cx)),
        attached: (0..count).collect(),
        width,
        labels: labels(),
    });
    cx.run_until_parked();
    (view, cx)
}

/// The attached items drawn, by index.
fn drawn_items(cx: &mut gpui_kit::VisualTestContext, count: usize) -> Vec<usize> {
    cx.update(|window, _| {
        (0..count)
            .filter(|&index| window.try_find(ElementId::from(("item", index))).is_some())
            .collect()
    })
}

/// The tops of the lines the items and the fold's button are drawn on.
fn line_tops(cx: &mut gpui_kit::VisualTestContext, count: usize) -> Vec<gpui_kit::Pixels> {
    cx.update(|window, _| {
        let mut tops: Vec<_> = (0..count)
            .filter_map(|index| window.try_find(ElementId::from(("item", index))))
            .map(|item| item.bounds().top())
            .chain(
                window
                    .try_find("composer-attachments-more")
                    .map(|more| more.bounds().top()),
            )
            .collect();
        tops.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        tops.dedup();
        tops
    })
}

/// The name of the fold's button, if it shows.
fn fold_button(cx: &mut gpui_kit::VisualTestContext) -> Option<String> {
    cx.update(|window, _| {
        window
            .try_find("composer-attachments-more")
            .and_then(|button| button.label().map(str::to_owned))
    })
}

/// Tab, as the keyboard does: the focus to the next tab stop of the frame drawn, which draws
/// again by itself.
fn tab(cx: &mut gpui_kit::VisualTestContext) {
    cx.update(|window, cx| window.focus_next(cx));
    // A key, so the keyboard is what was used last.
    key(cx, "shift");
}

/// `name` pressed and let go, from the frame drawn.
fn key(cx: &mut gpui_kit::VisualTestContext, name: &'static str) {
    let keystroke = gpui_kit::Keystroke::parse(name).expect("a keystroke");
    cx.simulate_event(gpui_kit::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui_kit::KeyUpEvent { keystroke });
    cx.run_until_parked();
}

/// The name of what has the focus.
fn focused_name(cx: &mut gpui_kit::VisualTestContext) -> Option<String> {
    cx.update(|window, _| {
        window
            .elements()
            .into_iter()
            .find(|element| element.focused() == Some(true) && element.label().is_some())
            .and_then(|element| element.label().map(str::to_owned))
    })
}

#[gpui_kit::test]
fn a_few_items_all_show_without_a_fold(cx: &mut TestAppContext) {
    let (_, cx) = items(cx, 3, gargouille_ui::tokens::Width::Reading);
    assert_eq!(drawn_items(cx, 3), [0, 1, 2], "all three");
    assert_eq!(fold_button(cx), None, "nothing folded");
}

#[gpui_kit::test]
fn thirty_items_fold_past_two_lines_and_unfold(cx: &mut TestAppContext) {
    let (_, cx) = items(cx, 30, gargouille_ui::tokens::Width::Reading);
    let shown = drawn_items(cx, 30);
    assert!(!shown.is_empty() && shown.len() < 30, "some fold: {shown:?}");
    assert_eq!(shown, (0..shown.len()).collect::<Vec<_>>(), "the first ones show");
    assert_eq!(line_tops(cx, 30).len(), 2, "two lines, the button on the second");
    let more = format!("+{} more", 30 - shown.len());
    assert_eq!(fold_button(cx).as_deref(), Some(more.as_str()), "the count in its name");
    // From the field, Tab passes the × of the chips shown, then reaches the button: the folded
    // ones are no tab stops.
    let mut passed = Vec::new();
    for _ in 0..40 {
        tab(cx);
        match focused_name(cx) {
            Some(name) if name == more => break,
            Some(name) => passed.push(name),
            None => {}
        }
    }
    let removes = passed.iter().filter(|name| name.starts_with("Leave out ")).count();
    assert_eq!(removes, shown.len(), "a × for each chip shown: {passed:?}");
    assert_eq!(focused_name(cx).as_deref(), Some(more.as_str()), "Tab reaches it");
    key(cx, "enter");
    assert_eq!(drawn_items(cx, 30).len(), 30, "Enter shows them all");
    assert_eq!(fold_button(cx).as_deref(), Some("Show fewer"));
    assert_eq!(focused_name(cx).as_deref(), Some("Show fewer"), "the focus stays on it");
    key(cx, "space");
    assert_eq!(drawn_items(cx, 30), shown, "Space folds them back");
}

#[gpui_kit::test]
fn removing_an_item_while_folded_updates_the_count(cx: &mut TestAppContext) {
    let (_, cx) = items(cx, 30, gargouille_ui::tokens::Width::Reading);
    let shown = drawn_items(cx, 30);
    // The × of the first chip, from the keyboard.
    let first = format!("Leave out {}", item_reference(0));
    for _ in 0..10 {
        tab(cx);
        if focused_name(cx).as_deref() == Some(first.as_str()) {
            break;
        }
    }
    key(cx, "enter");
    let now = drawn_items(cx, 30);
    assert!(!now.contains(&0), "removed");
    let more = format!("+{} more", 29 - now.len());
    assert_eq!(
        fold_button(cx).as_deref(),
        Some(more.as_str()),
        "the count follows: {shown:?} then {now:?}"
    );
}

/// Tab until the × of the `index`-th item has the focus.
fn tab_to_remove(cx: &mut gpui_kit::VisualTestContext, index: usize) {
    let remove = format!("Leave out {}", item_reference(index));
    for _ in 0..40 {
        tab(cx);
        if focused_name(cx).as_deref() == Some(remove.as_str()) {
            return;
        }
    }
    panic!("Tab never reached {remove}");
}

/// Whether the field of the composer of `view` has the focus.
fn field_focused(view: &Entity<Items>, cx: &mut gpui_kit::VisualTestContext) -> bool {
    cx.update(|window, cx| {
        let input = view.read(cx).composer.read(cx).input().clone();
        gpui_kit::Focusable::focus_handle(input.read(cx), cx).is_focused(window)
    })
}

#[gpui_kit::test]
fn removing_a_chip_moves_the_focus_to_the_previous_ones_remove(cx: &mut TestAppContext) {
    let (_, cx) = items(cx, 3, gargouille_ui::tokens::Width::Reading);
    tab_to_remove(cx, 1);
    key(cx, "delete");
    assert_eq!(drawn_items(cx, 3), [0, 2], "removed");
    let previous = format!("Leave out {}", item_reference(0));
    assert_eq!(focused_name(cx).as_deref(), Some(previous.as_str()));
}

#[gpui_kit::test]
fn removing_the_first_chip_moves_the_focus_to_the_next_ones_remove(cx: &mut TestAppContext) {
    let (_, cx) = items(cx, 3, gargouille_ui::tokens::Width::Reading);
    tab_to_remove(cx, 0);
    key(cx, "enter");
    assert_eq!(drawn_items(cx, 3), [1, 2], "removed");
    let next = format!("Leave out {}", item_reference(1));
    assert_eq!(focused_name(cx).as_deref(), Some(next.as_str()));
}

#[gpui_kit::test]
fn removing_the_last_chip_left_moves_the_focus_to_the_field(cx: &mut TestAppContext) {
    let (view, cx) = items(cx, 1, gargouille_ui::tokens::Width::Reading);
    tab_to_remove(cx, 0);
    key(cx, "backspace");
    assert!(drawn_items(cx, 1).is_empty(), "removed");
    assert!(field_focused(&view, cx), "the field has the focus");
}

#[gpui_kit::test]
fn a_click_on_a_remove_leaves_the_focus_where_it_was(cx: &mut TestAppContext) {
    // A click doesn't focus the ×: the field keeps the focus, nothing moves it.
    let (view, cx) = items(cx, 3, gargouille_ui::tokens::Width::Reading);
    cx.update(|window, cx| {
        let input = view.read(cx).composer.read(cx).input().clone();
        input.update(cx, |input, cx| input.focus(window, cx));
    });
    cx.run_until_parked();
    let remove = cx.update(|window, _| {
        window
            .find((ElementId::from(("item", 2usize)), "remove"))
            .bounds()
            .center()
    });
    cx.simulate_click(remove, gpui_kit::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(drawn_items(cx, 3), [0, 1], "removed");
    assert!(field_focused(&view, cx), "the field keeps the focus");
}

#[gpui_kit::test]
fn removing_the_last_chip_shown_while_folded_keeps_the_focus_among_those_shown(cx: &mut TestAppContext) {
    // As #715 found it: 30 items folded, the × of the last one shown from the keyboard, Delete:
    // the next one slides in, the count changes, the focus goes to the one before.
    let (_, cx) = items(cx, 30, gargouille_ui::tokens::Width::Reading);
    let shown = drawn_items(cx, 30);
    let last = *shown.last().expect("some show");
    let more = fold_button(cx);
    tab_to_remove(cx, last);
    key(cx, "delete");
    let now = drawn_items(cx, 30);
    assert!(!now.contains(&last), "removed: {now:?}");
    assert!(
        now.contains(&(last + 1)),
        "the next one slid in: {shown:?} then {now:?}"
    );
    assert_ne!(fold_button(cx), more, "the count changed");
    let previous = format!("Leave out {}", item_reference(last - 1));
    assert_eq!(focused_name(cx).as_deref(), Some(previous.as_str()));
}

#[gpui_kit::test]
fn removing_an_attached_file_moves_the_focus_to_the_previous_ones_remove(cx: &mut TestAppContext) {
    let (owner, cx) = attaching(cx);
    drop_files(cx, &["release.yaml", "notes.md"]);
    for _ in 0..10 {
        tab(cx);
        if focused_name(cx).as_deref() == Some("Remove attachment 1") {
            break;
        }
    }
    assert_eq!(
        focused_name(cx).as_deref(),
        Some("Remove attachment 1"),
        "Tab reaches it"
    );
    key(cx, "delete");
    cx.read(|cx| assert_eq!(owner.read(cx).attached, [Attached::File(PathBuf::from("release.yaml"))]));
    assert_eq!(focused_name(cx).as_deref(), Some("Remove attachment 0"));
}

/// A composer given its chips in two calls: what the user attached, then the items.
struct TwoCalls {
    composer: Entity<ComposerState>,
}

impl Render for TwoCalls {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let composer = Composer::new("composer", &self.composer, "Message to Claude", "Send", "Stop")
            .attachments(labels(), [AttachmentChip::file("file", "release.yaml")])
            .attachments(
                labels(),
                [gargouille_ui::ContextChip::new(("item", 0usize), item_reference(0))],
            );
        div().size_full().child(composer)
    }
}

#[gpui_kit::test]
fn attachments_given_twice_add_up_in_their_order(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|window, cx| TwoCalls {
        composer: cx.new(|cx| ComposerState::new("Ask Claude", window, cx)),
    });
    cx.run_until_parked();
    cx.update(|window, _| {
        let file = window.find("file").bounds();
        let item = window.find(ElementId::from(("item", 0usize))).bounds();
        assert!(file.left() < item.left(), "the file, then the item: {file:?} {item:?}");
    });
}

#[gpui_kit::test]
fn the_fold_says_what_its_owner_gives_it(cx: &mut TestAppContext) {
    let (view, cx) = items(cx, 30, gargouille_ui::tokens::Width::Reading);
    view.update(cx, |items, cx| {
        items.labels = ChipFoldLabels {
            more: Rc::new(|hidden| format!("{hidden} de plus").into()),
            fewer: "Afficher moins".into(),
        };
        cx.notify();
    });
    cx.run_until_parked();
    let hidden = 30 - drawn_items(cx, 30).len();
    assert_eq!(
        fold_button(cx),
        Some(format!("{hidden} de plus")),
        "the count passed in"
    );
    let button = cx.update(|window, _| window.find("composer-attachments-more").bounds().center());
    cx.simulate_click(button, gpui_kit::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(fold_button(cx).as_deref(), Some("Afficher moins"));
}

#[gpui_kit::test]
fn a_narrower_row_folds_more(cx: &mut TestAppContext) {
    let (view, cx) = items(cx, 30, gargouille_ui::tokens::Width::Reading);
    let wide = drawn_items(cx, 30).len();
    view.update(cx, |items, cx| {
        items.width = gargouille_ui::tokens::Width::Side;
        cx.notify();
    });
    cx.run_until_parked();
    let narrow = drawn_items(cx, 30).len();
    assert!(
        narrow < wide,
        "{narrow} shown at the side width, {wide} at the reading width"
    );
    assert_eq!(line_tops(cx, 30).len(), 2, "still two lines");
}

#[gpui_kit::test]
fn a_click_on_a_chip_leaves_the_focus_in_the_field(cx: &mut TestAppContext) {
    let (view, cx) = items(cx, 3, gargouille_ui::tokens::Width::Reading);
    cx.update(|window, cx| {
        let input = view.read(cx).composer.read(cx).input().clone();
        input.update(cx, |input, cx| input.focus(window, cx));
    });
    cx.run_until_parked();
    let label = cx.update(|window, _| {
        window
            .find((ElementId::from(("item", 1usize)), "label"))
            .bounds()
            .center()
    });
    cx.simulate_click(label, gpui_kit::Modifiers::none());
    cx.run_until_parked();
    cx.update(|window, cx| {
        let input = view.read(cx).composer.read(cx).input().clone();
        assert!(
            gpui_kit::Focusable::focus_handle(input.read(cx), cx).is_focused(window),
            "the field keeps the focus"
        );
    });
}

#[gpui_kit::test]
fn a_long_reference_is_cut_to_the_row_and_named_whole(cx: &mut TestAppContext) {
    // Narrower than the long reference: its chip takes the row, its label what is left.
    let (_, cx) = items(cx, 2, gargouille_ui::tokens::Width::RowSummary);
    let long = item_reference(1);
    cx.update(|window, _| {
        let chip = window.find(ElementId::from(("item", 1usize)));
        assert_eq!(chip.label(), Some(long.as_str()), "named whole");
        // Cut (in its middle: the goldens show it), its × whole inside the row.
        let row = window.find("composer").bounds();
        let remove = window.find((ElementId::from(("item", 1usize)), "remove")).bounds();
        assert!(
            chip.bounds().right() <= row.right(),
            "inside the row: {:?} in {row:?}",
            chip.bounds()
        );
        assert!(
            remove.left() >= chip.bounds().left() && remove.right() <= chip.bounds().right(),
            "its × shows: {remove:?} in {:?}",
            chip.bounds()
        );
        assert!(window.try_find("item-1-label-tip").is_none(), "no tooltip at rest");
    });
    // The keyboard on its ×: the whole reference in its tooltip, Escape hides it.
    let remove = format!("Leave out {long}");
    for _ in 0..10 {
        tab(cx);
        if focused_name(cx).as_deref() == Some(remove.as_str()) {
            break;
        }
    }
    assert_eq!(focused_name(cx).as_deref(), Some(remove.as_str()), "Tab reaches its ×");
    cx.update(|window, _| {
        let tip = window.find("item-1-label-tip");
        let painted: Vec<String> = gpui_kit::base::test_support::texts(window)
            .into_iter()
            .filter(|text| text.path().contains(&ElementId::from("item-1-label-tip")))
            .map(|text| text.text().to_owned())
            .collect();
        assert!(tip.visible(), "its tooltip shows");
        assert!(
            !painted.is_empty() && painted.iter().all(|text| *text == long),
            "its whole reference painted in it: {painted:?}"
        );
    });
    key(cx, "escape");
    cx.update(|window, _| assert!(window.try_find("item-1-label-tip").is_none(), "Escape hides it"));
}
