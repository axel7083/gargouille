//! Enter and Space as a hand presses them, down then up: a control acts once, a link follows on
//! Enter only. gpui clicks the focused control as the key comes up; a control that also acted on
//! the key down acted twice (a disclosure opened and closed again: nothing happened).

use std::cell::RefCell;
use std::rc::Rc;

use gargouille_ui::test_support::press;
use gargouille_ui::{
    Button, ChoiceCard, Collapsible, ContextChip, IconName, Item, ItemGroup, ItemMark, Label, LinkedItem, LinkedItems,
    RailItem, TextLink,
};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Context, ElementId, TestAppContext, VisualTestContext, Window, div};

type Log = Rc<RefCell<Vec<&'static str>>>;

/// One of each control a click activates, each logging what it did.
struct Controls {
    log: Log,
}

impl Render for Controls {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let log = |name: &'static str, log: &Log| {
            let log = log.clone();
            move || log.borrow_mut().push(name)
        };
        let (link, item, chip, card, rail) = (
            log("link", &self.log),
            log("item", &self.log),
            log("chip", &self.log),
            log("card", &self.log),
            log("rail", &self.log),
        );
        let (row, action) = (log("row", &self.log), log("action", &self.log));
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(TextLink::new("link", "acme/widget#42").on_click(move |_, _, _| link()))
            .child(Item::new("item").title("Open the item").on_click(move |_, _, _| item()))
            .child(ContextChip::new("chip", "KEY-1288").on_remove("Leave out KEY-1288", move |_, _, _| chip()))
            .child(ChoiceCard::new("card", "Push the fix").on_click(move |_, _| card()))
            .child(RailItem::new("rail", IconName::Inbox, "Inbox").on_click(move |_, _, _| rail()))
            .child(
                ItemGroup::new("group", "Connections").item(
                    Item::new("row")
                        .title("github.com")
                        .on_click(move |_, _, _| row())
                        .action(Button::new("row-action", "Replace token").on_click(move |_, _, _| action())),
                ),
            )
            .child(
                Collapsible::new("section", "Checks")
                    .open(true)
                    .content(Label::new("lint passed").id("section-content")),
            )
    }
}

fn controls(cx: &mut TestAppContext) -> (Log, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let log = Log::default();
    let (_, cx) = cx.add_window_view({
        let log = log.clone();
        |_, _| Controls { log }
    });
    cx.update(|window, cx| window.render_frame(cx));
    (log, cx)
}

/// Tab until the element `id` has the focus.
fn focus(cx: &mut VisualTestContext, id: impl Into<ElementId>) {
    let id = id.into();
    let reached = (0..12).any(|_| {
        cx.update(|window, cx| {
            window.focus_next(cx);
            window.render_frame(cx);
            window.find(id.clone()).focused() == Some(true)
        })
    });
    assert!(reached, "Tab reaches {id:?}");
}

#[gpui_kit::test]
fn enter_and_space_act_once_on_each_control(cx: &mut TestAppContext) {
    let (log, cx) = controls(cx);
    for (id, name) in [("item", "item"), ("card", "card"), ("rail", "rail")] {
        focus(cx, id);
        press(cx, "enter");
        press(cx, "space");
        let acted = log.borrow().iter().filter(|done| **done == name).count();
        let expected = if name == "rail" { 1 } else { 2 };
        assert_eq!(acted, expected, "{name}: once for each key it takes");
    }
    focus(cx, ElementId::from((ElementId::from("chip"), "remove")));
    press(cx, "enter");
    assert_eq!(
        log.borrow().iter().filter(|done| **done == "chip").count(),
        1,
        "the chip goes once"
    );
}

#[gpui_kit::test]
fn a_link_follows_on_enter_only(cx: &mut TestAppContext) {
    let (log, cx) = controls(cx);
    focus(cx, "link");
    press(cx, "space");
    assert!(log.borrow().is_empty(), "Space scrolls; it does not follow a link");
    press(cx, "enter");
    assert_eq!(*log.borrow(), ["link"]);
}

