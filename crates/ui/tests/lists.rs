//! Lists in a window: a grouped list is one tab stop whose keys move the selection through the
//! rows of its open groups, the selected row highlighted while the list has the keyboard.

use gargouille_model::{ItemState, ItemType};
use gargouille_ui::{GroupedList, ItemRow, ListBox, ListGroup};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::TestWindowExt as _;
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
    fn row(&self, place: (usize, usize), window: &Window) -> ItemRow {
        let selected = self.selected == Some(place);
        ItemRow::new(
            format!("row-{}-{}", place.0, place.1),
            ItemType::Issue,
            ItemState::Open,
            "An issue",
        )
        .selected(selected)
        .highlighted(selected && ListBox::shows_focus(&self.focus, window))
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
                        .row(self.row((0, 0), window))
                        .row(self.row((0, 1), window)),
                )
                .group(ListGroup::new("handled", "Handled").row(self.row((1, 0), window)))
                .group(
                    ListGroup::new("information", "For your information")
                        .open(true)
                        .row(self.row((2, 0), window)),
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
