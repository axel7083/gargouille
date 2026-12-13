//! Lists in a window: a grouped list is one tab stop whose keys move the selection through the
//! rows of its open groups, the selected row highlighted while the list has the keyboard. It
//! draws only the rows in view, and the keys scroll the selected one into view.

use std::time::{Duration, Instant};

use gargouille_model::{ItemState, ItemType};
use gargouille_ui::{GroupedList, ItemRow, ListBox, ListGroup, Menu, MenuItem};
use gpui_kit::component::scroll::ScrollbarMode;
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Context, Entity, FocusHandle, TestAppContext, VisualTestContext, Window, div};

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
}

struct Inbox {
    focus: FocusHandle,
    selected: Option<(usize, usize)>,
}

impl Inbox {
    fn row(&self, place: (usize, usize), window: &Window, cx: &mut Context<Self>) -> ItemRow {
        let selected = self.selected == Some(place);
        ItemRow::new(
            format!("row-{}-{}", place.0, place.1),
            ItemType::Issue,
            ItemState::Open,
            "An issue",
        )
        .selected(selected)
        .highlighted(selected && ListBox::shows_focus(&self.focus, window))
        .on_click(cx.listener(move |inbox, _, _, cx| {
            inbox.selected = Some(place);
            cx.notify();
        }))
        .context_menu(move |_, _| Menu::new().item(MenuItem::new(format!("Open {}-{}", place.0, place.1))))
    }
}

/// The rows of group `group` of `inbox`, built as they are drawn.
fn rows(inbox: &Entity<Inbox>, group: usize) -> impl Fn(usize, &mut Window, &mut gpui_kit::App) -> ItemRow + 'static {
    let inbox = inbox.downgrade();
    move |at, window, cx| {
        inbox
            .update(cx, |inbox, cx| inbox.row((group, at), window, cx))
            .expect("the inbox")
    }
}

impl Render for Inbox {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let inbox = cx.entity();
        div().size_full().child(
            GroupedList::new("list", "Inbox")
                .keys(
                    &self.focus,
                    self.selected,
                    cx.listener(|inbox, place, _, cx| {
                        inbox.selected = Some(*place);
                        cx.notify();
                    }),
                )
                .group(
                    ListGroup::new("needs-you", "Needs you")
                        .open(true)
                        .rows(2, rows(&inbox, 0)),
                )
                .group(ListGroup::new("handled", "Handled").rows(1, rows(&inbox, 1)))
                .group(
                    ListGroup::new("information", "For your information")
                        .open(true)
                        .rows(1, rows(&inbox, 2)),
                ),
        )
    }
}

#[gpui_kit::test]
fn a_grouped_list_is_one_tab_stop_its_keys_skip_the_closed_groups(cx: &mut TestAppContext) {
    init(cx);
    let (inbox, cx) = cx.add_window_view(|_, cx| Inbox {
        focus: cx.focus_handle(),
        selected: None,
    });
    let selected = |cx: &mut gpui_kit::VisualTestContext| cx.read(|cx| inbox.read(cx).selected);
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("list").role(), Some(gpui_kit::Role::ListBox));
        // The groups' headers are tab stops of their own: Tab until the list has the focus.
        for _ in 0..8 {
            if window.find("list").focused() == Some(true) {
                break;
            }
            window.focus_next(cx);
            window.render_frame(cx);
        }
        assert_eq!(window.find("list").focused(), Some(true), "Tab reaches the list");
    });

    cx.simulate_keystrokes("down");
    assert_eq!(
        selected(cx),
        Some((0, 0)),
        "nothing selected: Down selects the first row"
    );
    cx.simulate_keystrokes("down");
    assert_eq!(selected(cx), Some((0, 1)));
    cx.simulate_keystrokes("down");
    assert_eq!(selected(cx), Some((2, 0)), "a closed group's rows are passed by");
    cx.simulate_keystrokes("down");
    assert_eq!(selected(cx), Some((2, 0)), "the last stays");
    cx.simulate_keystrokes("home");
    assert_eq!(selected(cx), Some((0, 0)));
    cx.simulate_keystrokes("end");
    assert_eq!(selected(cx), Some((2, 0)));

    cx.update(|window, cx| {
        window.render_frame(cx);
        let row = window.find("row-2-0");
        assert_eq!(row.role(), Some(gpui_kit::Role::ListBoxOption));
        assert_eq!(row.selected(), Some(true));
        assert_ne!(row.focused(), Some(true), "the list keeps the focus, the row shows it");
    });
}

