//! A popup (a dropdown menu, a context menu, a popover) opened near the window's edges stays inside
//! the window, at its trigger and clear of it, on the side where it fits, from the first frame it
//! is drawn open (#802).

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
    TopLeft,
    TopRight,
    Middle,
    /// 200 px from the top, at the start.
    Down200,
    BottomLeft,
    BottomRight,
}

/// What the trigger opens.
#[derive(Clone, Copy, PartialEq)]
enum Opens {
    Dropdown,
    Context,
    Popover,
}

#[derive(Clone, Copy)]
struct Edge {
    corner: Corner,
    opens: Opens,
    side: PopoverSide,
    /// The popover's content height.
    tall: Pixels,
    default_open: bool,
}

impl Edge {
    fn new(corner: Corner, opens: Opens) -> Self {
        Self {
            corner,
            opens,
            side: PopoverSide::Below,
            tall: px(160.),
            default_open: false,
        }
    }
}

fn menu() -> Menu {
    Menu::new()
        .item(MenuItem::new("Open in the browser").icon(IconName::ExternalLink))
        .item(MenuItem::new("Copy link").icon(IconName::Copy))
        .item(MenuItem::new("Copy the reference"))
}

impl Render for Edge {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let tall = self.tall;
        let trigger: gpui_kit::AnyElement = match self.opens {
            Opens::Dropdown => {
                DropdownMenu::new(Button::icon("more", IconName::Ellipsis, "More"), |_, _| menu()).into_any_element()
            }
            Opens::Context => {
                ContextMenu::new("more", "More", Label::new("Right click"), |_, _| menu()).into_any_element()
            }
            Opens::Popover => Popover::new("more", Button::new("more-button", "Display"), move |_, _| {
                div()
                    .id("popover-content")
                    .test_support()
                    .w(px(320.))
                    .h(tall)
                    .flex_shrink_0()
                    .child(Label::new("Display options"))
                    .into_any_element()
            })
            .side(self.side)
            .default_open(self.default_open)
            .into_any_element(),
        };
        let root = div().size_full().flex().flex_col().p(px(16.));
        let root = match self.corner {
            Corner::TopLeft => root.items_start(),
            Corner::TopRight => root.items_end(),
            Corner::Middle => root.items_center().justify_center(),
            Corner::Down200 => root.items_start().pt(px(200.)),
            Corner::BottomLeft => root.items_start().justify_end(),
            Corner::BottomRight => root.items_end().justify_end(),
        };
        root.child(div().id("trigger").test_support().child(trigger))
    }
}

fn window(cx: &mut TestAppContext, edge: Edge) -> (gpui_kit::Entity<Edge>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (view, cx) = cx.add_window_view(move |_, _| edge);
    cx.simulate_resize(size(px(640.), px(400.)));
    cx.update(|window, cx| window.render_frame(cx));
    (view, cx)
}

/// Opens it, and draws exactly one frame: the first one it is drawn open in.
fn click(cx: &mut VisualTestContext, opens: Opens) {
    cx.update(|window, cx| {
        match opens {
            Opens::Context => window.right_click("trigger", cx),
            Opens::Dropdown => window.click("more", cx),
            Opens::Popover => window.click("more-button", cx),
        }
        window.render_frame(cx);
    });
}

fn open(cx: &mut TestAppContext, edge: Edge) -> &mut VisualTestContext {
    let (_, cx) = window(cx, edge);
    click(cx, edge.opens);
    cx
}

/// The popup's bounds (a popover's surface), the trigger's and the window's, as last drawn.
fn bounds(cx: &mut VisualTestContext, opens: Opens) -> (Bounds<Pixels>, Bounds<Pixels>, Bounds<Pixels>) {
    cx.update(|window, _| {
        let popup = if opens == Opens::Popover {
            window.find("surface").bounds()
        } else {
            window
                .find_all_by_role(Role::Menu)
                .into_iter()
                .map(|popup| popup.bounds())
                .next()
                .expect("an open menu")
        };
        let trigger = window.find("trigger").bounds();
        (
            popup,
            trigger,
            Bounds::new(gpui_kit::point(px(0.), px(0.)), window.viewport_size()),
        )
    })
}

/// Inside the window, across from its trigger, clear of it; `true` when under it.
fn assert_placed(cx: &mut VisualTestContext, opens: Opens) -> bool {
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
    let (under, over) = (popup.top() >= trigger.bottom(), popup.bottom() <= trigger.top());
    assert!(
        under || over,
        "the popup {popup:?} covers none of its trigger {trigger:?}"
    );
    let gap = px(8.);
    assert!(
        (under && popup.top() - trigger.bottom() <= gap) || (over && trigger.top() - popup.bottom() <= gap),
        "the popup {popup:?} is at its trigger {trigger:?}"
    );
    under
}

#[gpui_kit::test]
fn a_dropdown_menu_at_the_right_edge_opens_under_shifted_in(cx: &mut TestAppContext) {
    let cx = open(cx, Edge::new(Corner::TopRight, Opens::Dropdown));
    assert!(assert_placed(cx, Opens::Dropdown), "under its trigger, room there");
}

