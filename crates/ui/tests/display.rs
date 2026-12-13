//! What a user reads, as assistive technology reads it.

use gargouille_ui::{Icon, IconName, IconTone};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Context, Role, TestAppContext, TestSupportExt as _, Window, div};

struct Icons;

impl Render for Icons {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().child(Icon::new(IconName::Inbox).tone(IconTone::Muted)).child(
            Icon::new(IconName::Info)
                .tone(IconTone::Danger)
                .label("problem", "Problem"),
        )
    }
}

#[gpui_kit::test]
fn an_icon_is_decorative_unless_it_has_a_name(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| Icons);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let images = window.find_all_by_role(Role::Image);
        assert_eq!(images.len(), 1, "only the named one is an image");
        assert_eq!(images[0].label(), Some("Problem"));
        assert_eq!(window.find("problem").role(), Some(Role::Image));
    });
}

struct Links;

impl Render for Links {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mark = || {
            gargouille_ui::ItemMark::new(
                gargouille_model::ItemType::Issue,
                gargouille_model::ItemState::Unknown,
                gargouille_ui::samples::GITHUB,
            )
        };
        gargouille_ui::LinkedItems::new("linked", "Linked")
            .item(gargouille_ui::LinkedItem::untitled("bare", mark(), "acme/widget#9"))
            .item(gargouille_ui::LinkedItem::untitled("loading", mark(), "acme/widget#10").loading("Loading"))
            .item(
                gargouille_ui::LinkedItem::untitled("missing", mark(), "acme/widget#11")
                    .missing("Not found, or no access"),
            )
    }
}

#[gpui_kit::test]
fn a_linked_item_without_a_title_says_why(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| Links);
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("bare").label(), Some("acme/widget#9"));
        assert_eq!(window.find("loading").label(), Some("acme/widget#10, Loading"));
        assert_eq!(
            window.find("missing").label(),
            Some("acme/widget#11, Not found, or no access")
        );
        assert!(
            window
                .find((gpui_kit::ElementId::from("missing"), "title"))
                .bounds()
                .size
                .width
                > gpui_kit::Pixels::ZERO,
            "the reason shows"
        );
        // Loading is said in words, beside a spinner: not a blank bar.
        assert!(
            window
                .find((gpui_kit::ElementId::from("loading"), "title"))
                .bounds()
                .size
                .width
                > gpui_kit::Pixels::ZERO,
            "the loading words show"
        );
        assert_eq!(
            window.find((gpui_kit::ElementId::from("loading"), "spinner")).role(),
            Some(Role::ProgressIndicator)
        );
    });
}

struct Suggested {
    linked: bool,
}

impl Render for Suggested {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mark = || {
            gargouille_ui::ItemMark::new(
                gargouille_model::ItemType::Issue,
                gargouille_model::ItemState::Open,
                gargouille_ui::samples::GITHUB,
            )
        };
        let linked = gargouille_ui::LinkedItems::new("linked", "Linked")
            .empty("Nothing linked yet")
            .suggested(
                "Suggested",
                [gargouille_ui::LinkedItem::new(
                    "offered",
                    mark(),
                    "acme/widget#9",
                    "Found",
                )],
            );
        if self.linked {
            linked
                .item(gargouille_ui::LinkedItem::new("open", mark(), "acme/widget#1", "Open"))
                .done(
                    "Merged or closed",
                    [gargouille_ui::LinkedItem::new("over", mark(), "acme/widget#2", "Over")],
                )
        } else {
            linked
        }
    }
}

#[gpui_kit::test]
fn suggestions_come_last_so_nothing_above_moves(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| Suggested { linked: true });
    cx.update(|window, cx| {
        window.render_frame(cx);
        let done = gpui_kit::ElementId::from((gpui_kit::ElementId::from("linked"), "done"));
        let done = window.find((done, "header")).bounds();
        let offered = window.find("offered").bounds();
        assert!(offered.origin.y > done.origin.y, "after what is over");
    });
    let (_, cx) = cx.add_window_view(|_, _| Suggested { linked: false });
    cx.update(|window, cx| {
        window.render_frame(cx);
        let empty = window.find((gpui_kit::ElementId::from("linked"), "empty")).bounds();
        let offered = window.find("offered").bounds();
        assert!(
            offered.origin.y > empty.origin.y,
            "after the sentence saying nothing is linked"
        );
    });
}

struct Narrow;

impl Render for Narrow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mark = || {
            gargouille_ui::ItemMark::new(
                gargouille_model::ItemType::Issue,
                gargouille_model::ItemState::Unknown,
                gargouille_ui::samples::GITHUB,
            )
        };
        div().w(gargouille_ui::tokens::Width::Rail).child(
            gargouille_ui::LinkedItems::new("narrow", "Linked")
                .item(
                    gargouille_ui::LinkedItem::untitled("slow", mark(), "acme/widget#10")
                        .loading("Still loading the title of this item, a long way"),
                )
                .item(gargouille_ui::LinkedItem::untitled("blank", mark(), "acme/widget#11").missing("")),
        )
    }
}

#[gpui_kit::test]
fn a_narrow_loading_row_keeps_its_spinner_and_an_empty_reason_says_nothing(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| Narrow);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let spinner = window.find((gpui_kit::ElementId::from("slow"), "spinner")).bounds();
        assert!(
            spinner.size.width >= spinner.size.height,
            "the spinner keeps its size: {:?}",
            spinner.size
        );
        assert_eq!(
            window.find("blank").label(),
            Some("acme/widget#11"),
            "no trailing comma"
        );
    });
}

struct Nested;

impl Render for Nested {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mut text = String::new();
        for level in 0..60 {
            text.push_str("<details open><summary>Level ");
            text.push_str(&level.to_string());
            text.push_str("</summary>\n\n");
        }
        gargouille_ui::Markdown::new("nested", text)
    }
}

#[gpui_kit::test]
fn details_folded_in_details_stop_folding_a_few_levels_down(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| Nested);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let folds = window.find_all_by_role(Role::Button).len();
        assert!((1..=4).contains(&folds), "a few disclosures, the rest text: {folds}");
    });
}

struct Said;

impl Render for Said {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .child(
                gargouille_ui::Alert::new(
                    "problem",
                    gargouille_ui::AlertVariant::Destructive,
                    "Jira refused the token.",
                )
                .title("Sync failed"),
            )
            .child(gargouille_ui::Alert::new(
                "done",
                gargouille_ui::AlertVariant::Success,
                "All feeds are up to date.",
            ))
            .child(
                gargouille_ui::DescriptionList::new("facts", "Details")
                    .item("Repository", "acme/widget")
                    .entry("Author", gargouille_ui::Label::new("octocat").id("author")),
            )
    }
}

/// The texts drawn in the window.
fn painted(window: &Window) -> Vec<String> {
    gpui_kit::base::test_support::texts(window)
        .iter()
        .map(|text| text.text().to_owned())
        .collect()
}

#[gpui_kit::test]
fn an_alert_is_found_by_its_id_and_says_its_message(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| Said);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let problem = window.find("problem");
        assert_eq!(problem.role(), Some(Role::Alert), "what went wrong is said at once");
        assert_eq!(problem.label(), Some("Sync failed: Jira refused the token."));
        let done = window.find("done");
        assert_eq!(done.role(), Some(Role::Status), "what went well waits for the user");
        assert_eq!(done.label(), Some("All feeds are up to date."));
        assert_eq!(window.find_all_by_role(Role::Alert).len(), 1, "one node an alert");
        let painted = painted(window);
        for text in ["Sync failed", "Jira refused the token.", "All feeds are up to date."] {
            assert!(painted.iter().any(|said| said == text), "{text} in {painted:?}");
        }
    });
}

#[gpui_kit::test]
fn a_fact_is_found_by_its_id_and_says_its_name_and_value(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| Said);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let name = window.find("facts-name-0");
        assert_eq!((name.role(), name.label()), (Some(Role::Term), Some("Repository")));
        let value = window.find("facts-value-0");
        assert_eq!(
            (value.role(), value.label()),
            (Some(Role::Definition), Some("acme/widget"))
        );
        let author = window.find("facts-value-1");
        assert_eq!(author.role(), Some(Role::Definition));
        assert_eq!(author.label(), None, "a value of elements says itself");
        let painted = painted(window);
        for text in ["Repository", "acme/widget", "Author", "octocat"] {
            assert!(painted.iter().any(|said| said == text), "{text} in {painted:?}");
        }
    });
}