fn header(id: &'static str) -> gpui_kit::ElementId {
    (gpui_kit::ElementId::from(id), "header").into()
}

#[gpui_kit::test]
fn the_keys_follow_the_groups_opened_and_leave_a_headers_keys_to_it(cx: &mut TestAppContext) {
    init(cx);
    let (inbox, cx) = cx.add_window_view(|_, cx| Inbox {
        focus: cx.focus_handle(),
        selected: None,
    });
    let selected = |cx: &mut gpui_kit::VisualTestContext| cx.read(|cx| inbox.read(cx).selected);

    // A group's header is a tab stop in the list: its arrows are its own.
    cx.update(|window, cx| {
        window.render_frame(cx);
        for _ in 0..6 {
            if window.find(header("needs-you")).focused() == Some(true) {
                break;
            }
            window.focus_next(cx);
            window.render_frame(cx);
        }
        assert_eq!(window.find(header("needs-you")).focused(), Some(true));
    });
    cx.simulate_keystrokes("down end");
    assert_eq!(selected(cx), None, "a header's keys do not move the selection");

    // Opened by a click, a group's rows are on the keys' way. A click on a row gives the list the
    // focus, so the arrows go on from there.
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click(header("handled"), cx);
        window.render_frame(cx);
        window.click("row-0-1", cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("list").focused(),
            Some(true),
            "a click on a row focuses the list"
        );
    });
    assert_eq!(selected(cx), Some((0, 1)), "the row clicked");
    cx.simulate_keystrokes("down");
    assert_eq!(selected(cx), Some((1, 0)), "the opened group's row");
}

#[gpui_kit::test]
fn shift_f10_opens_the_menu_of_the_row_the_keys_are_on(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, cx| Inbox {
        focus: cx.focus_handle(),
        selected: None,
    });
    cx.update(|window, cx| {
        window.render_frame(cx);
        for _ in 0..8 {
            if window.find("list").focused() == Some(true) {
                break;
            }
            window.focus_next(cx);
            window.render_frame(cx);
        }
    });
    cx.simulate_keystrokes("down down");
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find_by_label("Open 0-1").is_none(), "no menu yet");
    });

    cx.simulate_keystrokes("shift-f10");
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find_by_label("Open 0-1").is_some(),
            "the selected row's menu"
        );
        assert!(window.try_find_by_label("Open 0-0").is_none(), "no other row's");
    });

    // Escape closes it, and the list has the keys again.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find_by_label("Open 0-1").is_none());
        assert_eq!(
            window.find("list").focused(),
            Some(true),
            "the focus is back on the list"
        );
    });
}

/// Tabs until `id` has the focus.
fn focus(cx: &mut gpui_kit::VisualTestContext, id: impl Into<gpui_kit::ElementId> + Clone) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        for _ in 0..8 {
            if window.find(id.clone()).focused() == Some(true) {
                break;
            }
            window.focus_next(cx);
            window.render_frame(cx);
        }
        assert_eq!(window.find(id).focused(), Some(true));
    });
}

#[gpui_kit::test]
fn shift_f10_opens_the_selected_rows_menu_after_a_click_and_only_from_the_list(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, cx| Inbox {
        focus: cx.focus_handle(),
        selected: None,
    });
    focus(cx, "list");
    cx.simulate_keystrokes("down");

    // Selected by a click, a row has no focus ring, and still its menu: not the one the keys
    // were on before.
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click("row-0-1", cx);
        window.render_frame(cx);
        // Shift+F10 on the frame the click drew: a key does not draw before it acts.
        window.dispatch_action(Box::new(gpui_kit::component::menu::ShowContextMenu), cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find_by_label("Open 0-1").is_some(),
            "the menu of the row clicked"
        );
        assert!(window.try_find_by_label("Open 0-0").is_none(), "not the one before");
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();

    // On a group's header, Shift+F10 is the header's, not the selected row's.
    focus(cx, header("needs-you"));
    cx.simulate_keystrokes("shift-f10");
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find_by_label("Open 0-1").is_none(),
            "no row's menu from a header"
        );
    });
}

