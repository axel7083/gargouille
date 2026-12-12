//! An item's row with its facts: where it is, who wrote it, why it is here, what the agent says,
//! its checks and comments. Its accessible name says them all; as the row narrows, the comment
//! count goes first, then the avatar, then what the agent says, whole; where it is, its checks
//! and the time stay.

use gargouille_model::{ItemState, ItemType};
use gargouille_ui::tokens::Width;
use gargouille_ui::{CheckState, ChecksStatus, GroupedList, ItemRow, ListGroup, RelativeTime, SidePanel, Tone};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Context, ElementId, Hsla, Rems, Rgba, TestAppContext, Window, div};

struct Row {
    width: Rems,
    comments: u32,
    pending: bool,
    brief: bool,
    label: bool,
    why: Why,
}

/// How a row says why it is here.
#[derive(Clone, Copy, Debug)]
enum Why {
    /// A word in its tone.
    Reason,
    /// Plain text after where it is, as rows were before they had facts.
    Meta,
}

impl Row {
    fn new(width: Width) -> Self {
        Self::at(width.rems())
    }

    /// The row `width` wide.
    fn at(width: Rems) -> Self {
        Self {
            width,
            comments: 5,
            pending: false,
            brief: true,
            label: true,
            why: Why::Reason,
        }
    }
}

impl Render for Row {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(self.width).child(self.row())
    }
}

impl Row {
    fn row(&self) -> ItemRow {
        ItemRow::new(
            "row",
            ItemType::PullRequest,
            ItemState::Open,
            "fix(renderer): do not run confirmed action when the confirmation dialog fails",
        )
        .state_label("Open pull request")
        .reference("podman-desktop/podman-desktop#20501")
        .when(self.label, |row| row.reference_label("podman-desktop#20501"))
        .author("DeviceDidWhat", None)
        .map(|row| match self.why {
            Why::Reason => row.reason("review requested", Tone::Primary),
            Why::Meta => row.meta("review requested by a teammate"),
        })
        .when(self.brief, |row| {
            row.brief("Your requested change is in; one Windows e2e check still fails")
        })
        .checks(ChecksStatus::new("row-checks", CheckState::Failure, "1 check failing").count(1))
        .comments(self.comments, format!("{} comments", self.comments))
        .time(RelativeTime::new("row-time", "2h", "10 December 2026, 13:48"))
        .when(self.pending, |row| row.pending("Writing the brief"))
    }
}

/// The row in the inbox's side panel `width` wide, in its list, as the app shows it.
struct InPanel(Width);

impl Render for InPanel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let width = self.0;
        div().w(width).h(Width::Sheet).flex().child(
            SidePanel::new("inbox", "Inbox").flex_1().child(
                GroupedList::new("list", "Inbox").group(
                    ListGroup::new("needs", "Needs you")
                        .open(true)
                        .rows(1, move |_, _, _| Row::new(width).row()),
                ),
            ),
        )
    }
}

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
}

fn part(part: &'static str) -> ElementId {
    (ElementId::from("row"), part).into()
}

/// Whether `element` shows in its line `line`: a fact that no longer fits wraps under it, out of
/// sight.
fn shows(window: &Window, line: &'static str, element: impl Into<ElementId>) -> bool {
    let line = window.find(part(line)).bounds();
    let element = window.find(element).bounds();
    element.top() < line.bottom()
}

#[gpui_kit::test]
fn a_row_says_its_facts_in_its_name(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| Row::new(Width::Sheet));
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("row").label(),
            Some(
                "fix(renderer): do not run confirmed action when the confirmation dialog fails, \
                 Open pull request, review requested, DeviceDidWhat, \
                 podman-desktop/podman-desktop#20501, 1 check failing, 5 comments, \
                 10 December 2026, 13:48"
            )
        );
        assert_eq!(window.find("row-checks").label(), Some("1 check failing"));
    });
}

/// The text the window drew.
fn painted(window: &Window) -> Vec<String> {
    gpui_kit::base::test_support::texts(window)
        .iter()
        .map(|text| text.text().to_owned())
        .collect()
}

