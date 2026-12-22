//! The parts of an agent's turn fold and unfold on a click, keeping their state; a conversation's
//! rows (and the button loading earlier ones) are `Conversation::ROW_GAP` apart; a line's title,
//! running or not, keeps to its one line however long, so lines never run over each other;
//! a confirmation keeps a long command and its options inside its card.

use gargouille_model::agent::{PermissionKind, ToolCall, ToolContent, ToolKind, ToolStatus};
use gargouille_ui::LineStatus::{Done, Pending, Running};
use gargouille_ui::tokens::{ActiveDensity as _, Row};
use gargouille_ui::{Confirmation, Trace, TraceLine};
use gpui_kit::TestSupportExt as _;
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
        // Away from the window's corner, where the pointer rests: not hovered.
        div().size_full().pt(gargouille_ui::tokens::Space::Xxl).child(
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
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(
            !window.find((gpui_kit::ElementId::from("reply"), "actions")).visible(),
            "hidden at rest"
        );
        window.focus_next(cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        // Shown while focus is in the message: Tab reaches the action.
        assert_eq!(
            window.find("copy").focused(),
            Some(true),
            "Tab reaches the message's action"
        );
        assert!(
            window.find((gpui_kit::ElementId::from("reply"), "actions")).visible(),
            "the focus shows it"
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
    gargouille_ui::test_support::press(cx, "enter");
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find(header()).expanded(), Some(true), "Enter unfolds the turn");
        assert_eq!(window.find(line()).expanded(), Some(false));
    });
    // Tab reaches its line: Space shows what it gave.
    cx.update(|window, cx| window.focus_next(cx));
    gargouille_ui::test_support::press(cx, "space");
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find(line()).expanded(),
            Some(true),
            "Space shows the line's detail"
        );
    });
}

struct Earlier {
    pressed: usize,
}

impl Render for Earlier {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(
                gargouille_ui::Marker::new(
                    "earlier",
                    gargouille_ui::IconName::ArrowUp,
                    "Scroll up for earlier messages",
                )
                .on_click(cx.listener(|earlier, _, _, cx| {
                    earlier.pressed += 1;
                    cx.notify();
                })),
            )
            .child(gargouille_ui::Marker::new(
                "branch",
                gargouille_ui::IconName::GitBranch,
                "Switched to cache-1.3",
            ))
    }
}

#[gpui_kit::test]
fn a_marker_with_a_click_is_a_button_the_keyboard_presses(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (earlier, cx) = cx.add_window_view(|_, _| Earlier { pressed: 0 });
    let button: ElementId = (ElementId::from("earlier"), "marker").into();
    let note: ElementId = (ElementId::from("branch"), "marker").into();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find(button.clone()).role(), Some(gpui_kit::Role::Button));
        assert_eq!(
            window.find(note.clone()).role(),
            Some(gpui_kit::Role::Group),
            "a marker without one stays a note"
        );
        // In a block, as a conversation's rows are: as wide as what it says, not the row.
        let button_width = window.find(button.clone()).bounds().size.width;
        let row_width = window.find(note).bounds().size.width;
        assert!(button_width < row_width / 2., "{button_width:?} of {row_width:?}");
        window.focus_next(cx);
        window.render_frame(cx);
        assert_eq!(window.find(button).focused(), Some(true), "a tab stop");
    });
    gargouille_ui::test_support::press(cx, "enter");
    gargouille_ui::test_support::press(cx, "space");
    assert_eq!(cx.read_entity(&earlier, |earlier, _| earlier.pressed), 2);
}

struct Chat {
    state: gpui_kit::Entity<gpui_kit::component::message_scroller::MessageScrollerState>,
    loaded: usize,
    label: &'static str,
}