/// An inbox of a group of `ROWS` rows, then a small one, in a window's height.
struct Large {
    focus: FocusHandle,
    selected: Option<(usize, usize)>,
}

const ROWS: usize = 10_000;

impl Render for Large {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (focus, selected) = (self.focus.clone(), self.selected);
        let keyboard = ListBox::shows_focus(&focus, window);
        let row = move |group: usize| {
            move |at: usize, _: &mut Window, _: &mut gpui_kit::App| {
                let place = Some((group, at));
                ItemRow::new(
                    format!("large-{group}-{at}"),
                    ItemType::Issue,
                    ItemState::Open,
                    format!("Issue {at}"),
                )
                .selected(selected == place)
                .highlighted(selected == place && keyboard)
            }
        };
        div().size_full().child(
            GroupedList::new("large", "Inbox")
                .keys(
                    &focus,
                    selected,
                    cx.listener(|large, place, _, cx| {
                        large.selected = Some(*place);
                        cx.notify();
                    }),
                )
                .group(ListGroup::new("many", "Many").count(ROWS).open(true).rows(ROWS, row(0)))
                .group(ListGroup::new("few", "Few").count(2).open(true).rows(2, row(1))),
        )
    }
}

/// A frame of the list, timed. In a debug build, a frame of 10 000 rows took 0.9 s (here) to
/// 2.5 s (#243) when every row was drawn, and 1.5 ms to 2.5 ms once only those in view are. CI's
/// runners are shared and slower: the bound is a hundred times the second, and still well under
/// the first.
const FRAME_BUDGET: Duration = Duration::from_millis(250);

fn timed_frame(cx: &mut VisualTestContext) -> Duration {
    let started = Instant::now();
    cx.update(|window, cx| {
        window.refresh();
        window.render_frame(cx);
    });
    started.elapsed()
}

/// The large rows drawn, by id.
fn drawn(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, _| {
        window
            .find_all_by_role(gpui_kit::Role::ListBoxOption)
            .iter()
            .filter_map(|row| row.path().last().map(ToString::to_string))
            .collect()
    })
}

/// Whether the row `id` is drawn inside the list's bounds.
fn in_view(cx: &mut VisualTestContext, id: &str) -> bool {
    let id = gpui_kit::ElementId::Name(id.to_owned().into());
    cx.update(|window, _| {
        let list = window.find("large").bounds();
        window.try_find(id).is_some_and(|row| {
            let row = row.bounds();
            row.top() >= list.top() && row.bottom() <= list.bottom()
        })
    })
}

#[gpui_kit::test]
fn a_ten_thousand_row_group_draws_a_frame_within_budget_and_only_its_rows_in_view(cx: &mut TestAppContext) {
    init(cx);
    let (large, cx) = cx.add_window_view(|_, cx| Large {
        focus: cx.focus_handle(),
        selected: None,
    });
    // The first frame measures what shows; the next ones are the steady state.
    timed_frame(cx);
    let frame = timed_frame(cx).max(timed_frame(cx));
    assert!(frame < FRAME_BUDGET, "a frame of {ROWS} rows took {frame:?}");
    let shown = drawn(cx);
    assert!(
        !shown.is_empty() && shown.len() < 100,
        "{} rows drawn of {ROWS}",
        shown.len()
    );
    assert!(in_view(cx, "large-0-0"));

    // The keys go through every row, drawn or not, and scroll the selected one into view.
    focus(cx, "large");
    cx.simulate_keystrokes("down");
    assert_eq!(cx.read(|cx| large.read(cx).selected), Some((0, 0)));
    cx.simulate_keystrokes("end");
    assert_eq!(cx.read(|cx| large.read(cx).selected), Some((1, 1)), "the last row");
    cx.run_until_parked();
    timed_frame(cx);
    assert!(in_view(cx, "large-1-1"), "End scrolls the last row into view");
    assert!(!in_view(cx, "large-0-0"));
    cx.simulate_keystrokes("up up");
    timed_frame(cx);
    assert_eq!(cx.read(|cx| large.read(cx).selected), Some((0, ROWS - 1)));
    assert!(in_view(cx, &format!("large-0-{}", ROWS - 1)));
    cx.simulate_keystrokes("home");
    timed_frame(cx);
    assert!(in_view(cx, "large-0-0"), "Home scrolls back to the first");
    let frame = timed_frame(cx);
    assert!(frame < FRAME_BUDGET, "a frame took {frame:?}");
}