struct Closable {
    closed: usize,
}

impl Render for Closable {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().child(
            gargouille_ui::Alert::new(
                "expiring",
                gargouille_ui::AlertVariant::Warning,
                "The token expires in 3 days.",
            )
            .on_close(
                "Dismiss",
                cx.listener(|view, _, _, cx| {
                    view.closed += 1;
                    cx.notify();
                }),
            ),
        )
    }
}

#[gpui_kit::test]
fn an_alert_closes_with_a_named_button_of_its_id(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (view, cx) = cx.add_window_view(|_, _| Closable { closed: 0 });
    cx.update(|window, cx| {
        window.render_frame(cx);
        let close = window.find("expiring-close");
        assert_eq!((close.role(), close.label()), (Some(Role::Button), Some("Dismiss")));
        window.focus_next(cx);
        window.render_frame(cx);
        assert_eq!(window.find("expiring-close").focused(), Some(true), "a tab stop");
        window.click("expiring-close", cx);
    });
    cx.run_until_parked();
    assert_eq!(cx.read_entity(&view, |view, _| view.closed), 1);
}

/// Two changes in a column that scrolls, the second's patch cut short (its hunk says 4 lines, 2
/// are there).
struct Changes {
    whole: gpui_kit::Entity<gpui_kit::component::diff::DiffState>,
    cut: gpui_kit::Entity<gpui_kit::component::diff::DiffState>,
}

impl Render for Changes {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("changes")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .child(gargouille_ui::Diff::new("whole", &self.whole).lines(6))
            .child(gargouille_ui::Diff::new("cut", &self.cut).lines(6))
    }
}

#[gpui_kit::test]
fn every_diff_in_a_column_reads_its_file_even_cut_short(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let whole = gargouille_ui::unified_patch("src/lib.rs", "a\nb\n", "a\nB\n");
    let cut = "diff --git a/src/cache.rs b/src/cache.rs\n--- a/src/cache.rs\n+++ b/src/cache.rs\n\
               @@ -1,3 +1,4 @@\n a\n+b\n";
    let (_, cx) = cx.add_window_view(|_, cx| Changes {
        whole: gargouille_ui::Diff::state(&whole, cx),
        cut: gargouille_ui::Diff::state(cut, cx),
    });
    cx.update(|window, cx| {
        window.render_frame(cx);
        let documents = window.find_all_by_role(Role::Document);
        let labels: Vec<_> = documents.iter().filter_map(|document| document.label()).collect();
        assert_eq!(labels.len(), 2, "a document per diff: {labels:?}");
        assert!(labels[0].contains("src/lib.rs"), "{labels:?}");
        assert!(
            labels[1].contains("src/cache.rs"),
            "the cut one reads its file too: {labels:?}"
        );
    });
}

struct Counts;

impl Render for Counts {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .child(
                gargouille_ui::ChangeCounts::new("named", 145, 26)
                    .label("145 additions, 26 deletions, in 5 files")
                    .files("in 5 files"),
            )
            .child(gargouille_ui::ChangeCounts::new("bare", 0, 8))
            .child(
                gargouille_ui::ChangeCounts::new("linked", 2, 1)
                    .files("in 1 file")
                    .on_files(|_, _, _| {}),
            )
    }
}

#[gpui_kit::test]
fn change_counts_are_called_what_their_owner_says(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| Counts);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let named = window.find("named");
        assert_eq!(named.role(), Some(Role::Group));
        assert_eq!(named.label(), Some("145 additions, 26 deletions, in 5 files"));
        // Without a name, what it shows; a count of zero is left out.
        assert_eq!(window.find("bare").label(), Some("−8"));
        assert!(
            window.try_find((gpui_kit::ElementId::from("bare"), "added")).is_none(),
            "no −0, no +0 drawn"
        );
        assert!(
            window
                .try_find((gpui_kit::ElementId::from("bare"), "removed"))
                .is_some()
        );
        // The files' link is inside the group it names.
        assert!(window.within("linked").try_find("linked-files").is_some());
    });
}

/// A text drawn as `Markdown`, alone.
struct Text(&'static str);

impl Render for Text {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gargouille_ui::Markdown::new("text", self.0)
    }
}

/// The texts `source` draws as `Markdown`, in a window under gpui-kit's `Root`, which keeps
/// only the last frame's.
fn markdown_drawn(source: &'static str, cx: &mut TestAppContext) -> Vec<String> {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let window = cx.add_window(|window, cx| {
        let view = cx.new(|_| Text(source));
        gpui_kit::base::Root::new(view, window, cx)
    });
    let cx = &mut gpui_kit::VisualTestContext::from_window(window.into(), cx);
    cx.update(|window, cx| {
        window.render_frame(cx);
        painted(window)
    })
}

/// `source` draws `shown`, and no comment's mark.
fn hides_its_comments(source: &'static str, shown: &[&str], cx: &mut TestAppContext) {
    let drawn = markdown_drawn(source, cx);
    for mark in ["<!--", "-->"] {
        assert!(
            !drawn.iter().any(|text| text.contains(mark)),
            "{mark} is shown: {drawn:?}"
        );
    }
    assert_eq!(drawn, shown, "{source:?}");
}

#[gpui_kit::test]
fn a_pull_request_templates_comment_is_not_shown(cx: &mut TestAppContext) {
    // tokio-rs/tokio#8871: its template's note to its author, an HTML comment, first.
    let drawn = markdown_drawn(include_str!("../src/stories/data/tokio-8871.md"), cx);
    let all = drawn.join("\n");
    assert!(all.starts_with("Currently the Sender"), "{all}");
    for hidden in ["<!--", "-->", "Thank you for your Pull Request"] {
        assert!(!all.contains(hidden), "{hidden:?} is not shown: {all}");
    }
}

#[gpui_kit::test]
fn a_comment_alone_is_not_shown(cx: &mut TestAppContext) {
    hides_its_comments("<!-- alone -->\n\nText", &["Text"], cx);
}

#[gpui_kit::test]
fn an_inline_comment_is_not_shown(cx: &mut TestAppContext) {
    hides_its_comments("x <!-- c --> x", &["x x"], cx);
}

#[gpui_kit::test]
fn a_comment_over_lines_is_not_shown(cx: &mut TestAppContext) {
    hides_its_comments("Before<!--\nover\nlines\n-->\nAfter", &["Before After"], cx);
}

#[gpui_kit::test]
fn a_comment_over_a_blank_line_is_not_shown(cx: &mut TestAppContext) {
    hides_its_comments(
        "Text\n\n<!--\nover lines\n\nand a blank one\n-->\n\nAfter",
        &["Text", "After"],
        cx,
    );
}

#[gpui_kit::test]
fn a_comment_never_closed_hides_the_rest(cx: &mut TestAppContext) {
    hides_its_comments("<!-- never closed\n\nhidden", &[], cx);
}

#[gpui_kit::test]
fn a_comment_in_details_is_not_shown(cx: &mut TestAppContext) {
    hides_its_comments(
        "<details open>\n<summary>Logs <!-- summary --></summary>\n<!-- block -->\n\nBody <!-- body -->\n</details>",
        &["Logs", "Body"],
        cx,
    );
}

#[gpui_kit::test]
fn a_comment_in_nested_details_is_not_shown(cx: &mut TestAppContext) {
    hides_its_comments(
        "<details open><summary>S</summary>\n\n<details open><summary>T</summary>\n\n<!-- deep -->\n\nDeep\n</details>\n</details>",
        &["S", "T", "Deep"],
        cx,
    );
}

#[gpui_kit::test]
fn a_comment_in_a_table_or_a_list_is_not_shown(cx: &mut TestAppContext) {
    hides_its_comments(
        "| a |\n|---|\n| x <!-- cell --> |\n\n- item <!-- list -->",
        &["a", "x", "item"],
        cx,
    );
}

struct PendingRow;

impl Render for PendingRow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().child(
            gargouille_ui::ItemRow::new(
                "row",
                gargouille_model::ItemType::Issue,
                gargouille_model::ItemState::Open,
                "Crash on start",
            )
            .state_label("open")
            .pending("Writing the brief"),
        )
    }
}

