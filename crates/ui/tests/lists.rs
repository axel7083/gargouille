//! Lists in a window: a grouped list is one tab stop whose keys move the selection through the
//! rows of its open groups, the selected row highlighted while the list has the keyboard.

use gargouille_model::{ItemState, ItemType};
use gargouille_ui::{GroupedList, ItemRow, ListBox, ListGroup, Menu, MenuItem};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Context, FocusHandle, TestAppContext, Window, div};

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

impl Render for Inbox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
                        .row(self.row((0, 0), window, cx))
                        .row(self.row((0, 1), window, cx)),
                )
                .group(ListGroup::new("handled", "Handled").row(self.row((1, 0), window, cx)))
                .group(
                    ListGroup::new("information", "For your information")
                        .open(true)
                        .row(self.row((2, 0), window, cx)),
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