#[gpui_kit::test]
fn folding_a_group_takes_its_rows_out_of_the_list(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, cx| Large {
        focus: cx.focus_handle(),
        selected: None,
    });
    timed_frame(cx);
    cx.update(|window, cx| window.click(header("many"), cx));
    cx.run_until_parked();
    timed_frame(cx);
    assert_eq!(drawn(cx), ["large-1-0", "large-1-1"], "only the open group's rows");
    assert!(in_view(cx, "large-1-1"));
}

/// The inbox, then another list, drawn after it and never focused.
struct TwoLists {
    inbox: Entity<Inbox>,
}

impl Render for TwoLists {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(div().flex_1().min_h_0().child(self.inbox.clone()))
            .child(
                div().h_20().child(
                    ListBox::new("other", "Other")
                        .size_full()
                        .rows(1, |_, _, _| div().child("another row")),
                ),
            )
    }
}

#[gpui_kit::test]
fn shift_f10_opens_the_selected_rows_menu_with_another_list_drawn_after(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, cx| TwoLists {
        inbox: cx.new(|cx| Inbox {
            focus: cx.focus_handle(),
            selected: None,
        }),
    });
    focus(cx, "list");
    cx.simulate_keystrokes("down down");
    cx.simulate_keystrokes("shift-f10");
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find_by_label("Open 0-1").is_some(),
            "the selected row's menu, the other list drawn after this one"
        );
    });
}

/// Rows of two heights, the list's scroll kept by its owner.
struct Uneven {
    scroll: gargouille_ui::ListScroll,
}

impl Render for Uneven {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            ListBox::new("uneven", "Uneven")
                .size_full()
                .track_scroll(&self.scroll)
                .scrollbar_mode(ScrollbarMode::Always)
                .rows(ROWS, |at, _, _| {
                    let row = ItemRow::new(format!("uneven-{at}"), ItemType::Issue, ItemState::Open, "An issue");
                    // Every third row taller: its height is known only once drawn.
                    div()
                        .pb(if at % 3 == 0 {
                            gargouille_ui::tokens::Space::Xl
                        } else {
                            gargouille_ui::tokens::Space::Xxs
                        })
                        .child(row)
                }),
        )
    }
}

#[gpui_kit::test]
fn a_row_far_away_of_unknown_height_is_brought_into_view(cx: &mut TestAppContext) {
    init(cx);
    let scroll = gargouille_ui::ListScroll::new();
    let (_, cx) = cx.add_window_view({
        let scroll = scroll.clone();
        move |_, _| Uneven { scroll }
    });
    timed_frame(cx);
    for row in [7_000, 6_990, 120, 9_999] {
        scroll.reveal(row);
        for _ in 0..6 {
            timed_frame(cx);
        }
        let id = gpui_kit::ElementId::Name(format!("uneven-{row}").into());
        let shown = cx.update(|window, _| {
            let list = window.find("uneven").bounds();
            window.try_find(id).is_some_and(|row| {
                let row = row.bounds();
                row.top() >= list.top() && row.bottom() <= list.bottom()
            })
        });
        assert!(shown, "row {row} in view");
    }
}

#[gpui_kit::test]
fn a_row_far_away_of_unknown_height_shows_in_the_frame_it_is_asked(cx: &mut TestAppContext) {
    init(cx);
    let scroll = gargouille_ui::ListScroll::new();
    let (_, cx) = cx.add_window_view({
        let scroll = scroll.clone();
        move |_, _| Uneven { scroll }
    });
    timed_frame(cx);
    for row in [7_000, 6_990, 7_020, 120, 9_999] {
        scroll.reveal(row);
        timed_frame(cx);
        assert!(uneven_in_view(cx, row), "row {row} in view in one frame");
    }
    // Settled: a scroll right after is not pulled back to the row.
    scroll.reveal(7_000);
    timed_frame(cx);
    let list = cx.update(|window, _| window.find("uneven").bounds());
    cx.simulate_event(gpui_kit::ScrollEvent {
        position: list.center(),
        delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(pixels(0.), pixels(-3000.))),
        ..Default::default()
    });
    timed_frame(cx);
    timed_frame(cx);
    assert!(!uneven_in_view(cx, 7_000), "the scroll stays");
}