/// A row with work running, alone in a window: its marker, and how many frames it asks for.
fn pending_row(cx: &mut TestAppContext, reduce_motion: bool) -> usize {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
        cx.set_reduce_motion(reduce_motion);
    });
    let (_, cx) = cx.add_window_view(|_, _| PendingRow);
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        let mark = window.find((gpui_kit::ElementId::from("row"), "pending"));
        assert_eq!(mark.role(), Some(Role::ProgressIndicator));
        assert_eq!(mark.label(), Some("Writing the brief"));
        assert_eq!(
            window.find("row").label(),
            Some("Crash on start, open, Writing the brief"),
            "the work running joins the row's name"
        );
        window.simulate_next_frame(cx)
    })
}

#[gpui_kit::test]
fn a_rows_marker_turns_unless_motion_is_reduced(cx: &mut TestAppContext) {
    assert!(pending_row(cx, false) > 0, "the spinner turns");
}

#[gpui_kit::test]
fn a_rows_marker_holds_still_with_reduced_motion(cx: &mut TestAppContext) {
    assert_eq!(pending_row(cx, true), 0, "still: nothing animates");
}

struct Pending;

impl Render for Pending {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().child(gargouille_ui::Brief::pending("brief", "Writing the brief…"))
    }
}

#[gpui_kit::test]
fn a_pending_brief_says_so_once(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| Pending);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let brief = window.find("brief");
        assert_eq!(brief.role(), Some(Role::Status));
        assert_eq!(brief.label(), Some("Writing the brief…"));
        assert_eq!(
            window.find_all_by_label("Writing the brief…").len(),
            1,
            "named once: nothing inside repeats it"
        );
    });
}

/// A key down and up: gpui-kit's button acts as the key comes up.
fn press(cx: &mut gpui_kit::VisualTestContext, key: &'static str) {
    let keystroke = gpui_kit::Keystroke::parse(key).expect("a keystroke");
    cx.simulate_event(gpui_kit::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui_kit::KeyUpEvent { keystroke });
    cx.run_until_parked();
}

struct Removable {
    removed: std::rc::Rc<std::cell::Cell<usize>>,
}

impl Render for Removable {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let removed = self.removed.clone();
        div()
            .child(gargouille_ui::Tag::new("filter", "State: open").on_remove(
                "Remove the filter: state is open",
                move |_, _, _| {
                    removed.set(removed.get() + 1);
                },
            ))
            .child(gargouille_ui::Tag::new("plain", "State: open"))
            .child(
                gargouille_ui::Tag::new("small", "Open")
                    .size(gargouille_ui::tokens::ControlSize::Sm)
                    .on_remove("Remove", |_, _, _| {}),
            )
            .child(gargouille_ui::Tag::new("small-plain", "Open").size(gargouille_ui::tokens::ControlSize::Sm))
    }
}

#[gpui_kit::test]
fn a_tag_is_removed_by_its_button_and_from_the_keyboard(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let removed = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = removed.clone();
    let (_, cx) = cx.add_window_view(move |_, _| Removable { removed: count });
    cx.update(|window, cx| {
        window.render_frame(cx);
        let button = window.find("filter-remove");
        assert_eq!(button.role(), Some(Role::Button));
        assert_eq!(button.label(), Some("Remove the filter: state is open"));
        window.click("filter-remove", cx);
    });
    cx.run_until_parked();
    assert_eq!(removed.get(), 1, "a click removes it");
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.focus_next(cx);
        window.render_frame(cx);
        assert_eq!(window.find("filter-remove").focused(), Some(true), "Tab reaches it");
    });
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();
    assert_eq!(removed.get(), 2, "Backspace removes it");
    cx.simulate_keystrokes("delete");
    cx.run_until_parked();
    assert_eq!(removed.get(), 3, "Delete removes it");
    press(cx, "enter");
    assert_eq!(removed.get(), 4, "Enter removes it");
    press(cx, "space");
    cx.run_until_parked();
    assert_eq!(removed.get(), 5, "Space removes it");
    cx.simulate_keystrokes("ctrl-backspace");
    cx.run_until_parked();
    assert_eq!(removed.get(), 5, "a modified Backspace does not");
    cx.update(|window, cx| {
        window.render_frame(cx);
        let height = |id: &'static str| window.find(id).bounds().size.height;
        assert_eq!(
            height("filter"),
            height("plain"),
            "a removable tag is as tall as a plain one"
        );
        assert_eq!(height("small"), height("small-plain"), "at each size");
    });
}

struct Off {
    clicks: std::rc::Rc<std::cell::RefCell<Vec<&'static str>>>,
}

impl Render for Off {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let click = |name: &'static str| {
            let clicks = self.clicks.clone();
            move |_: &gpui_kit::ClickEvent, _: &mut Window, _: &mut gpui_kit::App| clicks.borrow_mut().push(name)
        };
        div()
            .child(
                gargouille_ui::Brief::off("off", "Briefs are off: choose a model in Settings › AI providers")
                    .on_settings("Open settings", click("settings"))
                    .on_close("Dismiss", click("close")),
            )
            .child(
                gargouille_ui::Hint::new("hint", "Sorted by your rules only")
                    .on_action("Open settings", click("hint-settings"))
                    .on_close("Dismiss", click("hint-close")),
            )
    }
}

#[gpui_kit::test]
fn briefs_off_and_the_rules_only_hint_say_so_and_act(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let clicks = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let seen = clicks.clone();
    let (_, cx) = cx.add_window_view(move |_, _| Off { clicks: seen });
    cx.update(|window, cx| {
        window.render_frame(cx);
        let off = window.find("off");
        assert_eq!(off.role(), Some(Role::Status));
        assert_eq!(
            off.label(),
            Some("Briefs are off: choose a model in Settings › AI providers")
        );
        assert_eq!(window.find("hint").role(), Some(Role::Status));
        assert_eq!(window.find("off-action").role(), Some(Role::Button));
        assert_eq!(window.find("off-close").label(), Some("Dismiss"));
        assert_eq!(
            window
                .find_all_by_label("Briefs are off: choose a model in Settings › AI providers")
                .len(),
            1,
            "named once, on the card: the hint inside is not a second status"
        );
        for id in ["off-action", "off-close", "hint-action", "hint-close"] {
            window.click(id, cx);
        }
    });
    cx.run_until_parked();
    assert_eq!(*clicks.borrow(), ["settings", "close", "hint-settings", "hint-close"]);
}

/// A hint with the issue's wording, at `width`, as the first thing under a side panel's header.
struct Notice(gargouille_ui::tokens::Width);

impl Render for Notice {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(self.0)
            .h(gargouille_ui::tokens::Typography::Md.lines(20))
            .child(
                gargouille_ui::SidePanel::new("inbox", "Inbox")
                    .header(gargouille_ui::PanelHeader::new("inbox-header", "Inbox"))
                    .notice(
                        gargouille_ui::Hint::new(
                            "hint",
                            "Sorted by your rules only: choose a model in Settings › AI providers",
                        )
                        .on_action("Open settings", |_, _, _| {})
                        .on_close("Dismiss", |_, _, _| {}),
                    ),
            )
    }
}

/// The bounds of the hint's icon, text, action and close, and of the panel's title.
fn notice_at(cx: &mut TestAppContext, width: gargouille_ui::tokens::Width) -> [gpui_kit::Bounds<gpui_kit::Pixels>; 5] {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(move |_, _| Notice(width));
    cx.update(|window, cx| {
        window.render_frame(cx);
        [
            window.find((gpui_kit::ElementId::from("hint"), "icon")).bounds(),
            window.find((gpui_kit::ElementId::from("hint"), "text")).bounds(),
            window.find("hint-action").bounds(),
            window.find("hint-close").bounds(),
            window
                .find((gpui_kit::ElementId::from("inbox-header"), "title"))
                .bounds(),
        ]
    })
}

#[gpui_kit::test]
fn a_narrow_hint_gives_its_text_the_width_and_puts_its_action_under_it(cx: &mut TestAppContext) {
    let [icon, text, action, close, title] = notice_at(cx, gargouille_ui::tokens::Width::Side);
    assert!(
        action.top() >= text.bottom(),
        "the action goes under the text: {action:?} {text:?}"
    );
    assert_eq!(icon.top(), text.top(), "the icon on the text's first line");
    assert!(close.top() <= text.top(), "the close stays on the first line");
    assert_eq!(
        icon.left(),
        title.left(),
        "one leading edge for the panel's title and its notice"
    );
}