#[gpui_kit::test]
fn enter_folds_a_section_and_space_unfolds_it(cx: &mut TestAppContext) {
    let (_, cx) = controls(cx);
    let header = ElementId::from((ElementId::from("section"), "header"));
    focus(cx, header.clone());
    press(cx, "enter");
    cx.update(|window, _| assert_eq!(window.find(header.clone()).expanded(), Some(false), "folded once"));
    press(cx, "space");
    cx.update(|window, _| assert_eq!(window.find(header.clone()).expanded(), Some(true), "unfolded once"));
}

#[gpui_kit::test]
fn enter_on_a_rows_button_presses_the_button_not_the_row(cx: &mut TestAppContext) {
    let (log, cx) = controls(cx);
    focus(cx, "row-action");
    press(cx, "enter");
    assert_eq!(*log.borrow(), ["action"], "the group's row stays as it is");
}

/// A linked item, and one suggested: each logging what was done.
struct Linked {
    log: Log,
}

impl Render for Linked {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let log = |name: &'static str, log: &Log| {
            let log = log.clone();
            move |_: &gpui_kit::ClickEvent, _: &mut Window, _: &mut gpui_kit::App| log.borrow_mut().push(name)
        };
        let mark = || {
            ItemMark::new(
                gargouille_model::ItemType::Issue,
                gargouille_model::ItemState::Open,
                gargouille_ui::samples::GITHUB,
            )
        };
        LinkedItems::new("linked", "Linked")
            .item(
                LinkedItem::new("linked-row", mark(), "acme/widget#7", "Crash on start")
                    .on_click(log("row", &self.log))
                    .action(Button::new("linked-action", "Rerun").on_click(log("action", &self.log))),
            )
            .suggested(
                "Suggested",
                [
                    LinkedItem::new("offered", mark(), "acme/widget#9", "Found in the session")
                        .on_click(log("offered row", &self.log))
                        .suggestion(
                            "Link acme/widget#9",
                            log("link", &self.log),
                            "Dismiss acme/widget#9",
                            log("dismiss", &self.log),
                        ),
                ],
            )
    }
}

fn linked(cx: &mut TestAppContext) -> (Log, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let log = Log::default();
    let (_, cx) = cx.add_window_view({
        let log = log.clone();
        |_, _| Linked { log }
    });
    cx.update(|window, cx| window.render_frame(cx));
    (log, cx)
}

#[gpui_kit::test]
fn enter_on_a_linked_items_button_presses_the_button_not_the_row(cx: &mut TestAppContext) {
    let (log, cx) = linked(cx);
    focus(cx, "linked-action");
    press(cx, "enter");
    assert_eq!(*log.borrow(), ["action"]);
}

#[gpui_kit::test]
fn a_suggestion_is_linked_or_dismissed_by_keyboard_without_opening_it(cx: &mut TestAppContext) {
    let (log, cx) = linked(cx);
    focus(cx, (ElementId::from("offered"), "link"));
    press(cx, "enter");
    focus(cx, (ElementId::from("offered"), "dismiss"));
    press(cx, "space");
    assert_eq!(*log.borrow(), ["link", "dismiss"], "the row stays as it is");
    cx.update(|window, _| {
        assert_eq!(
            window.find((gpui_kit::ElementId::from("offered"), "link")).label(),
            Some("Link acme/widget#9")
        );
    });
}

/// Clicks the middle of `id` with the pointer.
fn click(cx: &mut VisualTestContext, id: impl Into<ElementId>) {
    let id = id.into();
    let at = cx.update(|window, cx| {
        window.render_frame(cx);
        window.find(id).bounds().center()
    });
    cx.simulate_click(at, gpui_kit::Modifiers::default());
}

#[gpui_kit::test]
fn a_click_on_a_suggestions_button_does_not_open_its_row(cx: &mut TestAppContext) {
    let (log, cx) = linked(cx);
    click(cx, (ElementId::from("offered"), "link"));
    click(cx, (ElementId::from("offered"), "dismiss"));
    click(cx, "linked-action");
    assert_eq!(
        *log.borrow(),
        ["link", "dismiss", "action"],
        "the rows stay as they are"
    );
}
