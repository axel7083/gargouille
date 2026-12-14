//! A hover card and a menu never show together: a menu opening (its trigger's or another's,
//! from the pointer or the keyboard) closes the card, no card opens while it is open, and once it
//! closes none comes back by itself: a card opens again as any does, for the pointer resting on
//! its trigger, after the whole delay.

use std::time::Duration;

use gargouille_ui::theme::ThemeMode;
use gargouille_ui::tokens::Space;
use gargouille_ui::{Button, ContextMenu, DropdownMenu, HoverCard, Label, Menu, MenuItem};
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Context, ElementId, Role, TestAppContext, TestSupportExt as _, VisualTestContext, Window, div};

/// A name with a card on hover and a menu on right click, as an item's chip has.
fn reference(name: &'static str) -> impl IntoElement {
    HoverCard::new(
        ElementId::Name(format!("{name}-hover").into()),
        ContextMenu::new(
            ElementId::Name(format!("{name}-menu").into()),
            name,
            Label::new(name).id(name),
            |_, _| Menu::new().item(MenuItem::new("Open")),
        ),
        move |_, _| {
            Label::new("What it is")
                .id(ElementId::Name(format!("{name}-card").into()))
                .into_any_element()
        },
    )
}

/// Two names, a button with a dropdown menu under them, and an empty spot at the top right.
struct References;

impl Render for References {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .p(Space::Xl)
            .flex()
            .flex_col()
            .items_start()
            .gap(Space::Xxl)
            .child(reference("other"))
            .child(reference("name"))
            .child(DropdownMenu::new(Button::new("more", "More"), |_, _| {
                Menu::new().item(MenuItem::new("Open"))
            }))
            .child(
                div()
                    .id("away")
                    .test_support()
                    .absolute()
                    .top_0()
                    .right_0()
                    .size(Space::Xxl),
            )
    }
}

/// Longer than any hover delay of the kit.
const WAIT: Duration = Duration::from_secs(1);

/// Shorter than a card's delay to open (500 ms), longer than its delay to close (200 ms).
const SHORT: Duration = Duration::from_millis(300);

fn setup(cx: &mut TestAppContext) -> &mut VisualTestContext {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| References);
    cx.update(|window, cx| window.render_frame(cx));
    cx
}

/// The pointer moves onto `id` and stays there.
fn rest_on(cx: &mut VisualTestContext, id: &'static str) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.hover(id, cx);
    });
    cx.run_until_parked();
}

fn wait(cx: &mut VisualTestContext, time: Duration) {
    cx.executor().advance_clock(time);
    cx.run_until_parked();
}

/// Whether the card of `name` shows.
fn card_shown(cx: &mut VisualTestContext, name: &str) -> bool {
    let card = ElementId::Name(format!("{name}-card").into());
    cx.update(|window, cx| {
        // The card opens in a frame, and its content is laid out in the next.
        window.render_frame(cx);
        window.render_frame(cx);
        window.try_find(card).is_some_and(|card| card.visible())
    })
}

fn menu_shown(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| {
        window.render_frame(cx);
        !window.find_all_by_role(Role::Menu).is_empty()
    })
}

fn right_click(cx: &mut VisualTestContext, id: &'static str) {
    cx.update(|window, cx| window.right_click(id, cx));
    cx.run_until_parked();
}

fn escape(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!menu_shown(cx), "Escape closes the menu");
}

/// The pointer rests on `name` until its card shows.
fn open_card(cx: &mut VisualTestContext, name: &'static str) {
    rest_on(cx, name);
    wait(cx, WAIT);
    assert!(card_shown(cx, name), "resting on the name shows its card");
}

/// After a menu closed by a key, the pointer moving onto `name` opens its card, after the whole
/// delay to open.
fn moving_onto_opens_the_card(cx: &mut VisualTestContext, name: &'static str) {
    rest_on(cx, name);
    wait(cx, SHORT);
    assert!(!card_shown(cx, name), "not before the delay to open");
    wait(cx, WAIT);
    assert!(card_shown(cx, name), "the pointer moving onto the name opens its card");
}