/// A distance on screen, in a test: where to click, how far to scroll.
#[expect(clippy::disallowed_methods, reason = "a test's positions, not sizes drawn")]
fn pixels(value: f32) -> gpui_kit::Pixels {
    gpui_kit::px(value)
}

/// Whether the row `row` of [`Uneven`] is drawn whole inside the list.
fn uneven_in_view(cx: &mut VisualTestContext, row: usize) -> bool {
    let id = gpui_kit::ElementId::Name(format!("uneven-{row}").into());
    cx.update(|window, _| {
        let list = window.find("uneven").bounds();
        window.try_find(id).is_some_and(|row| {
            let row = row.bounds();
            row.top() >= list.top() && row.bottom() <= list.bottom()
        })
    })
}

#[gpui_kit::test]
fn a_click_at_the_bottom_of_the_scrollbar_shows_the_last_rows(cx: &mut TestAppContext) {
    init(cx);
    let scroll = gargouille_ui::ListScroll::new();
    let (_, cx) = cx.add_window_view({
        let scroll = scroll.clone();
        move |_, _| Uneven { scroll }
    });
    // The rows not drawn yet count as tall as those drawn, on average: the bar is as long as
    // the whole list, not as the rows measured.
    timed_frame(cx);
    timed_frame(cx);
    let list = cx.update(|window, _| window.find("uneven").bounds());
    let bottom = gpui_kit::point(list.right() - pixels(4.), list.bottom() - pixels(2.));
    cx.simulate_click(bottom, gpui_kit::Modifiers::none());
    timed_frame(cx);
    timed_frame(cx);
    let shown = (ROWS - 20..ROWS).any(|row| uneven_in_view(cx, row));
    assert!(shown, "the last rows show");
    assert!(!uneven_in_view(cx, 0));
}

/// A group of a few rows, open or folded by its owner, above a large one.
struct Folding {
    open: bool,
    /// How many rows the group above holds; the large one holds `ROWS` less as many.
    above: usize,
}

impl Render for Folding {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let row = |group: usize| {
            move |at: usize, _: &mut Window, _: &mut gpui_kit::App| {
                ItemRow::new(
                    format!("folding-{group}-{at}"),
                    ItemType::Issue,
                    ItemState::Open,
                    format!("Issue {at}"),
                )
            }
        };
        div().size_full().child(
            GroupedList::new("folding", "Inbox")
                .group(
                    ListGroup::new("above", "Above")
                        .open(self.open)
                        .on_toggle(cx.listener(|folding, open, _, cx| {
                            folding.open = *open;
                            cx.notify();
                        }))
                        .rows(self.above, row(0)),
                )
                .group(
                    ListGroup::new("below", "Below")
                        .open(true)
                        .rows(ROWS + 40 - self.above, row(1)),
                ),
        )
    }
}

/// The row drawn across `y` below the top of the list `list`: its id and its top.
fn row_across(cx: &mut VisualTestContext, list: &'static str, y: f32) -> Option<(String, gpui_kit::Pixels)> {
    cx.update(|window, _| {
        let bounds = window.find(list).bounds();
        let y = bounds.top() + pixels(y);
        window
            .find_all_by_role(gpui_kit::Role::ListBoxOption)
            .iter()
            .find(|row| row.bounds().top() <= y && row.bounds().bottom() > y)
            .and_then(|row| Some((row.path().last()?.to_string(), row.bounds().top())))
    })
}

#[gpui_kit::test]
fn folding_a_group_above_what_shows_keeps_the_rows_in_view_in_place(cx: &mut TestAppContext) {
    init(cx);
    let (folding, cx) = cx.add_window_view(|_, _| Folding { open: true, above: 40 });
    timed_frame(cx);
    let list = cx.update(|window, _| window.find("folding").bounds());
    cx.simulate_event(gpui_kit::ScrollEvent {
        position: list.center(),
        delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(pixels(0.), pixels(-6000.))),
        ..Default::default()
    });
    timed_frame(cx);
    let before = row_across(cx, "folding", 100.).expect("a row at 100 px");
    assert!(
        before.0.starts_with("folding-1-"),
        "scrolled into the large group: {}",
        before.0
    );
    for open in [false, true] {
        folding.update(cx, |folding, cx| {
            folding.open = open;
            cx.notify();
        });
        timed_frame(cx);
        assert_eq!(row_across(cx, "folding", 100.), Some(before.clone()), "open: {open}");
    }
}