impl Render for Chat {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            gargouille_ui::Conversation::new("chat", &self.state, "Jump to latest", |index, _, _| {
                gargouille_ui::Label::new(format!("Message {index}")).id(("message", index))
            })
            .earlier(
                self.label,
                cx.listener(|chat, _, _, cx| {
                    chat.loaded += 1;
                    // As the app does: the older page goes in before the rows already there.
                    chat.state.update(cx, |state, cx| {
                        state.prepend(5, cx);
                    });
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
    let (chat, cx) = cx.add_window_view(move |_, cx| Chat {
        state: cx.new(|cx| gpui_kit::component::message_scroller::MessageScrollerState::new(rows, cx)),
        loaded: 0,
        label: "Load earlier messages",
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
    });
    (chat, cx)
}

fn earlier() -> ElementId {
    (ElementId::from("chat"), "earlier").into()
}

/// Enter down and up: gpui-kit's button acts as the key comes up.
fn press_enter(cx: &mut gpui_kit::VisualTestContext) {
    let enter = gpui_kit::Keystroke::parse("enter").expect("a keystroke");
    cx.simulate_event(gpui_kit::KeyDownEvent {
        keystroke: enter.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui_kit::KeyUpEvent { keystroke: enter });
}

fn shows_earlier(cx: &mut gpui_kit::VisualTestContext) -> bool {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.try_find(earlier()).is_some()
    })
}

#[gpui_kit::test]
#[expect(
    clippy::disallowed_methods,
    reason = "a test's text sizes and rounding, not sizes drawn"
)]
fn the_conversations_rows_are_its_row_gap_apart(cx: &mut TestAppContext) {
    let (_, cx) = chat(cx, 3);
    for size in [12., 14., 18.] {
        cx.update(|window, cx| {
            gargouille_ui::theme::set_text_size(gpui_kit::px(size), cx);
            window.render_frame(cx);
            window.render_frame(cx);
            let (first, second) = (window.find(("message", 1_usize)), window.find(("message", 2_usize)));
            let gap = gargouille_ui::Conversation::ROW_GAP.rems().to_pixels(window.rem_size());
            let drawn = second.bounds().top() - first.bounds().bottom();
            // The button loading earlier messages, above the oldest, keeps the same pitch.
            let above = window.find(("message", 0_usize)).bounds().top() - window.find(earlier()).bounds().bottom();
            assert!(
                (above - gap).abs() < gpui_kit::px(1.),
                "at {size} px, the earlier button is a row gap above the oldest: {above:?}, not {gap:?}"
            );
            // Within the rounding of the rows' edges to whole pixels.
            assert!(
                (drawn - gap).abs() < gpui_kit::px(1.),
                "at {size} px, the rows are the gap owners keep apart: {drawn:?}, not {gap:?}"
            );
        });
    }
}

#[gpui_kit::test]
fn a_first_page_that_fits_shows_the_button_to_load_earlier_messages(cx: &mut TestAppContext) {
    let (chat, cx) = chat(cx, 2);
    assert!(shows_earlier(cx), "everything fits: the start shows");
    cx.update(|window, cx| window.click(earlier(), cx));
    assert_eq!(cx.read_entity(&chat, |chat, _| chat.loaded), 1);
}

#[gpui_kit::test]
fn the_button_to_load_earlier_messages_comes_with_the_start(cx: &mut TestAppContext) {
    let (chat, cx) = chat(cx, 400);
    assert!(!shows_earlier(cx), "at the latest, not at the start");
    let state = cx.read_entity(&chat, |chat, _| chat.state.clone());
    cx.update(|_, cx| state.update(cx, |state, cx| state.scroll_to_item(0, cx)));
    assert!(shows_earlier(cx), "scrolled to the top");
}

#[gpui_kit::test]
fn home_and_end_scroll_the_conversation_to_its_start_and_its_latest(cx: &mut TestAppContext) {
    let (_, cx) = chat(cx, 400);
    cx.update(|window, cx| {
        window.focus_next(cx);
        window.render_frame(cx);
        assert_eq!(window.find("chat").focused(), Some(true), "a tab stop");
    });
    cx.simulate_keystrokes("home");
    assert!(shows_earlier(cx), "Home: the start, with its button");
    cx.simulate_keystrokes("end");
    assert!(!shows_earlier(cx), "End: the latest");
}