#[gpui_kit::test]
fn a_row_draws_its_short_reference_and_says_its_full_one(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| Row::new(Width::Sheet));
    cx.update(|window, cx| {
        window.render_frame(cx);
        let painted = painted(window);
        assert!(painted.iter().any(|text| text == "podman-desktop#20501"), "{painted:?}");
        assert!(
            !painted
                .iter()
                .any(|text| text.contains("podman-desktop/podman-desktop")),
            "{painted:?}"
        );
        let name = window.find("row").label().unwrap_or_default().to_owned();
        assert!(name.contains("podman-desktop/podman-desktop#20501"), "{name}");
        // Where it is leads the second line, before why it is here.
        let (reference, reason) = (
            window.find(part("reference")).bounds(),
            window.find(part("reason")).bounds(),
        );
        assert!(reference.right() <= reason.left(), "{reference:?} {reason:?}");
        assert!(window.find(part("author")).bounds().right() <= reference.left());
    });
}

#[gpui_kit::test]
fn a_row_given_no_short_reference_draws_its_full_one(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| Row {
        label: false,
        ..Row::new(Width::Sheet)
    });
    cx.update(|window, cx| {
        window.render_frame(cx);
        let painted = painted(window);
        assert!(
            painted.iter().any(|text| text == "podman-desktop/podman-desktop#20501"),
            "{painted:?}"
        );
    });
}

/// Whether its comment count, avatar, brief, reference, checks and time show.
type Facts = (bool, bool, bool, bool, bool, bool);

fn facts_at(width: Width, cx: &mut TestAppContext) -> Facts {
    init(cx);
    let (_, cx) = cx.add_window_view(move |_, _| Row::new(width));
    cx.update(|window, cx| {
        window.render_frame(cx);
        facts(window)
    })
}

fn facts(window: &Window) -> Facts {
    (
        shows(window, "first", part("comments")),
        shows(window, "second", part("author")),
        shows(window, "second", part("brief")),
        shows(window, "second", part("reference")),
        shows(window, "first", "row-checks"),
        shows(window, "second", "row-time"),
    )
}

#[gpui_kit::test]
fn a_wide_row_shows_every_fact(cx: &mut TestAppContext) {
    assert_eq!(facts_at(Width::Sheet, cx), (true, true, true, true, true, true));
}

#[gpui_kit::test]
fn a_narrow_row_drops_its_comment_count_then_its_brief_whole(cx: &mut TestAppContext) {
    assert_eq!(
        facts_at(Width::ListPane, cx),
        (false, true, false, true, true, true),
        "comments, avatar, brief, reference, checks, time"
    );
}

#[gpui_kit::test]
fn a_narrower_row_drops_its_avatar_too_and_keeps_its_reference_checks_and_time(cx: &mut TestAppContext) {
    assert_eq!(
        facts_at(Width::Sidebar, cx),
        (false, false, false, true, true, true),
        "comments, avatar, brief, reference, checks, time"
    );
}

#[gpui_kit::test]
fn a_brief_that_shows_is_never_narrower_than_its_minimum(cx: &mut TestAppContext) {
    // From wide to narrow: what the agent says shows at least its minimum wide, or not at all.
    for step in 0..=24_u8 {
        init(cx);
        // From the sheet's width down to a little under the side panel's.
        let width = Width::Sheet.times(1. - 0.45 * f32::from(step) / 24.);
        let (_, cx) = cx.add_window_view(move |_, _| Row::at(width));
        cx.update(|window, cx| {
            window.render_frame(cx);
            if shows(window, "second", part("brief")) {
                let brief = window.find((part("brief"), "line")).bounds().size.width;
                let minimum = Width::RowBrief.rems().to_pixels(window.rem_size());
                assert!(brief >= minimum, "{width:?}: {brief:?} < {minimum:?}");
            }
            assert!(shows(window, "second", part("reference")), "{width:?}");
        });
    }
}