#[gpui_kit::test]
fn a_row_moved_between_groups_above_what_shows_keeps_the_rows_in_view_in_place(cx: &mut TestAppContext) {
    init(cx);
    let (folding, cx) = cx.add_window_view(|_, _| Folding { open: true, above: 40 });
    timed_frame(cx);
    let list = cx.update(|window, _| window.find("folding").bounds());
    cx.simulate_event(gpui_kit::ScrollEvent {
        position: list.center(),
        delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(pixels(0.), pixels(-6000.))),
        ..Default::default()
    });
    timed_frame(cx);
    let before = row_across(cx, "folding", 100.).expect("a row at 100 px");
    assert!(before.0.starts_with("folding-1-"), "scrolled into the large group");
    // A row of the large group moves to the one above, as an item sorted again does.
    for above in [41, 40] {
        folding.update(cx, |folding, cx| {
            folding.above = above;
            cx.notify();
        });
        timed_frame(cx);
        assert_eq!(row_across(cx, "folding", 100.), Some(before.clone()), "above: {above}");
    }
}

/// A group whose count an ⓘ follows, with how many times it was opened or closed.
struct Dismissed {
    toggled: std::rc::Rc<std::cell::Cell<usize>>,
}

impl Render for Dismissed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let toggled = self.toggled.clone();
        div().size_full().child(
            GroupedList::new("inbox", "Inbox").group(
                ListGroup::new("dismissed", "Dismissed")
                    .count(2)
                    .after_count(|_, _| gargouille_ui::InfoTip::new("info", RULED_OUT))
                    .on_toggle(move |_, _, _| toggled.set(toggled.get() + 1)),
            ),
        )
    }
}

/// The texts the window drew.
fn painted(window: &Window) -> Vec<String> {
    gpui_kit::base::test_support::texts(window)
        .iter()
        .map(|text| text.text().to_owned())
        .collect()
}

const RULED_OUT: &str = "1 of them ruled out by your rules";

#[gpui_kit::test]
fn an_info_tip_after_a_groups_count_tells_the_keyboard_and_does_not_fold_the_group(cx: &mut TestAppContext) {
    init(cx);
    let toggled = std::rc::Rc::new(std::cell::Cell::new(0));
    let (_, cx) = cx.add_window_view({
        let toggled = toggled.clone();
        |_, _| Dismissed { toggled }
    });
    cx.update(|window, cx| {
        window.render_frame(cx);
        let (count, info) = (
            window.find((gpui_kit::ElementId::from("dismissed"), "count")).bounds(),
            window.find("info"),
        );
        assert!(count.right() <= info.bounds().left(), "right after the count");
        assert_eq!(info.role(), Some(gpui_kit::Role::Button));
        assert_eq!(info.label(), Some(RULED_OUT));
        assert!(window.try_find("info-tip").is_none(), "no tooltip at rest");
    });

    // Tab: the group's title first, then the ⓘ, which shows its tooltip.
    cx.update(|window, cx| {
        window.focus_next(cx);
        window.render_frame(cx);
        assert_eq!(
            window
                .find((gpui_kit::ElementId::from("dismissed"), "header"))
                .focused(),
            Some(true),
            "the title first"
        );
        window.focus_next(cx);
    });
    cx.simulate_keystrokes("shift");
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("info").focused(), Some(true), "then the ⓘ");
        assert!(window.try_find("info-tip").is_some(), "the keyboard sees the tooltip");
        assert!(painted(window).iter().any(|text| text == RULED_OUT));
    });

    // Its keys do not fold the group; Escape hides the tooltip and keeps the focus.
    cx.simulate_keystrokes("enter space");
    assert_eq!(toggled.get(), 0, "Enter and Space on the ⓘ do not open the group");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("info-tip").is_none(), "Escape hides it");
        assert_eq!(window.find("info").focused(), Some(true));
    });
}

