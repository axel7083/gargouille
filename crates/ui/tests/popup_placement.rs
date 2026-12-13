//! A popup (a dropdown menu, a context menu, a popover) opened near the window's right or bottom
//! edge stays inside the window, still anchored at its trigger (#802).

#![expect(clippy::disallowed_methods, reason = "a window's geometry, in pixels")]

use gargouille_ui::{Button, ContextMenu, DropdownMenu, Label, Menu, MenuItem, Popover, PopoverSide};
use gpui_kit::assets::IconName;
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    Bounds, Context, Pixels, Role, TestAppContext, TestSupportExt as _, VisualTestContext, Window, div, px, size,
};

/// Where the trigger sits in the window.
#[derive(Clone, Copy)]
enum Corner {
    TopRight,
    BottomRight,
    BottomLeft,
}

/// What the trigger opens.
#[derive(Clone, Copy)]
enum Opens {
    Dropdown,
    Context,
    Popover,
}

struct Edge {
    corner: Corner,
    opens: Opens,
}

fn menu() -> Menu {
    Menu::new()
        .item(MenuItem::new("Open in the browser").icon(IconName::ExternalLink))
        .item(MenuItem::new("Copy link").icon(IconName::Copy))
        .item(MenuItem::new("Copy the reference"))
}

impl Render for Edge {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let trigger: gpui_kit::AnyElement = match self.opens {
            Opens::Dropdown => {
                DropdownMenu::new(Button::icon("more", IconName::Ellipsis, "More"), |_, _| menu()).into_any_element()
            }
            Opens::Context => {
                ContextMenu::new("more", "More", Label::new("Right click"), |_, _| menu()).into_any_element()
            }
            Opens::Popover => Popover::new("more", Button::new("more-button", "Display"), |_, _| {
                div()
                    .id("popover-content")
                    .test_support()
                    .w(px(320.))
                    .h(px(160.))
                    .child(Label::new("Display options"))
                    .into_any_element()
            })
            .side(PopoverSide::Below)
            .into_any_element(),
        };
        let root = div().size_full().flex().flex_col().p(px(16.));
        let root = match self.corner {
            Corner::TopRight => root.items_end(),
            Corner::BottomRight => root.items_end().justify_end(),
            Corner::BottomLeft => root.items_start().justify_end(),
        };
        root.child(div().id("trigger").test_support().child(trigger))
    }
}

fn open(cx: &mut TestAppContext, corner: Corner, opens: Opens) -> &mut VisualTestContext {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(move |_, _| Edge { corner, opens });
    cx.simulate_resize(size(px(640.), px(400.)));
    cx.update(|window, cx| {
        window.render_frame(cx);
        match opens {
            Opens::Context => window.right_click("trigger", cx),
            Opens::Dropdown => window.click("more", cx),
            Opens::Popover => window.click("more-button", cx),
        }
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.render_frame(cx));
    cx.run_until_parked();
    cx
}

/// The popup's bounds, the trigger's and the window's.
fn bounds(cx: &mut VisualTestContext, opens: Opens) -> (Bounds<Pixels>, Bounds<Pixels>, Bounds<Pixels>) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        let popup = match opens {
            Opens::Popover => window.find("popover-content").bounds(),
            _ => window
                .find_all_by_role(Role::Menu)
                .into_iter()
                .map(|menu| menu.bounds())
                .next()
                .expect("an open menu"),
        };
        let trigger = window.find("trigger").bounds();
        (
            popup,
            trigger,
            Bounds::new(gpui_kit::point(px(0.), px(0.)), window.viewport_size()),
        )
    })
}

fn assert_inside_and_anchored(cx: &mut VisualTestContext, opens: Opens) {
    let (popup, trigger, window) = bounds(cx, opens);
    assert!(
        popup.left() >= window.left() && popup.right() <= window.right(),
        "the popup {popup:?} keeps inside the window {window:?} across"
    );
    assert!(
        popup.top() >= window.top() && popup.bottom() <= window.bottom(),
        "the popup {popup:?} keeps inside the window {window:?} down"
    );
    assert!(
        popup.left() < trigger.right() && popup.right() > trigger.left(),
        "the popup {popup:?} is across from its trigger {trigger:?}"
    );
    // The gap, and a popover's padding around its content.
    let gap = px(24.);
    assert!(
        (popup.top() - trigger.bottom()).abs() <= gap || (trigger.top() - popup.bottom()).abs() <= gap,
        "the popup {popup:?} touches its trigger's top or bottom {trigger:?}"
    );
}

#[gpui_kit::test]
fn a_dropdown_menu_at_the_right_edge_stays_in_the_window(cx: &mut TestAppContext) {
    let cx = open(cx, Corner::TopRight, Opens::Dropdown);
    assert_inside_and_anchored(cx, Opens::Dropdown);
    let (popup, trigger, _) = bounds(cx, Opens::Dropdown);
    assert!(popup.top() >= trigger.bottom(), "under its trigger, room there");
}

#[gpui_kit::test]
fn a_dropdown_menu_at_the_bottom_right_opens_above(cx: &mut TestAppContext) {
    let cx = open(cx, Corner::BottomRight, Opens::Dropdown);
    assert_inside_and_anchored(cx, Opens::Dropdown);
    let (popup, trigger, _) = bounds(cx, Opens::Dropdown);
    assert!(popup.bottom() <= trigger.top(), "above its trigger");
}

#[gpui_kit::test]
fn a_dropdown_menu_at_the_bottom_left_opens_above_from_its_start(cx: &mut TestAppContext) {
    let cx = open(cx, Corner::BottomLeft, Opens::Dropdown);
    assert_inside_and_anchored(cx, Opens::Dropdown);
    let (popup, trigger, _) = bounds(cx, Opens::Dropdown);
    assert_eq!(popup.left(), trigger.left(), "its start edge on its trigger's");
}

#[gpui_kit::test]
fn a_popover_at_the_right_edge_stays_in_the_window(cx: &mut TestAppContext) {
    let cx = open(cx, Corner::TopRight, Opens::Popover);
    assert_inside_and_anchored(cx, Opens::Popover);
}

#[gpui_kit::test]
fn a_popover_at_the_bottom_right_opens_above(cx: &mut TestAppContext) {
    let cx = open(cx, Corner::BottomRight, Opens::Popover);
    assert_inside_and_anchored(cx, Opens::Popover);
    let (popup, trigger, _) = bounds(cx, Opens::Popover);
    assert!(popup.bottom() <= trigger.top(), "above its trigger");
}

#[gpui_kit::test]
fn a_context_menu_at_the_bottom_right_stays_in_the_window(cx: &mut TestAppContext) {
    let cx = open(cx, Corner::BottomRight, Opens::Context);
    let (popup, _, window) = bounds(cx, Opens::Context);
    assert!(
        popup.right() <= window.right() && popup.bottom() <= window.bottom(),
        "the menu {popup:?} keeps inside the window {window:?}"
    );
}