#[gpui_kit::test]
fn a_row_without_comments_neither_shows_nor_says_a_count(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| Row {
        comments: 0,
        ..Row::new(Width::Sheet)
    });
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find_by_label("0 comments").is_none());
        let name = window.find("row").label().unwrap_or_default().to_owned();
        assert!(!name.contains("comments"), "{name}");
    });
}

#[gpui_kit::test]
fn a_rows_lines_keep_their_height_whatever_gives_way(cx: &mut TestAppContext) {
    for width in [Width::Sheet, Width::ListPane, Width::Side] {
        init(cx);
        let (_, cx) = cx.add_window_view(move |_, _| Row::new(width));
        cx.update(|window, cx| {
            window.render_frame(cx);
            let row = window.find("row").bounds();
            let (first, second) = (
                window.find(part("first")).bounds(),
                window.find(part("second")).bounds(),
            );
            assert!(row.top() <= first.top() && first.bottom() <= second.top(), "{width:?}");
            assert!(second.bottom() <= row.bottom(), "{width:?}");
        });
    }
}

#[gpui_kit::test]
fn a_pending_row_says_so_after_its_state_and_shows_it_beside_its_facts(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| Row {
        pending: true,
        ..Row::new(Width::Sheet)
    });
    cx.update(|window, cx| {
        window.render_frame(cx);
        let name = window.find("row").label().unwrap_or_default().to_owned();
        assert!(
            name.starts_with(
                "fix(renderer): do not run confirmed action when the confirmation dialog fails, \
                 Open pull request, Writing the brief, review requested,"
            ),
            "{name}"
        );
        assert!(shows(window, "second", part("pending")));
        assert!(shows(window, "second", "row-time"));
    });
}

#[gpui_kit::test]
fn what_runs_on_a_row_closes_its_second_line_even_without_a_brief(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| Row {
        pending: true,
        brief: false,
        ..Row::new(Width::Sheet)
    });
    cx.update(|window, cx| {
        window.render_frame(cx);
        let (pending, time) = (window.find(part("pending")).bounds(), window.find("row-time").bounds());
        // Just before the time: less than its own width away.
        assert!(pending.right() <= time.left(), "{pending:?} {time:?}");
        assert!(
            time.left() - pending.right() < pending.size.width,
            "{pending:?} {time:?}"
        );
    });
}

fn facts_in_panel(width: Width, cx: &mut TestAppContext) -> (bool, bool, bool, bool) {
    init(cx);
    let (_, cx) = cx.add_window_view(move |_, _| InPanel(width));
    cx.update(|window, cx| {
        window.render_frame(cx);
        (
            shows(window, "first", part("comments")),
            shows(window, "second", part("author")),
            shows(window, "first", "row-checks"),
            shows(window, "second", "row-time"),
        )
    })
}

#[gpui_kit::test]
fn in_the_side_panel_at_its_default_width_a_row_keeps_its_author(cx: &mut TestAppContext) {
    assert_eq!(
        facts_in_panel(Width::Side, cx),
        (false, true, true, true),
        "comments, avatar, checks, time"
    );
}

#[gpui_kit::test]
fn in_the_side_panel_at_its_narrowest_a_row_lets_its_author_go(cx: &mut TestAppContext) {
    assert_eq!(
        facts_in_panel(Width::Sidebar, cx),
        (false, false, true, true),
        "comments, avatar, checks, time"
    );
}