#[gpui_kit::test]
fn a_click_on_an_info_tip_shows_its_text_and_the_rest_of_the_title_folds_the_group(cx: &mut TestAppContext) {
    init(cx);
    let toggled = std::rc::Rc::new(std::cell::Cell::new(0));
    let (_, cx) = cx.add_window_view({
        let toggled = toggled.clone();
        |_, _| Dismissed { toggled }
    });
    let (info, count, band) = cx.update(|window, cx| {
        window.render_frame(cx);
        (
            window.find("info").bounds(),
            window.find((gpui_kit::ElementId::from("dismissed"), "count")).bounds(),
            window.find((gpui_kit::ElementId::from("dismissed"), "band")).bounds(),
        )
    });

    // A click on the ⓘ focuses it and shows its text (touch has no hover); the group stays.
    cx.simulate_click(info.center(), gpui_kit::Modifiers::default());
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("info").focused(), Some(true), "a click focuses it");
        assert!(window.try_find("info-tip").is_some(), "and shows its text");
    });
    assert_eq!(toggled.get(), 0, "a click on the ⓘ does not open the group");

    // Anywhere else on the band folds it: just after the count, before the ⓘ, and past it.
    let after_count = gpui_kit::point(count.right() + (info.left() - count.right()) / 2., count.center().y);
    cx.simulate_click(after_count, gpui_kit::Modifiers::default());
    assert_eq!(toggled.get(), 1, "between the count and the ⓘ");
    let past = gpui_kit::point(info.right() + (band.right() - info.right()) / 2., info.center().y);
    cx.simulate_click(past, gpui_kit::Modifiers::default());
    assert_eq!(toggled.get(), 2, "past the ⓘ");
    let title = cx.update(|window, _| window.find((gpui_kit::ElementId::from("dismissed"), "title")).bounds());
    cx.simulate_click(title.center(), gpui_kit::Modifiers::default());
    assert_eq!(toggled.get(), 3, "on the title, once");
}

/// Two lists as wide, one long enough to scroll, one not, their scrollbars always shown.
struct Widths;

impl Render for Widths {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let list = |id: &'static str, count: usize| {
            ListBox::new(id, id)
                .w_full()
                .h(gargouille_ui::tokens::Width::Side)
                .scrollbar_mode(ScrollbarMode::Always)
                .rows(count, move |at, _, _| {
                    ItemRow::new(format!("{id}-{at}"), ItemType::Issue, ItemState::Open, "An issue")
                })
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(list("long", 200))
            .child(list("short", 2))
    }
}

#[gpui_kit::test]
fn rows_reach_the_lists_edge_whether_it_scrolls_or_not(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| Widths);
    timed_frame(cx);
    let [long, long_row, short, short_row] =
        cx.update(|window, _| ["long", "long-0", "short", "short-0"].map(|id| window.find(id).bounds()));
    // The scrollbar is drawn over the rows' end, taking no room of its own.
    assert_eq!(long_row.left(), long.left(), "from the list's start");
    assert_eq!(long_row.right(), long.right(), "to the list's end, its scrollbar shown");
    assert_eq!(short_row.right(), short.right(), "and with nothing to scroll");
    // A scrollbar coming or going moves nothing.
    assert_eq!(long_row.size.width, short_row.size.width, "as wide either way");
}

/// A grouped list's rows, a time at their end.
struct Timed;

impl Render for Timed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(GroupedList::new("timed", "Inbox").group(
            ListGroup::new("needs-you", "Needs you").open(true).rows(2, |at, _, _| {
                ItemRow::new(format!("timed-{at}"), ItemType::Issue, ItemState::Open, "An issue")
                    .reference("acme/widget#1")
                    .time(gargouille_ui::RelativeTime::new(("time", at), "2h", "2 December 2026"))
            }),
        ))
    }
}

#[gpui_kit::test]
fn a_rows_last_column_is_clear_of_where_the_scrollbar_is_caught(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| Timed);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let list = window.find("timed").bounds();
        let reach = gargouille_ui::tokens::ScrollbarWidth::Reach
            .rems()
            .to_pixels(window.rem_size());
        for at in 0..2_usize {
            let time = window.find(("time", at)).bounds();
            assert!(
                time.right() <= list.right() - reach,
                "the time ends {:?} before the list's edge, the scrollbar is caught {reach:?} wide",
                list.right() - time.right()
            );
        }
    });
}