#[gpui_kit::test]
fn a_dropdown_menu_at_the_bottom_right_opens_above(cx: &mut TestAppContext) {
    let cx = open(cx, Edge::new(Corner::BottomRight, Opens::Dropdown));
    assert!(!assert_placed(cx, Opens::Dropdown), "above its trigger");
}

#[gpui_kit::test]
fn a_dropdown_menu_at_the_bottom_left_opens_above_from_its_start(cx: &mut TestAppContext) {
    let cx = open(cx, Edge::new(Corner::BottomLeft, Opens::Dropdown));
    assert!(!assert_placed(cx, Opens::Dropdown), "above its trigger");
    let (popup, trigger, _) = bounds(cx, Opens::Dropdown);
    assert_eq!(popup.left(), trigger.left(), "its start edge on its trigger's");
}

#[gpui_kit::test]
fn a_popover_at_the_right_edge_opens_under_shifted_in(cx: &mut TestAppContext) {
    let cx = open(cx, Edge::new(Corner::TopRight, Opens::Popover));
    assert!(assert_placed(cx, Opens::Popover), "under its trigger, room there");
}

#[gpui_kit::test]
fn a_popover_at_the_bottom_right_opens_above(cx: &mut TestAppContext) {
    let cx = open(cx, Edge::new(Corner::BottomRight, Opens::Popover));
    assert!(!assert_placed(cx, Opens::Popover), "above its trigger");
}

#[gpui_kit::test]
fn a_popover_preferring_above_opens_under_at_the_top(cx: &mut TestAppContext) {
    let edge = Edge {
        side: PopoverSide::Above,
        ..Edge::new(Corner::TopLeft, Opens::Popover)
    };
    let cx = open(cx, edge);
    assert!(assert_placed(cx, Opens::Popover), "under its trigger: no room above");
}

#[gpui_kit::test]
fn a_popover_at_its_buttons_end_opens_above_its_end_edges_aligned(cx: &mut TestAppContext) {
    let edge = Edge {
        side: PopoverSide::BelowEnd,
        ..Edge::new(Corner::BottomRight, Opens::Popover)
    };
    let cx = open(cx, edge);
    assert!(!assert_placed(cx, Opens::Popover), "above its trigger");
    let (popup, trigger, _) = bounds(cx, Opens::Popover);
    assert_eq!(popup.right(), trigger.right(), "its end edge on its trigger's");
}

#[gpui_kit::test]
fn a_popover_drawn_open_at_the_bottom_opens_above(cx: &mut TestAppContext) {
    let edge = Edge {
        default_open: true,
        ..Edge::new(Corner::BottomRight, Opens::Popover)
    };
    let (_, cx) = window(cx, edge);
    // Drawn open as it is first drawn, once its trigger is: the frames gpui-kit asks for.
    cx.run_until_parked();
    cx.update(|window, cx| window.render_frame(cx));
    assert!(!assert_placed(cx, Opens::Popover), "above its trigger");
}

#[gpui_kit::test]
fn a_popover_reopened_is_placed_again_in_the_room_it_has_then(cx: &mut TestAppContext) {
    let (_, cx) = window(cx, Edge::new(Corner::Down200, Opens::Popover));
    cx.simulate_resize(size(px(640.), px(600.)));
    cx.update(|window, cx| window.render_frame(cx));
    click(cx, Opens::Popover);
    assert!(assert_placed(cx, Opens::Popover), "under its trigger, room there");
    // Closed, the window shorter: no room under it any more.
    cx.update(|window, cx| window.click("more-button", cx));
    cx.run_until_parked();
    cx.simulate_resize(size(px(640.), px(300.)));
    cx.update(|window, cx| window.render_frame(cx));
    cx.run_until_parked();
    click(cx, Opens::Popover);
    assert!(!assert_placed(cx, Opens::Popover), "above it, where it fits now");
}

#[gpui_kit::test]
fn a_popover_taller_than_either_side_keeps_to_the_larger_one(cx: &mut TestAppContext) {
    let edge = Edge {
        tall: px(600.),
        ..Edge::new(Corner::Middle, Opens::Popover)
    };
    let cx = open(cx, edge);
    // Clear of its trigger, inside the window: no taller than the room on its side, it scrolls.
    assert_placed(cx, Opens::Popover);
    let (popup, _, _) = bounds(cx, Opens::Popover);
    assert!(popup.size.height < px(600.), "capped: {popup:?}");
}

#[gpui_kit::test]
fn a_context_menu_at_the_bottom_right_stays_in_the_window(cx: &mut TestAppContext) {
    let cx = open(cx, Edge::new(Corner::BottomRight, Opens::Context));
    cx.run_until_parked();
    cx.update(|window, cx| window.render_frame(cx));
    let (popup, _, window) = bounds(cx, Opens::Context);
    assert!(
        popup.right() <= window.right() && popup.bottom() <= window.bottom(),
        "the menu {popup:?} keeps inside the window {window:?}"
    );
}