#[gpui_kit::test]
fn a_wide_hint_is_one_line(cx: &mut TestAppContext) {
    let [icon, text, action, _, _] = notice_at(cx, gargouille_ui::tokens::Width::Page);
    assert!(action.left() >= text.right(), "the action beside the text");
    assert!(
        action.top() <= text.top() && action.bottom() >= text.bottom(),
        "on one line"
    );
    assert_eq!(icon.top(), text.top());
}

/// A brief rated by its reader, whose 👎 asks what was wrong: what each button tells its owner.
struct Rated {
    field: gpui_kit::Entity<gargouille_ui::TextareaState>,
    told: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
}

impl Render for Rated {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let tell = |what: &'static str| {
            let told = self.told.clone();
            move |_: &gpui_kit::ClickEvent, _: &mut Window, _: &mut gpui_kit::App| told.borrow_mut().push(what.into())
        };
        let told = self.told.clone();
        div().size_full().child(
            gargouille_ui::Brief::new("brief", "Claude", "Your approval was reset by a new commit")
                .rating("Good brief", "Bad brief", tell("up"), tell("down"))
                .what_was_wrong(gargouille_ui::WhatWasWrong::new(
                    &self.field,
                    gargouille_ui::WhatWasWrongLabels {
                        title: "What was wrong?".into(),
                        field: "What was wrong".into(),
                        send: "Send".into(),
                        skip: "Skip".into(),
                    },
                    move |text, _, _| told.borrow_mut().push(format!("sent: {text}")),
                )),
        )
    }
}

fn part(id: &'static str, part: &'static str) -> gpui_kit::ElementId {
    (gpui_kit::ElementId::from(id), part).into()
}

fn rated(cx: &mut TestAppContext) -> (gpui_kit::Entity<Rated>, &mut gpui_kit::VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| Rated {
        field: cx.new(|cx| gargouille_ui::TextareaState::new(window, cx)),
        told: std::rc::Rc::default(),
    });
    cx.run_until_parked();
    (view, cx)
}

fn click_on(cx: &mut gpui_kit::VisualTestContext, id: gpui_kit::ElementId) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    });
    cx.run_until_parked();
}

/// Whether the question is shown, and whether Send can be pressed.
fn asked(cx: &mut gpui_kit::VisualTestContext) -> Option<bool> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.try_find(part("brief", "wrong")).map(|form| {
            assert_eq!(form.role(), Some(Role::Form));
            assert_eq!(form.label(), Some("What was wrong?"));
            window.find(part("brief", "wrong-send")).disabled() != Some(true)
        })
    })
}

#[gpui_kit::test]
fn a_thumbs_down_asks_what_was_wrong_and_gives_the_answer(cx: &mut TestAppContext) {
    let (view, cx) = rated(cx);
    let told = cx.read(|cx| view.read(cx).told.clone());
    assert_eq!(asked(cx), None, "nothing is asked before 👎");
    click_on(cx, part("brief", "down"));
    assert_eq!(*told.borrow(), ["down"], "the 👎 counts at once, answered or not");
    assert_eq!(asked(cx), Some(false), "asked; nothing to send yet");
    let field = cx.update(|window, cx| {
        window.render_frame(cx);
        window.find_by_label("What was wrong").bounds().center()
    });
    cx.simulate_click(field, gpui_kit::Modifiers::none());
    cx.simulate_input("It missed the new commit");
    assert_eq!(asked(cx), Some(true), "something to send");
    click_on(cx, part("brief", "wrong-send"));
    assert_eq!(*told.borrow(), ["down", "sent: It missed the new commit"]);
    assert_eq!(asked(cx), None, "sent, it closes");
}

#[gpui_kit::test]
fn skipping_the_question_sends_nothing(cx: &mut TestAppContext) {
    let (view, cx) = rated(cx);
    let told = cx.read(|cx| view.read(cx).told.clone());
    click_on(cx, part("brief", "down"));
    click_on(cx, part("brief", "wrong-skip"));
    assert_eq!(*told.borrow(), ["down"], "skipped: the 👎 alone");
    assert_eq!(asked(cx), None, "skipped, it closes");
    click_on(cx, part("brief", "up"));
    assert_eq!(*told.borrow(), ["down", "up"]);
    assert_eq!(asked(cx), None, "👍 asks nothing");
}

#[gpui_kit::test]
fn the_question_is_reached_from_the_keyboard(cx: &mut TestAppContext) {
    let (view, cx) = rated(cx);
    let told = cx.read(|cx| view.read(cx).told.clone());
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.focus_next(cx);
        window.render_frame(cx);
        window.focus_next(cx);
        window.render_frame(cx);
        assert_eq!(
            window.find(part("brief", "down")).focused(),
            Some(true),
            "Tab reaches 👎"
        );
    });
    press(cx, "enter");
    assert_eq!(*told.borrow(), ["down"]);
    assert_eq!(asked(cx), Some(false), "Enter on 👎 asks");
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find_by_label("What was wrong").focused(),
            Some(true),
            "the field has the focus, to type at once"
        );
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(asked(cx), None, "Escape closes it");
    let down_focused = |cx: &mut gpui_kit::VisualTestContext| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.find(part("brief", "down")).focused()
        })
    };
    assert_eq!(down_focused(cx), Some(true), "the focus is back on 👎");
}

#[gpui_kit::test]
fn the_answer_is_sent_from_the_keyboard(cx: &mut TestAppContext) {
    let (view, cx) = rated(cx);
    let told = cx.read(|cx| view.read(cx).told.clone());
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.focus_next(cx);
        window.render_frame(cx);
        window.focus_next(cx);
    });
    press(cx, "enter");
    cx.simulate_input("  It missed the rename\n");
    let field_focused = |cx: &mut gpui_kit::VisualTestContext| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.find_by_label("What was wrong").focused()
        })
    };
    cx.simulate_keystrokes("shift-tab");
    cx.run_until_parked();
    assert_eq!(
        field_focused(cx),
        Some(false),
        "Shift+Tab leaves the field, nothing indented"
    );
    let field = cx.update(|window, cx| {
        window.render_frame(cx);
        window.find_by_label("What was wrong").bounds().center()
    });
    cx.simulate_click(field, gpui_kit::Modifiers::none());
    assert_eq!(field_focused(cx), Some(true));
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find(part("brief", "wrong-skip")).focused(),
            Some(true),
            "Tab leaves the field for Skip"
        );
    });
    // Ctrl+Enter, or Cmd+Enter on macOS.
    let mut send = gpui_kit::Keystroke::parse("enter").expect("a keystroke");
    send.modifiers = cx.update(|_, cx| gpui_kit::Modifiers::secondary_key(cx));
    cx.simulate_event(gpui_kit::KeyDownEvent {
        keystroke: send,
        is_held: false,
        prefer_character_input: false,
    });
    cx.run_until_parked();
    assert_eq!(
        *told.borrow(),
        ["down", "sent: It missed the rename"],
        "Ctrl+Enter sends it, trimmed"
    );
    assert_eq!(asked(cx), None, "sent, it closes");
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find(part("brief", "down")).focused(),
            Some(true),
            "the focus is back on 👎"
        );
    });
}

/// Two linked items between two buttons, each with its checks always shown and "Open in the
/// browser" shown on hover and focus; a click on a row or on the button is counted.
struct Hovered {
    opened: std::rc::Rc<std::cell::Cell<usize>>,
    browsed: std::rc::Rc<std::cell::Cell<usize>>,
}