#[gpui_kit::test]
fn a_grouped_lists_rows_keep_as_much_room_on_both_sides(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, cx| Inbox {
        focus: cx.focus_handle(),
        selected: None,
    });
    let (list, row) = cx.update(|window, cx| {
        window.render_frame(cx);
        (window.find("list").bounds(), window.find("row-0-0").bounds())
    });
    assert_eq!(
        row.left() - list.left(),
        list.right() - row.right(),
        "the same room at its start and at its end"
    );
}

/// [`Dismissed`] in a list with the keyboard, as the inbox's: its own focus, a row selected by a
/// click.
struct DismissedFocused {
    focus: FocusHandle,
    toggled: std::rc::Rc<std::cell::Cell<usize>>,
}

impl Render for DismissedFocused {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let toggled = self.toggled.clone();
        div().size_full().child(
            GroupedList::new("inbox", "Inbox")
                .keys(&self.focus, None, |_, _, _| {})
                .group(
                    ListGroup::new("dismissed", "Dismissed")
                        .count(1)
                        .open(true)
                        .after_count(|_, _| gargouille_ui::InfoTip::new("info", RULED_OUT))
                        .on_toggle(move |_, _, _| toggled.set(toggled.get() + 1))
                        .trailing(|_, _| gargouille_ui::Button::new("more", "Show more"))
                        .rows(1, |at, _, _| {
                            ItemRow::new(format!("dismissed-{at}"), ItemType::Issue, ItemState::Open, "An issue")
                        }),
                ),
        )
    }
}

#[gpui_kit::test]
fn a_click_on_an_info_tip_in_a_list_with_the_keyboard_keeps_its_focus(cx: &mut TestAppContext) {
    init(cx);
    let toggled = std::rc::Rc::new(std::cell::Cell::new(0));
    let (view, cx) = cx.add_window_view({
        let toggled = toggled.clone();
        |_, cx| DismissedFocused {
            focus: cx.focus_handle(),
            toggled,
        }
    });
    let (info, row) = cx.update(|window, cx| {
        window.render_frame(cx);
        (window.find("info").bounds(), window.find("dismissed-0").bounds())
    });

    // The ⓘ keeps the focus a click gives it, and shows its text; the group stays open.
    cx.simulate_click(info.center(), gpui_kit::Modifiers::default());
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("info").focused(), Some(true), "the ⓘ has the focus");
        assert!(window.try_find("info-tip").is_some(), "and shows its text");
    });
    assert_eq!(toggled.get(), 0, "the group stays as it was");

    // A row clicked gives the focus to the list, as before.
    cx.simulate_click(row.center(), gpui_kit::Modifiers::default());
    cx.run_until_parked();
    let list_focused = cx.update(|window, cx| view.read(cx).focus.is_focused(window));
    assert!(list_focused, "a click on a row focuses the list");

    // The group's title keeps the focus a click gives it too, and folds the group.
    let header = gpui_kit::ElementId::from("dismissed");
    let title = cx.update(|window, _| window.find((header.clone(), "title")).bounds());
    cx.simulate_click(title.center(), gpui_kit::Modifiers::default());
    cx.run_until_parked();
    let (list_focused, band_focused) = cx.update(|window, cx| {
        window.render_frame(cx);
        (
            view.read(cx).focus.is_focused(window),
            window.find((header.clone(), "header")).focused(),
        )
    });
    assert!(!list_focused, "the list leaves the focus to the title");
    assert_eq!(band_focused, Some(true), "the title has the focus");
    assert_eq!(toggled.get(), 1, "and folds the group");

    // A button in it, which never takes the focus (gpui-kit's), handles its press: the focus
    // stays where it was, on the title, and the list does not take it.
    let more = cx.update(|window, _| window.find("more").bounds());
    cx.simulate_click(more.center(), gpui_kit::Modifiers::default());
    cx.run_until_parked();
    let (list_focused, title_focused) = cx.update(|window, cx| {
        window.render_frame(cx);
        (
            view.read(cx).focus.is_focused(window),
            window.find((header.clone(), "header")).focused(),
        )
    });
    assert!(!list_focused, "a button's press leaves the list's focus alone");
    assert_eq!(title_focused, Some(true), "the focus stays where it was");
}