#[gpui_kit::test]
fn opening_the_menu_hides_the_card_until_it_closes(cx: &mut TestAppContext) {
    let cx = setup(cx);
    open_card(cx, "name");

    right_click(cx, "name");
    assert!(menu_shown(cx), "a right click opens the menu");
    assert!(!card_shown(cx, "name"), "and hides the card");
    rest_on(cx, "name");
    wait(cx, WAIT);
    assert!(menu_shown(cx));
    assert!(
        !card_shown(cx, "name"),
        "the card doesn't come back while the menu is open"
    );

    escape(cx);
    assert!(!card_shown(cx, "name"), "nor at once once the menu closes");
    wait(cx, WAIT);
    assert!(
        !card_shown(cx, "name"),
        "nor by itself later: the last input was a key, so the pointer hovers nothing until it moves"
    );
    moving_onto_opens_the_card(cx, "name");
}

/// A menu closed before the card's delay to close would have run (a quick Escape) brings no card
/// back by itself: the card closed when the menu opened, it doesn't reopen as it was.
#[gpui_kit::test]
fn a_menu_closed_at_once_brings_no_card_back_by_itself(cx: &mut TestAppContext) {
    let cx = setup(cx);
    open_card(cx, "name");

    right_click(cx, "name");
    escape(cx);
    assert!(!card_shown(cx, "name"), "no card right after the menu");
    wait(cx, WAIT);
    assert!(!card_shown(cx, "name"), "nor later");
    moving_onto_opens_the_card(cx, "name");
}

/// A menu closed by a click elsewhere brings no card back: the pointer left the name.
#[gpui_kit::test]
fn a_menu_closed_by_a_click_elsewhere_brings_no_card_back(cx: &mut TestAppContext) {
    let cx = setup(cx);
    open_card(cx, "name");

    right_click(cx, "name");
    cx.update(|window, cx| window.click("away", cx));
    cx.run_until_parked();
    assert!(!menu_shown(cx), "a click elsewhere closes the menu");
    assert!(!card_shown(cx, "name"), "no card flashes back");
    wait(cx, WAIT);
    assert!(!card_shown(cx, "name"), "nor comes back later");
}

/// A menu opened from the keyboard, away from the pointer (the dropdown of a button), closes the
/// card the pointer rests on all the same.
#[gpui_kit::test]
fn a_dropdown_menu_opened_from_the_keyboard_closes_the_card(cx: &mut TestAppContext) {
    let cx = setup(cx);
    open_card(cx, "name");

    // Its only tab stop: the button.
    cx.update(|window, cx| {
        window.focus_next(cx);
        window.render_frame(cx);
        assert_eq!(window.find("more").focused(), Some(true), "Tab reaches the button");
    });
    assert!(card_shown(cx, "name"), "the focus moving leaves the card");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(menu_shown(cx), "Enter on the button opens its menu");
    assert!(!card_shown(cx, "name"), "and closes the card at once");
    wait(cx, WAIT);
    assert!(!card_shown(cx, "name"), "which stays closed while the menu is open");

    escape(cx);
    wait(cx, WAIT);
    assert!(!card_shown(cx, "name"), "nor comes back by itself once it closes");
    moving_onto_opens_the_card(cx, "name");
}

/// While one menu is open, resting on another name opens no card; once it closes, that name's
/// card opens as any does.
#[gpui_kit::test]
fn no_card_opens_while_a_menu_is_open(cx: &mut TestAppContext) {
    let cx = setup(cx);

    right_click(cx, "name");
    rest_on(cx, "other");
    wait(cx, WAIT);
    assert!(menu_shown(cx));
    assert!(
        !card_shown(cx, "other"),
        "no card while the menu of another name is open"
    );

    escape(cx);
    wait(cx, WAIT);
    assert!(!card_shown(cx, "other"), "nor by itself once it closes");
    moving_onto_opens_the_card(cx, "other");
}

/// A menu replaced by another (a right click on another name while it is open) leaves none
/// counted once the second closes: cards open again.
#[gpui_kit::test]
fn cards_open_again_once_a_replaced_menu_closes(cx: &mut TestAppContext) {
    let cx = setup(cx);

    right_click(cx, "name");
    right_click(cx, "other");
    assert!(menu_shown(cx));
    escape(cx);

    rest_on(cx, "away");
    open_card(cx, "name");
}

/// A menu of one window hides no card of another: it covers none of them.
#[gpui_kit::test]
fn a_menu_hides_only_the_cards_of_its_window(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let first = cx.add_window(|_, _| References);
    let second = cx.add_window(|_, _| References);
    let first = &mut VisualTestContext::from_window(first.into(), cx);
    let second = &mut VisualTestContext::from_window(second.into(), cx);
    first.update(|window, cx| window.render_frame(cx));
    second.update(|window, cx| window.render_frame(cx));

    right_click(first, "name");
    assert!(menu_shown(first));
    open_card(second, "name");
}