impl Render for Hovered {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mark = || {
            gargouille_ui::ItemMark::new(
                gargouille_model::ItemType::PullRequest,
                gargouille_model::ItemState::Open,
                gargouille_ui::samples::GITHUB,
            )
        };
        let row = |id: &'static str, reference: &'static str| {
            let (opened, browsed) = (self.opened.clone(), self.browsed.clone());
            gargouille_ui::LinkedItem::new(id, mark(), reference, "Bump tar from 8.1.4 to 8.1.5")
                .on_click(move |_, _, _| opened.set(opened.get() + 1))
                .action(gargouille_ui::Label::new("Checks passed").id(format!("{id}-checks")))
                .hover_action(
                    gargouille_ui::Button::icon(
                        format!("{id}-browse"),
                        IconName::ExternalLink,
                        format!("Open {reference} in the browser"),
                    )
                    .on_click(move |_, _, _| browsed.set(browsed.get() + 1)),
                )
                .context_menu(|_, _| gargouille_ui::Menu::new().item(gargouille_ui::MenuItem::new("Open in a new tab")))
                .hover_action(gargouille_ui::DropdownMenu::new(
                    gargouille_ui::Button::icon(
                        format!("{id}-more"),
                        IconName::Ellipsis,
                        format!("More on {reference}"),
                    ),
                    |_, _| gargouille_ui::Menu::new().item(gargouille_ui::MenuItem::new("Copy link")),
                ))
        };
        div()
            .size_full()
            // Away from the window's corner, where the pointer rests: not hovered.
            .pt(gargouille_ui::tokens::Space::Xxl)
            .child(gargouille_ui::Button::new("before", "Before"))
            .child(
                gargouille_ui::ItemGroup::new("linked", "Linked items")
                    .item(row("first", "podman-desktop/podman-desktop#20522"))
                    .item(row("second", "podman-desktop/podman-desktop#20523")),
            )
            .child(gargouille_ui::Button::new("after", "After"))
    }
}

/// Two rows with hover actions in a window, and the counts of their clicks: rows opened,
/// "Open in the browser" pressed.
fn hovered(
    cx: &mut TestAppContext,
) -> (
    &mut gpui_kit::VisualTestContext,
    std::rc::Rc<std::cell::Cell<usize>>,
    std::rc::Rc<std::cell::Cell<usize>>,
) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (opened, browsed) = (std::rc::Rc::default(), std::rc::Rc::<std::cell::Cell<usize>>::default());
    let (_, window) = cx.add_window_view(|_, _| Hovered {
        opened: std::rc::Rc::clone(&opened),
        browsed: browsed.clone(),
    });
    (window, opened, browsed)
}

/// Whether the hover actions of `row` show (their place is there either way).
fn shown(cx: &mut gpui_kit::VisualTestContext, row: &'static str) -> bool {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.find((gpui_kit::ElementId::from(row), "hover-actions")).visible()
    })
}

/// Tab, from where the focus is.
fn tab(cx: &mut gpui_kit::VisualTestContext) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.focus_next(cx);
    });
    cx.run_until_parked();
}

/// Whether the element `id` has the focus.
fn focused(cx: &mut gpui_kit::VisualTestContext, id: &'static str) -> bool {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.find(id).focused() == Some(true)
    })
}

#[gpui_kit::test]
fn a_linked_items_hover_action_shows_on_hover_in_the_room_kept(cx: &mut TestAppContext) {
    let (cx, _, _) = hovered(cx);
    let first = cx.update(|window, cx| {
        window.render_frame(cx);
        window.find("first").bounds()
    });
    let width = cx.update(|window, cx| {
        window.render_frame(cx);
        window.find("first-browse").bounds().size.width
    });
    assert!(!shown(cx, "first"), "hidden at rest");
    assert!(
        cx.update(|window, _| window.find((gpui_kit::ElementId::from("first"), "actions")).visible()),
        "its other actions always show"
    );

    // Hover shows it, in the room kept for it: nothing moves.
    cx.simulate_mouse_move(first.center(), None, gpui_kit::Modifiers::default());
    assert!(shown(cx, "first"), "hover shows it");
    assert!(!shown(cx, "second"), "only on the row hovered");
    let after = cx.update(|window, cx| {
        window.render_frame(cx);
        (
            window.find("first").bounds(),
            window.find("first-browse").bounds().size.width,
        )
    });
    assert_eq!(after, (first, width), "no layout shift");
    cx.simulate_mouse_move(gpui_kit::Point::default(), None, gpui_kit::Modifiers::default());
    assert!(!shown(cx, "first"), "hidden again when the pointer leaves");
}

#[gpui_kit::test]
fn tab_reaches_the_hover_actions_of_the_row_the_keyboard_is_on_only(cx: &mut TestAppContext) {
    let (cx, opened, browsed) = hovered(cx);
    // The keyboard: Tab to the list (its first row), Down to the second; that row's buttons
    // show and are the only ones Tab stops on: Tab goes to them, not to the first row's.
    // Enter on one is its own: the row does not open.
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.focus_next(cx);
        window.render_frame(cx);
        window.focus_next(cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("linked").focused(), Some(true), "Tab reaches the list");
    });
    gargouille_ui::test_support::press(cx, "down");
    assert!(shown(cx, "second"), "the keyboard on the second row shows its buttons");
    assert!(!shown(cx, "first"), "and no more the first's");
    tab(cx);
    assert!(focused(cx, "second-browse"), "Tab goes to the row the keys are on");
    assert!(shown(cx, "second"), "the focus on it keeps them shown");
    tab(cx);
    assert!(focused(cx, "second-more"), "then its menu");
    tab(cx);
    assert!(focused(cx, "after"), "then out: no hidden stop of another row");
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.focus_prev(cx);
    });
    cx.run_until_parked();
    assert!(
        focused(cx, "linked"),
        "Shift+Tab comes back to the list, its keys on the row"
    );
    tab(cx);
    assert!(focused(cx, "second-browse"), "and Tab into that row again");
    gargouille_ui::test_support::press(cx, "enter");
    assert_eq!(
        (browsed.get(), opened.get()),
        (1, 0),
        "Enter is the button's, not the row's"
    );
}

#[gpui_kit::test]
fn a_rows_open_menu_keeps_its_hover_actions_shown(cx: &mut TestAppContext) {
    let (cx, _, _) = hovered(cx);
    // Its right-click menu open, they stay, the pointer gone: nothing else holds them.
    cx.update(|window, cx| window.blur(cx));
    assert!(!shown(cx, "first"), "no focus, no pointer: hidden");
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.right_click("first", cx);
    });
    cx.run_until_parked();
    cx.simulate_mouse_move(gpui_kit::Point::default(), None, gpui_kit::Modifiers::default());
    assert!(entry_shows(cx, "Open in a new tab"), "the row's menu is open");
    assert!(shown(cx, "first"), "its right-click menu open, they stay");
    cx.simulate_keystrokes("escape");
    assert!(!entry_shows(cx, "Open in a new tab"), "Escape closes it");
    assert!(focused(cx, "first"), "the focus back on the row");
    assert!(shown(cx, "first"), "which keeps them shown");

    // Its own menu open, they stay, the pointer gone: nothing else holds them.
    cx.update(|window, cx| window.blur(cx));
    assert!(!shown(cx, "first"), "no focus, no pointer: hidden");
    let more = cx.update(|window, cx| {
        window.render_frame(cx);
        window.find("first-more").bounds().center()
    });
    cx.simulate_click(more, gpui_kit::Modifiers::default());
    cx.run_until_parked();
    cx.simulate_mouse_move(gpui_kit::Point::default(), None, gpui_kit::Modifiers::default());
    assert!(entry_shows(cx, "Copy link"), "the ⋯ menu is open");
    assert!(shown(cx, "first"), "its ⋯ menu open, they stay");
}

/// Whether the menu entry `label` is drawn.
fn entry_shows(cx: &mut gpui_kit::VisualTestContext, label: &str) -> bool {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        window
            .find_all_by_label(label)
            .iter()
            .any(|entry| entry.role() == Some(Role::MenuItem))
    })
}

struct FailedRow;

impl Render for FailedRow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().child(
            gargouille_ui::ItemRow::new(
                "row",
                gargouille_model::ItemType::Issue,
                gargouille_model::ItemState::Open,
                "Crash on start",
            )
            .state_label("open")
            .pending("Writing the brief")
            .failed("The brief failed"),
        )
    }
}

#[gpui_kit::test]
fn a_rows_failed_marker_is_named_and_replaces_the_spinner(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| FailedRow);
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        let mark = window.find((gpui_kit::ElementId::from("row"), "failed"));
        assert_eq!(mark.role(), Some(Role::Image));
        assert_eq!(mark.label(), Some("The brief failed"));
        assert!(
            window.try_find((gpui_kit::ElementId::from("row"), "pending")).is_none(),
            "failed replaces the spinner: the last one given wins"
        );
        assert_eq!(
            window.find("row").label(),
            Some("Crash on start, open, The brief failed"),
            "the failure joins the row's name"
        );
    });
}

