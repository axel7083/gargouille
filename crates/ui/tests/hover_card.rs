//! A hover card and a context menu never show together: opening the menu of what a card is
//! about hides the card, and the card doesn't come back while the menu is open.

use std::time::Duration;

use gargouille_ui::{ContextMenu, HoverCard, Label, Menu, MenuItem};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Context, Role, TestAppContext, VisualTestContext, Window, div};

/// A name with a card on hover and a menu on right click, as an item's chip has.
struct Reference;

impl Render for Reference {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .p(gargouille_ui::tokens::Space::Xl)
            .child(HoverCard::new(
                "hover",
                ContextMenu::new(
                    "menu",
                    "acme/widget#42",
                    Label::new("acme/widget#42").id("name"),
                    |_, _| Menu::new().item(MenuItem::new("Open")),
                ),
                |_, _| Label::new("What #42 is").id("card").into_any_element(),
            ))
    }
}

/// Longer than any hover delay of the kit.
const WAIT: Duration = Duration::from_secs(1);

/// The pointer moves onto the name and stays there.
fn rest_on_the_name(cx: &mut VisualTestContext) {
    let at = cx.update(|window, _| window.find("name").bounds().center());
    cx.simulate_mouse_move(at, None, gpui_kit::Modifiers::none());
    cx.run_until_parked();
}

fn card_shown(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| {
        // The card opens in a frame, and its content is laid out in the next.
        window.draw(cx).clear(cx);
        window.draw(cx).clear(cx);
        window.try_find("card").is_some_and(|card| card.visible())
    })
}

fn menu_shown(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        !window.find_all_by_role(Role::Menu).is_empty()
    })
}

#[gpui_kit::test]
fn opening_the_menu_hides_the_card_until_it_closes(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| Reference);
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    rest_on_the_name(cx);
    cx.executor().advance_clock(WAIT);
    cx.run_until_parked();
    assert!(card_shown(cx), "resting on the name shows its card");

    cx.update(|window, cx| window.right_click("name", cx));
    cx.run_until_parked();
    assert!(menu_shown(cx), "a right click opens the menu");
    assert!(!card_shown(cx), "and hides the card");
    rest_on_the_name(cx);
    cx.executor().advance_clock(WAIT);
    cx.run_until_parked();
    assert!(menu_shown(cx));
    assert!(!card_shown(cx), "the card doesn't come back while the menu is open");

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!menu_shown(cx), "Escape closes the menu");
}