#[gpui_kit::test]
fn loading_earlier_messages_keeps_the_reader_where_they_were_and_the_focus_in_the_conversation(
    cx: &mut TestAppContext,
) {
    // Longer than the window, read from its start.
    let (chat, cx) = chat(cx, 400);
    let state = cx.read_entity(&chat, |chat, _| chat.state.clone());
    cx.update(|_, cx| state.update(cx, |state, cx| state.scroll_to_item(0, cx)));
    assert!(shows_earlier(cx));
    cx.update(|window, cx| {
        while window.find(earlier()).focused() != Some(true) {
            window.focus_next(cx);
            window.render_frame(cx);
        }
    });
    press_enter(cx);
    cx.run_until_parked();
    assert_eq!(cx.read_entity(&chat, |chat, _| chat.loaded), 1);
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(state.read(cx).item_count(), 405);
        assert_eq!(
            state.read(cx).logical_scroll_top().item_ix,
            5,
            "the messages read before stay where they were"
        );
    });
    // The button out of sight, the focus is on the conversation: Home brings the start back,
    // Tab its button, Enter the next page.
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("chat").focused(),
            Some(true),
            "the focus in the conversation"
        );
    });
    cx.simulate_keystrokes("home");
    assert!(shows_earlier(cx));
    cx.update(|window, cx| {
        window.focus_next(cx);
        window.render_frame(cx);
        assert_eq!(window.find(earlier()).focused(), Some(true));
    });
    press_enter(cx);
    assert_eq!(cx.read_entity(&chat, |chat, _| chat.loaded), 2);
}

#[gpui_kit::test]
fn the_button_says_what_it_was_last_given(cx: &mut TestAppContext) {
    let (chat, cx) = chat(cx, 2);
    cx.update(|_, cx| {
        chat.update(cx, |chat, cx| {
            chat.label = "Load the messages of last week";
            cx.notify();
        });
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find(earlier()).label(), Some("Load the messages of last week"));
    });
}

/// A running turn in a narrow column, its lines running commands far longer than their rows, some
/// of several lines, with a disclosure and a description at their end, under a long summary.
struct LongCommands(bool);

const LONG: &str = "cd /home/user/worktrees/widget-0; run=$(gh pr checks 285 --repo acme/widget --json name,link \
    --jq '.[] | select(.name==\"check\").link' | sed -E 's#.*/runs/([0-9]+).*#\\1#'); gh run view $run --log-failed";
const MULTI: &str = "cat > notes.txt <<EOF\nfirst line\nsecond line\nEOF\ncat notes.txt";

impl Render for LongCommands {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let line = |id: &'static str, title, status| {
            TraceLine::new(id, title, status)
                .description("exit 0")
                .detail(div().child("output"))
        };
        div()
            .id("pane")
            .test_support()
            .w(gargouille_ui::tokens::Width::ListPane)
            .child(
                Trace::new(
                    "working",
                    format!("Working on a summary far longer than its header\n{LONG}"),
                )
                .running(self.0)
                .default_open(true)
                .line(line("done", LONG, Done))
                .line(line("running", LONG, Running))
                .line(line("pending", LONG, Pending))
                .line(line("multi-done", MULTI, Done))
                .line(line("multi-running", MULTI, Running))
                .line(line("multi-pending", MULTI, Pending)),
            )
    }
}

#[gpui_kit::test]
fn a_long_title_keeps_to_its_line_running_or_not(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    for turn_running in [true, false] {
        let (_, cx) = cx.add_window_view(|_, _| LongCommands(turn_running));
        for motion in [false, true] {
            cx.update(|window, cx| {
                cx.set_reduce_motion(!motion);
                window.render_frame(cx);
                let pane = window.find(ElementId::from("pane")).bounds();
                let one_line = cx.density().row_height(Row::OneLine).to_pixels(window.rem_size());
                let mut last_bottom = None;
                for line in [
                    "done",
                    "running",
                    "pending",
                    "multi-done",
                    "multi-running",
                    "multi-pending",
                ] {
                    let row = window.find((ElementId::from(line), "row")).bounds();
                    let title = window.find((ElementId::from(line), "title-room")).bounds();
                    assert!(
                        title.top() >= row.top() && title.bottom() <= row.bottom(),
                        "{line} (motion {motion}): its title {title:?} stays in its row {row:?}"
                    );
                    assert!(
                        title.right() <= row.right() && row.right() <= pane.right(),
                        "{line} (motion {motion}): its row {row:?} stays in the pane {pane:?}"
                    );
                    let description = window.find((ElementId::from(line), "description")).bounds();
                    assert!(
                        description.right() <= row.right() && description.left() >= title.right(),
                        "{line} (motion {motion}): its description {description:?} is after its title"
                    );
                    assert_eq!(
                        row.size.height, one_line,
                        "{line} (motion {motion}): its row is one line high"
                    );
                    if let Some(bottom) = last_bottom {
                        assert!(
                            row.top() >= bottom,
                            "{line} (motion {motion}): no row over the one before"
                        );
                    }
                    last_bottom = Some(row.bottom());
                }
                let header = window.find((ElementId::from("working"), "header")).bounds();
                let summary = window.find((ElementId::from("working"), "summary-room")).bounds();
                assert!(
                    summary.bottom() <= header.bottom() && summary.right() <= header.right(),
                    "(running {turn_running}, motion {motion}): the summary {summary:?} stays in its header {header:?}"
                );
            });
        }
    }
}