struct RetriedRow;

impl Render for RetriedRow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().child(
            gargouille_ui::ItemRow::new(
                "row",
                gargouille_model::ItemType::Issue,
                gargouille_model::ItemState::Open,
                "Crash on start",
            )
            .state_label("open")
            .failed("The brief failed")
            .pending("Writing the brief"),
        )
    }
}

#[gpui_kit::test]
fn a_row_written_again_after_failing_shows_the_spinner(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| RetriedRow);
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find((gpui_kit::ElementId::from("row"), "pending")).label(),
            Some("Writing the brief")
        );
        assert!(
            window.try_find((gpui_kit::ElementId::from("row"), "failed")).is_none(),
            "the last one given wins"
        );
        assert_eq!(
            window.find("row").label(),
            Some("Crash on start, open, Writing the brief")
        );
    });
}

struct Failed {
    retried: std::rc::Rc<std::cell::Cell<usize>>,
}

impl Render for Failed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let retried = self.retried.clone();
        div().child(
            gargouille_ui::Brief::failed("brief", "The brief couldn't be written")
                .on_retry("Retry", move |_, _, _| retried.set(retried.get() + 1)),
        )
    }
}

#[gpui_kit::test]
fn a_failed_brief_says_so_once_and_retries(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let retried = std::rc::Rc::new(std::cell::Cell::new(0));
    let seen = retried.clone();
    let (_, cx) = cx.add_window_view(move |_, _| Failed { retried: seen });
    cx.update(|window, cx| {
        window.render_frame(cx);
        let brief = window.find("brief");
        assert_eq!(brief.role(), Some(Role::Status));
        assert_eq!(brief.label(), Some("The brief couldn't be written"));
        assert_eq!(
            window.find_all_by_label("The brief couldn't be written").len(),
            1,
            "named once, on the card"
        );
        let retry = window.find("brief-action");
        assert_eq!(retry.role(), Some(Role::Button));
        assert_eq!(retry.label(), Some("Retry"));
        window.click("brief-action", cx);
    });
    cx.run_until_parked();
    assert_eq!(retried.get(), 1, "Retry is its owner's");
}

/// A linked item whose reference is longer than its row, with "Open in the browser" and ⋯ shown
/// on hover and focus, after a button; another cut row after it. `escapes` counts the Escapes
/// that reach the window's root.
#[derive(Default)]
struct LongReference {
    escapes: std::rc::Rc<std::cell::Cell<usize>>,
}

/// The reference of [`LongReference`]: real and public, too long for the row.
const LONG_REFERENCE: &str = "podman-desktop/extension-kubernetes-dashboard#1633";

impl Render for LongReference {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mark = gargouille_ui::ItemMark::new(
            gargouille_model::ItemType::PullRequest,
            gargouille_model::ItemState::Merged,
            gargouille_ui::samples::GITHUB,
        );
        let escapes = self.escapes.clone();
        div()
            .size_full()
            .on_key_down(move |event: &gpui_kit::KeyDownEvent, _, _| {
                if event.keystroke.key == "escape" {
                    escapes.set(escapes.get() + 1);
                }
            })
            // At the window's foot, away from its corner where the pointer rests (not hovered),
            // with room above for a tooltip.
            .flex()
            .flex_col()
            .justify_end()
            .child(gargouille_ui::Button::new("before", "Before"))
            .child(
                gargouille_ui::ItemGroup::new("linked", "Linked items")
                    .w(gargouille_ui::tokens::Width::Sidebar)
                    .item(
                        gargouille_ui::LinkedItem::new(
                            "long",
                            mark,
                            LONG_REFERENCE,
                            "build(deps): Bump cronstrue from 3.64.0 to 3.66.0",
                        )
                        .on_click(|_, _, _| {})
                        .hover_action(gargouille_ui::Button::icon(
                            "long-browse",
                            IconName::ExternalLink,
                            "Open in the browser",
                        ))
                        .hover_action(gargouille_ui::Button::icon(
                            "long-more",
                            IconName::Ellipsis,
                            "More",
                        )),
                    )
                    .item(
                        gargouille_ui::LinkedItem::new(
                            "next",
                            gargouille_ui::ItemMark::new(
                                gargouille_model::ItemType::PullRequest,
                                gargouille_model::ItemState::Merged,
                                gargouille_ui::samples::GITHUB,
                            ),
                            "podman-desktop/extension-kubernetes-dashboard#1634",
                            "chore(eslint): remove prefer-promise-reject-errors, now in the shared config",
                        )
                        .on_click(|_, _, _| {}),
                    ),
            )
    }
}

/// The right edge of the reference of the row `long` and the left edge of its actions.
fn reference_and_actions(cx: &mut gpui_kit::VisualTestContext) -> (gpui_kit::Pixels, gpui_kit::Pixels) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        (
            window
                .find((gpui_kit::ElementId::from("long"), "reference"))
                .bounds()
                .right(),
            window
                .find((gpui_kit::ElementId::from("long"), "actions"))
                .bounds()
                .left(),
        )
    })
}

#[gpui_kit::test]
fn a_long_reference_is_cut_before_the_rows_actions(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| LongReference::default());
    let (reference, actions) = reference_and_actions(cx);
    assert!(
        reference <= actions,
        "at rest, the reference ends before the room of the actions"
    );

    let row = cx.update(|window, cx| {
        window.render_frame(cx);
        window.find("long").bounds()
    });
    cx.simulate_mouse_move(row.center(), None, gpui_kit::Modifiers::default());
    assert!(shown(cx, "long"), "hover shows the actions");
    let (reference, actions) = reference_and_actions(cx);
    assert!(reference <= actions, "hovered, the actions are not drawn over it");
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(
            window
                .find("long")
                .label()
                .is_some_and(|name| name.starts_with(LONG_REFERENCE)),
            "its accessible name says it whole"
        );
    });
}

struct NothingOpen;

impl Render for NothingOpen {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let keys = |key: &'static str| gpui_kit::Keystroke::parse(key).expect("a keystroke");
        div().size_full().child(
            gargouille_ui::Empty::new("empty", gargouille_ui::IconName::Inbox, "Nothing open")
                .description("Open an item, or start a session.")
                .shortcut("Inbox", keys("ctrl-1"))
                .shortcut("Settings", keys("ctrl-,")),
        )
    }
}

#[gpui_kit::test]
fn an_empty_places_shortcuts_are_a_list_of_named_hints_not_tab_stops(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| NothingOpen);
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find((gpui_kit::ElementId::from("empty"), "shortcuts")).role(),
            Some(Role::List)
        );
        let (inbox, settings) = (window.find("empty-shortcut-0"), window.find("empty-shortcut-1"));
        assert_eq!(inbox.role(), Some(Role::ListItem));
        let format = |key: &'static str| {
            gpui_kit::component::kbd::Kbd::format(&gpui_kit::Keystroke::parse(key).expect("a keystroke"))
        };
        assert_eq!(
            inbox.label().map(str::to_owned),
            Some(format!("Inbox, {}", format("ctrl-1")))
        );
        assert_eq!(
            settings.label().map(str::to_owned),
            Some(format!("Settings, {}", format("ctrl-,")))
        );
        #[cfg(not(target_os = "macos"))]
        assert_eq!(settings.label(), Some("Settings, Ctrl+,"));
        // One block: the keys line up at its end.
        let keys = |row: &'static str| window.find((gpui_kit::ElementId::from(row), "keys")).bounds();
        assert_eq!(keys("empty-shortcut-0").right(), keys("empty-shortcut-1").right());
        assert!(
            keys("empty-shortcut-0").left() > inbox.bounds().left(),
            "the keys after the label"
        );
        // As wide as its rows, centred in the empty place, under its text.
        let (block, empty) = (
            window.find((gpui_kit::ElementId::from("empty"), "shortcuts")).bounds(),
            window.find("empty").bounds(),
        );
        assert!(block.size.width < empty.size.width / 2., "fits its rows: {block:?}");
        assert!(
            f32::from(block.center().x - empty.center().x).abs() <= 1.,
            "centred: {block:?} {empty:?}"
        );
        window.focus_next(cx);
        assert!(window.focused(cx).is_none(), "hints, not tab stops");
    });
}