/// How much brighter the lighter of `a` and `b` is (WCAG's contrast ratio).
fn contrast(a: Hsla, b: Hsla) -> f32 {
    let luminance = |color: Hsla| {
        let Rgba { r, g, b, .. } = color.into();
        let linear = |c: f32| {
            if c <= 0.039_28 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[gpui_kit::test]
fn a_reason_in_any_tone_reads_on_a_chosen_row(cx: &mut TestAppContext) {
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        cx.update(|cx| {
            gpui_kit::init(cx);
            gargouille_ui::theme::set_mode(mode, cx);
            let chosen = cx.theme().list_active;
            // The accent's fill read at 2.2:1 here. 3:1 is what the theme's status colours give
            // on a chosen row; small text wants 4.5:1, a matter of the palette (#564).
            let floor = 3.;
            for tone in [
                Tone::Default,
                Tone::Muted,
                Tone::Primary,
                Tone::Success,
                Tone::Warning,
                Tone::Danger,
                Tone::Info,
                Tone::Done,
            ] {
                let ratio = contrast(tone.text_color(cx), chosen);
                assert!(ratio >= floor, "{mode:?} {tone:?}: {ratio:.2} < {floor:.2}");
            }
        });
    }
}

#[gpui_kit::test]
fn in_the_side_panel_at_its_default_width_a_row_keeps_where_it_is_and_why(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| InPanel(Width::Side));
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(shows(window, "second", part("reference")));
        assert!(shows(window, "second", part("reason")));
        assert!(!shows(window, "second", part("brief")), "the brief gives way first");
        // Where it is whole, then why, then the time: nothing overlaps.
        let (reference, reason, time) = (
            window.find(part("reference")).bounds(),
            window.find(part("reason")).bounds(),
            window.find("row-time").bounds(),
        );
        assert!(reference.right() < reason.left(), "{reference:?} {reason:?}");
        assert!(reason.right() <= time.left(), "{reason:?} {time:?}");
        assert!(
            reason.size.width > reference.size.width / 4.,
            "the reason still reads: {reason:?}"
        );
    });
}

/// Every text of the row, as `why` it is here is told, lies inside the row and in its own slot:
/// the title before its checks, where it is and why before the time.
fn texts_inside_the_row(window: &Window, why: Why, what: &str) {
    let row = window.find("row").bounds();
    let lead: &[&'static str] = match why {
        // The dot is cut with the reason, in one text.
        Why::Reason => &["reference", "reason"],
        Why::Meta => &["meta"],
    };
    let texts = std::iter::once(part("title-text"))
        .chain(lead.iter().map(|at| part(at)))
        .chain([ElementId::from("row-time"), ElementId::from("row-checks")]);
    for text in texts {
        let bounds = window.find(text.clone()).bounds();
        assert!(
            bounds.left() >= row.left() && bounds.right() <= row.right(),
            "{what}: {text:?} at {bounds:?} runs past the row at {row:?}"
        );
    }
    let (title, checks, time) = (
        window.find(part("title-text")).bounds(),
        window.find("row-checks").bounds(),
        window.find("row-time").bounds(),
    );
    assert!(title.right() <= checks.left(), "{what}: {title:?} under {checks:?}");
    for at in lead {
        let text = window.find(part(at)).bounds();
        assert!(
            text.right() <= time.left(),
            "{what}: {at} {text:?} under the time {time:?}"
        );
    }
}

#[gpui_kit::test]
fn a_row_220_pixels_wide_cuts_every_text_inside_it(cx: &mut TestAppContext) {
    // Where it is in full (no short label), why it is here, or only the plain reason; with and
    // without the agent's headline.
    for (label, why, brief) in [
        (false, Why::Reason, true),
        (false, Why::Reason, false),
        (true, Why::Reason, true),
        (false, Why::Meta, false),
        (true, Why::Meta, false),
    ] {
        init(cx);
        // 220 of the side panel's 320 pixels.
        let width = Width::Side.times(220. / 320.);
        let (_, cx) = cx.add_window_view(move |_, _| Row {
            brief,
            label,
            why,
            ..Row::at(width)
        });
        cx.update(|window, cx| {
            window.render_frame(cx);
            let what = format!("label {label}, {why:?}, brief {brief}");
            texts_inside_the_row(window, why, &what);
            // The time and the checks keep their place.
            assert!(shows(window, "second", "row-time"), "{what}");
            assert!(shows(window, "first", "row-checks"), "{what}");
            let reference = match why {
                Why::Reason => part("reference"),
                Why::Meta => part("meta"),
            };
            assert!(shows(window, "second", reference), "{what}");
        });
    }
}