/// A permission in a narrow column whose title is the command itself, and an option naming one.
struct LongConfirmation;

impl Render for LongConfirmation {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("pane")
            .test_support()
            .w(gargouille_ui::tokens::Width::ListPane)
            .child(
                Confirmation::new("ask", format!("{MULTI}\n{LONG}"))
                    .option("Allow once", PermissionKind::AllowOnce, |_, _, _| {})
                    .option(
                        format!("Always allow {LONG}"),
                        PermissionKind::AllowAlways,
                        |_, _, _| {},
                    )
                    .option("Reject", PermissionKind::RejectOnce, |_, _, _| {}),
            )
    }
}

#[gpui_kit::test]
fn a_confirmation_keeps_a_long_command_and_its_options_inside(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| LongConfirmation);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let card = window.find(ElementId::from("ask")).bounds();
        assert!(card.right() <= window.find(ElementId::from("pane")).bounds().right());
        for part in [
            (ElementId::from("ask"), "title").into(),
            ElementId::from("ask-option-0"),
            ElementId::from("ask-option-1"),
            ElementId::from("ask-option-2"),
        ] {
            let bounds = window.find(part.clone()).bounds();
            assert!(
                bounds.left() >= card.left() && bounds.right() <= card.right(),
                "{part:?} {bounds:?} stays in the card {card:?}"
            );
        }
    });
}

/// A folded turn with a button and a line with a thumbnail: how often each was pressed.
struct Images(std::rc::Rc<std::cell::RefCell<Vec<&'static str>>>);

impl Render for Images {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (count, opened) = (self.0.clone(), self.0.clone());
        div().size_full().child(
            Trace::new("trace", "Worked for 3s · 1 step")
                .trailing(
                    gargouille_ui::Button::new("count", "1").on_click(move |_, _, _| count.borrow_mut().push("count")),
                )
                .line(
                    TraceLine::new("read", "Read", Done)
                        .detail(gargouille_ui::Label::new("a.png"))
                        .trailing(gargouille_ui::ImageThumbnail::new(
                            "image",
                            "Preview a.png",
                            gpui_kit::size(1280.into(), 800.into()),
                            |_, _, _| None,
                            move |_, _, _| opened.borrow_mut().push("image"),
                        )),
                ),
        )
    }
}

#[gpui_kit::test]
fn what_trails_a_turn_or_a_line_is_pressed_without_folding_it(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let pressed = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let seen = pressed.clone();
    let (_, cx) = cx.add_window_view(move |_, _| Images(seen));
    cx.run_until_parked();
    let row: ElementId = (ElementId::from("read"), "row").into();
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click("count", cx);
        window.render_frame(cx);
        assert_eq!(window.find(header()).expanded(), Some(false), "still folded");
        window.click(header(), cx);
        window.render_frame(cx);
        window.click("image", cx);
        window.render_frame(cx);
        assert_eq!(window.find(row.clone()).expanded(), Some(false), "its detail too");
        assert_eq!(window.find("image").label(), Some("Preview a.png"));
        // The keyboard, on the summary since its click: its button, the line, its image.
        for _ in 0..3 {
            window.focus_next(cx);
        }
        window.render_frame(cx);
        assert_eq!(window.find("image").focused(), Some(true), "a tab stop of its own");
    });
    gargouille_ui::test_support::press(cx, "enter");
    assert_eq!(*pressed.borrow(), ["count", "image", "image"]);
}