/// A long branch, a long address and a short value, in a list 360 pixels wide (a hover card's
/// width).
struct NarrowFacts;

const BRANCH: &str = "dependabot/npm_and_yarn/packages/renderer/containers-engine-bindings-12.3.4";
const LINK: &str = "https://github.com/podman-desktop/podman-desktop/pull/20501";

impl Render for NarrowFacts {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(gargouille_ui::tokens::Width::HoverCard).child(
            gargouille_ui::DescriptionList::new("facts", "Details")
                .item("Branch", BRANCH)
                .item("Link", LINK)
                .item("State", "Open"),
        )
    }
}

#[gpui_kit::test]
fn a_long_text_value_wraps_inside_its_column(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| NarrowFacts);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let list = window.find("facts").bounds();
        let term = window.find("facts-name-0").bounds();
        let short = window.find("facts-value-2").bounds();
        for (index, text) in [BRANCH, LINK, "Open"].into_iter().enumerate() {
            // The text drawn, not only its box, lies inside the list.
            let id = gpui_kit::ElementId::Name(format!("facts-value-{index}").into());
            let drawn = window.find((id.clone(), "text")).bounds();
            assert!(
                drawn.left() >= list.left() && drawn.right() <= list.right() && drawn.bottom() <= list.bottom(),
                "{text}: {drawn:?} runs past the list at {list:?}"
            );
            // Its name stays the whole value.
            assert_eq!(window.find(id).label(), Some(text));
        }
        let branch = window.find("facts-value-0").bounds();
        assert!(
            branch.size.height > short.size.height * 1.5,
            "the branch wraps onto more lines: {branch:?} vs {short:?}"
        );
        // The names keep their column, each beside its value's first line.
        assert!(term.right() <= branch.left(), "{term:?} {branch:?}");
        // The middle of the name and of the branch's first line (a line as high as a short
        // value's text) meet.
        let name = window.find("facts-name-0").bounds();
        let first = window
            .find((gpui_kit::ElementId::from("facts-value-0"), "text"))
            .bounds();
        let line = window
            .find((gpui_kit::ElementId::from("facts-value-2"), "text"))
            .bounds();
        let (name_middle, first_middle) = (name.top() + name.size.height / 2., first.top() + line.size.height / 2.);
        assert!(
            f32::from(name_middle - first_middle).abs() <= 1.,
            "{name:?} beside {first:?}"
        );
    });
}

/// Whether the tooltip `tip` is drawn, once the frames asked for are.
fn tip_shows(cx: &mut gpui_kit::VisualTestContext, tip: &'static str) -> bool {
    cx.run_until_parked();
    cx.update(|window, _| window.try_find(tip).is_some())
}

#[gpui_kit::test]
fn a_cut_linked_row_shows_what_it_says_to_the_keyboard_over_it_until_escape(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let fixture = LongReference::default();
    let escapes = fixture.escapes.clone();
    let (_, cx) = cx.add_window_view(move |_, _| fixture);
    assert!(!tip_shows(cx, "long-title-tip"), "no tooltip at rest");
    tab(cx);
    tab(cx);
    assert!(focused(cx, "linked"), "Tab reaches the list, its keys on the row");
    // Home: a key, the keys stay on the first row.
    gargouille_ui::test_support::press(cx, "home");
    assert!(
        tip_shows(cx, "long-title-tip"),
        "the keyboard on the cut row shows its tooltip"
    );
    cx.update(|window, _| {
        let (tip, row, next) = (
            window.find("long-title-tip").bounds(),
            window.find("long").bounds(),
            window.find("next").bounds(),
        );
        // Within the half pixel the window snaps a tooltip to, pushed in from its edge.
        assert!(
            tip.bottom() <= row.top() + gpui_kit::Pixels::from(1.),
            "over the row: {tip:?} {row:?}"
        );
        assert!(tip.bottom() <= next.top(), "covering none of the rows after it");
        assert!(
            painted(window)
                .iter()
                .any(|text| text.starts_with(LONG_REFERENCE) && text.contains("Bump cronstrue")),
            "it says the reference and the title whole"
        );
    });
    cx.simulate_keystrokes("escape");
    assert!(!tip_shows(cx, "long-title-tip"), "Escape hides it");
    assert!(focused(cx, "linked"), "the focus stays");
    assert_eq!(escapes.get(), 0, "and goes no further");
    // No tooltip shows: Escape is no longer the tooltip's.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(escapes.get(), 1, "with none shown, Escape goes on");
    // The keys move: the next cut row shows its own.
    gargouille_ui::test_support::press(cx, "down");
    assert!(tip_shows(cx, "next-title-tip"), "the next cut row shows its tooltip");
    assert!(!tip_shows(cx, "long-title-tip"), "one at a time");
    cx.update(|window, cx| window.blur(cx));
    assert!(!tip_shows(cx, "next-title-tip"), "none once the keyboard leaves");
}

#[gpui_kit::test]
fn a_click_on_a_cut_linked_row_shows_no_tooltip(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| LongReference::default());
    cx.run_until_parked();
    let at = cx.update(|window, _| window.find("next").bounds().center());
    cx.simulate_click(at, gpui_kit::Modifiers::default());
    assert!(focused(cx, "linked"), "the click gives the list the focus");
    assert!(
        !tip_shows(cx, "next-title-tip"),
        "the pointer's tooltip is the hover one, not this"
    );
}

#[gpui_kit::test]
fn a_linked_row_that_fits_has_no_tooltip(cx: &mut TestAppContext) {
    let (cx, _, _) = hovered(cx);
    tab(cx);
    tab(cx);
    gargouille_ui::test_support::press(cx, "down");
    assert!(shown(cx, "second"), "the keyboard is on the second row");
    assert!(!tip_shows(cx, "second-title-tip"), "it fits: no tooltip");
}

/// A setting whose value is longer than its half of a narrow row, clickable in a list, at the
/// window's foot.
struct LongValue;

/// The value of [`LongValue`].
const LONG_VALUE: &str = "~/.local/share/gargouille/clones/podman-desktop";

impl Render for LongValue {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().flex().flex_col().justify_end().child(
            gargouille_ui::ItemGroup::new("settings", "Settings")
                .w(gargouille_ui::tokens::Width::Sidebar)
                .item(
                    gargouille_ui::Item::new("path")
                        .size(gargouille_ui::ItemSize::Xs)
                        .title("Clones")
                        .value(LONG_VALUE)
                        .on_click(|_, _, _| {}),
                ),
        )
    }
}

#[gpui_kit::test]
fn a_cut_value_shows_whole_to_the_keyboard(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| LongValue);
    assert!(!tip_shows(cx, "path-value-tip"), "no tooltip at rest");
    tab(cx);
    gargouille_ui::test_support::press(cx, "down");
    assert!(
        tip_shows(cx, "path-value-tip"),
        "the keyboard on its row shows the whole value"
    );
    cx.update(|window, _| {
        let (tip, row) = (window.find("path-value-tip").bounds(), window.find("path").bounds());
        assert!(
            tip.bottom() <= row.top() + gpui_kit::Pixels::from(1.),
            "over the row: {tip:?} {row:?}"
        );
        assert!(
            painted(window).iter().any(|text| text == LONG_VALUE),
            "it says the value whole"
        );
    });
}

#[gpui_kit::test]
fn a_diff_of_a_lock_file_is_highlighted_as_toml(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        let patch = "diff --git a/Cargo.lock b/Cargo.lock\n--- a/Cargo.lock\n+++ b/Cargo.lock\n@@ -1 +1 @@\n-version = 3\n+version = 4\n";
        let state = gargouille_ui::Diff::state(patch, cx);
        let languages: Vec<String> = state
            .read(cx)
            .files()
            .iter()
            .map(|file| file.language().to_string())
            .collect();
        assert_eq!(languages, ["toml"]);
    });
}

/// A label longer than its line, and a short one, wrapping in a column the side panel's
/// narrowest wide, their tooltips shown as hover does; and the short one alone, unconstrained.
struct NarrowLabels;

const LONG_LABEL: &str = "kind/a-very-long-label-name-without-any-space-in-it-at-all";

impl Render for NarrowLabels {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("labels")
                    .test_support()
                    .w(gargouille_ui::tokens::Width::Sidebar)
                    .flex()
                    .flex_wrap()
                    .child(gargouille_ui::LabelTag::new("long", LONG_LABEL, gpui_kit::Hsla::default()).show_tip(true))
                    .child(gargouille_ui::LabelTag::new("bug", "kind/bug", gpui_kit::Hsla::default()).show_tip(true)),
            )
            .child(div().flex().child(gargouille_ui::LabelTag::new(
                "free",
                "kind/bug",
                gpui_kit::Hsla::default(),
            )))
    }
}

#[gpui_kit::test]
fn a_label_longer_than_its_line_is_cut_inside_it(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| NarrowLabels);
    // The tooltip shows from the frame after the one that measures the cut.
    for _ in 0..2 {
        cx.run_until_parked();
        cx.update(|window, cx| window.render_frame(cx));
    }
    cx.update(|window, _| {
        let part = |id: &'static str, part: &'static str| window.find((gpui_kit::ElementId::from(id), part)).bounds();
        let line = window.find("labels").bounds();
        let (chip, name) = (window.find("long").bounds(), part("long", "name"));
        assert!(
            chip.right() <= line.right(),
            "the chip {chip:?} runs past its line {line:?}"
        );
        assert!(
            name.right() <= chip.right(),
            "the name {name:?} runs past its chip {chip:?}"
        );
        // Cut on its one line, not wrapped.
        let short = part("bug", "name");
        assert_eq!(name.size.height, short.size.height, "the long name stays on one line");
        // Said whole, though cut, and in its tooltip.
        assert_eq!(window.find("long").label(), Some(LONG_LABEL));
        let tip = gpui_kit::ElementId::from("long-tip");
        let said: Vec<String> = gpui_kit::base::test_support::texts(window)
            .into_iter()
            .filter(|text| text.path().contains(&tip))
            .map(|text| text.text().to_owned())
            .collect();
        assert!(
            !said.is_empty() && said.iter().all(|text| text == LONG_LABEL),
            "a cut label's tooltip says it whole: {said:?}"
        );
        // A short one is drawn whole, as wide as alone, with no tooltip.
        let (bug, free) = (window.find("bug").bounds(), window.find("free").bounds());
        assert_eq!(bug.size.width, free.size.width, "the short label is not cut");
        assert!(window.try_find("bug-tip").is_none(), "a whole label has no tooltip");
    });
}

/// Linked items of every kind: titled, untitled, loading, with an action, a suggestion with its
/// two buttons.
struct EveryLink;

impl Render for EveryLink {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mark = || {
            gargouille_ui::ItemMark::new(
                gargouille_model::ItemType::Issue,
                gargouille_model::ItemState::Open,
                gargouille_ui::samples::GITHUB,
            )
        };
        div().w(gargouille_ui::tokens::Width::Margin).child(
            gargouille_ui::LinkedItems::new("every", "Linked")
                .item(
                    gargouille_ui::LinkedItem::new("titled", mark(), "acme/widget#1", "Crash on start")
                        .relation("fixes"),
                )
                .item(gargouille_ui::LinkedItem::untitled("loading", mark(), "acme/widget#2").loading("Loading"))
                .item(
                    gargouille_ui::LinkedItem::new("acting", mark(), "acme/widget#3", "Flaky test").action(
                        gargouille_ui::Button::new("acting-rerun", "Rerun")
                            .size(gargouille_ui::tokens::ControlSize::Sm),
                    ),
                )
                .suggested(
                    "Suggested",
                    [
                        gargouille_ui::LinkedItem::new("offered", mark(), "acme/widget#4", "Found in the session")
                            .suggestion(
                                "Link acme/widget#4",
                                |_, _, _| {},
                                "Dismiss acme/widget#4",
                                |_, _, _| {},
                            ),
                    ],
                ),
        )
    }
}

#[gpui_kit::test]
fn every_linked_row_is_one_row_of_the_density_high_its_controls_inside(cx: &mut TestAppContext) {
    use gargouille_ui::theme::{MAX_TEXT_SIZE, MIN_TEXT_SIZE, set_text_size};
    use gargouille_ui::tokens::{ControlSize, Density, Row, base_font_size};
    use gpui_kit::{ElementId, Pixels};
    let named = |id: &'static str, part: &'static str| ElementId::from((ElementId::from(id), part));
    for size in [
        Pixels::from(MIN_TEXT_SIZE),
        base_font_size(),
        Pixels::from(MAX_TEXT_SIZE),
    ] {
        for density in [Density::Compact, Density::Comfortable] {
            cx.update(|cx| {
                gpui_kit::init(cx);
                gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
                gargouille_ui::tokens::set_density(density, cx);
                set_text_size(size, cx);
            });
            let (_, window) = cx.add_window_view(|_, _| EveryLink);
            window.update(|window, cx| {
                window.render_frame(cx);
                let rem = window.rem_size();
                let row = density.row_height(Row::OneLine).to_pixels(rem);
                let at = format!("at {size:?}, {density:?}");
                // The row less its border holds a small control: what a row's controls are.
                assert!(
                    row - Pixels::from(2.) >= ControlSize::Sm.height().to_pixels(rem),
                    "a row {at} holds a small control"
                );
                for (id, controls) in [
                    ("titled", vec![]),
                    ("loading", vec![named("loading", "spinner")]),
                    ("acting", vec![ElementId::from("acting-rerun")]),
                    ("offered", vec![named("offered", "link"), named("offered", "dismiss")]),
                ] {
                    let bounds = window.find(id).bounds();
                    // To the layout's rounding, half a pixel.
                    assert!(
                        (f32::from(bounds.size.height) - f32::from(row)).abs() <= 0.5,
                        "{id} {at}: {:?}, a row is {row:?}",
                        bounds.size.height
                    );
                    for control in controls {
                        let inner = window.find(control.clone()).bounds();
                        assert!(
                            inner.top() >= bounds.top() + Pixels::from(0.5)
                                && inner.bottom() <= bounds.bottom() - Pixels::from(0.5),
                            "{control:?} {at} inside its row, within its border: {inner:?} in {bounds:?}"
                        );
                    }
                }
            });
        }
    }
}

/// A list of `rows` open linked items under its title.
struct OpenLinks {
    rows: u16,
}

impl Render for OpenLinks {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mark = || {
            gargouille_ui::ItemMark::new(
                gargouille_model::ItemType::Issue,
                gargouille_model::ItemState::Open,
                gargouille_ui::samples::GITHUB,
            )
        };
        // In a column, as on a margin's top: as tall as it draws, not stretched to the window.
        div().flex().flex_col().child(
            div()
                .id("open-links-list")
                .test_support()
                .w(gargouille_ui::tokens::Width::Margin)
                .child(
                    (0..self.rows).fold(gargouille_ui::LinkedItems::new("open-links", "Linked"), |list, row| {
                        list.item(gargouille_ui::LinkedItem::new(
                            ("open-link", usize::from(row)),
                            mark(),
                            format!("acme/widget#{row}"),
                            "Crash on start",
                        ))
                    }),
                ),
        )
    }
}

#[gpui_kit::test]
fn a_linked_list_is_as_tall_as_its_height_says(cx: &mut TestAppContext) {
    use gargouille_ui::theme::{MAX_TEXT_SIZE, MIN_TEXT_SIZE, set_text_size};
    use gargouille_ui::tokens::{Density, base_font_size};
    use gpui_kit::Pixels;
    for size in [
        Pixels::from(MIN_TEXT_SIZE),
        base_font_size(),
        Pixels::from(MAX_TEXT_SIZE),
    ] {
        for density in [Density::Compact, Density::Comfortable] {
            for rows in 1..=3 {
                cx.update(|cx| {
                    gpui_kit::init(cx);
                    gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
                    gargouille_ui::tokens::set_density(density, cx);
                    set_text_size(size, cx);
                });
                let (_, window) = cx.add_window_view(move |_, _| OpenLinks { rows });
                window.update(|window, cx| {
                    window.render_frame(cx);
                    let drawn = window.find("open-links-list").bounds().size.height;
                    let said = gargouille_ui::LinkedItems::height(rows, cx).to_pixels(window.rem_size());
                    // To the layout's rounding, half a pixel.
                    assert!(
                        (f32::from(drawn) - f32::from(said)).abs() <= 0.5,
                        "{rows} rows at {size:?}, {density:?}: drawn {drawn:?}, said {said:?}"
                    );
                });
            }
        }
    }
}
