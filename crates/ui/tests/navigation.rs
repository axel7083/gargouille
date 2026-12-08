//! The rail and the editor tabs in a window: the keyboard reaches them, shows where it is, and
//! does what a click does.

use gargouille_ui::{Rail, RailItem, Tab, TabBar};
use gpui_kit::assets::IconName;
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Context, TestAppContext, VisualTestContext, Window, div};

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
}

struct Frame {
    place: usize,
    tabs: Vec<&'static str>,
    tab: usize,
}

impl Render for Frame {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let places = ["Inbox", "Sessions", "Views"]
            .into_iter()
            .enumerate()
            .map(|(index, name)| {
                RailItem::new(format!("place-{index}"), IconName::Inbox, name)
                    .active(index == self.place)
                    .on_click(cx.listener(move |frame, _, _, cx| {
                        frame.place = index;
                        cx.notify();
                    }))
            });
        let tabs = self.tabs.iter().map(|name| {
            let name = *name;
            Tab::new(name).on_close(
                format!("Close {name}"),
                cx.listener(move |frame, _, _, cx| {
                    frame.tabs.retain(|tab| *tab != name);
                    frame.tab = frame.tab.min(frame.tabs.len().saturating_sub(1));
                    cx.notify();
                }),
            )
        });
        div()
            .size_full()
            .flex()
            .child(places.fold(Rail::new("rail", "Places"), Rail::item))
            .child(
                tabs.fold(TabBar::new("tabs").label("Open"), TabBar::tab)
                    .selected(self.tab)
                    .on_select(cx.listener(|frame, index, _, cx| {
                        frame.tab = *index;
                        cx.notify();
                    })),
            )
    }
}

fn frame(cx: &mut TestAppContext) -> (gpui_kit::Entity<Frame>, &mut VisualTestContext) {
    init(cx);
    cx.add_window_view(|_, _| Frame {
        place: 0,
        tabs: vec!["Inbox", "acme/widget#42", "acme/widget#7"],
        tab: 1,
    })
}

/// The ids, in order, that Tab focuses from the start, over `stops` presses.
fn tab_order(cx: &mut VisualTestContext, ids: &[&'static str], stops: usize) -> Vec<&'static str> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        (0..stops)
            .filter_map(|_| {
                window.focus_next(cx);
                window.render_frame(cx);
                ids.iter().copied().find(|id| window.find(*id).focused() == Some(true))
            })
            .collect()
    })
}

#[gpui_kit::test]
fn the_keyboard_reaches_every_place_and_enter_goes_there(cx: &mut TestAppContext) {
    let (frame, cx) = frame(cx);
    let order = tab_order(cx, &["place-0", "place-1", "place-2"], 3);
    assert_eq!(order, ["place-0", "place-1", "place-2"], "each place is a tab stop");

    gargouille_ui::test_support::press(cx, "enter");
    assert_eq!(
        cx.read_entity(&frame, |frame, _| frame.place),
        2,
        "Enter goes to the place focused"
    );
}

#[gpui_kit::test]
fn the_tabs_are_one_tab_stop_the_arrows_choose_and_delete_closes(cx: &mut TestAppContext) {
    let (frame, cx) = frame(cx);
    let tabs = [
        "tabs-tab-0",
        "tabs-tab-1",
        "tabs-tab-2",
        "tabs-close-0",
        "tabs-close-1",
        "tabs-close-2",
    ];
    let order = tab_order(cx, &tabs, 6);
    // Past the three places, the chosen tab, then round again: no other tab, no close button.
    assert_eq!(order, ["tabs-tab-1"], "only the chosen tab is a tab stop");
    cx.update(|window, cx| {
        while window.find("tabs-tab-1").focused() != Some(true) {
            window.focus_prev(cx);
            window.render_frame(cx);
        }
    });

    let chosen = |cx: &mut VisualTestContext| cx.read_entity(&frame, |frame, _| frame.tab);
    let focused = |cx: &mut VisualTestContext, id: &'static str| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.find(id).focused()
        })
    };
    cx.simulate_keystrokes("right");
    assert_eq!(chosen(cx), 2);
    assert_eq!(focused(cx, "tabs-tab-2"), Some(true), "the focus goes with the choice");
    cx.simulate_keystrokes("right");
    assert_eq!(chosen(cx), 2, "the last tab stays the last");
    cx.simulate_keystrokes("home");
    assert_eq!(chosen(cx), 0);
    assert_eq!(focused(cx, "tabs-tab-0"), Some(true));
    cx.simulate_keystrokes("end left");
    assert_eq!(chosen(cx), 1);

    cx.simulate_keystrokes("delete");
    assert_eq!(
        cx.read_entity(&frame, |frame, _| frame.tabs.clone()),
        ["Inbox", "acme/widget#7"],
        "Delete closes the tab focused"
    );
}

#[gpui_kit::test]
fn closing_the_last_tab_leaves_the_focus_on_the_one_before(cx: &mut TestAppContext) {
    let (frame, cx) = frame(cx);
    cx.update(|window, cx| {
        window.render_frame(cx);
        while window.find("tabs-tab-1").focused() != Some(true) {
            window.focus_next(cx);
            window.render_frame(cx);
        }
    });
    cx.simulate_keystrokes("end delete");
    assert_eq!(
        cx.read_entity(&frame, |frame, _| frame.tabs.clone()),
        ["Inbox", "acme/widget#42"]
    );
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("tabs-tab-1").focused(), Some(true), "still in the bar");
    });
    cx.simulate_keystrokes("left");
    assert_eq!(cx.read_entity(&frame, |frame, _| frame.tab), 0, "its keys still work");
}

#[gpui_kit::test]
fn a_click_on_a_tab_gives_it_the_focus_with_the_choice(cx: &mut TestAppContext) {
    let (frame, cx) = frame(cx);
    cx.update(|window, cx| {
        window.render_frame(cx);
        while window.find("tabs-tab-1").focused() != Some(true) {
            window.focus_next(cx);
            window.render_frame(cx);
        }
        window.click("tabs-tab-2", cx);
        window.render_frame(cx);
        assert_eq!(window.find("tabs-tab-2").focused(), Some(true));
    });
    assert_eq!(cx.read_entity(&frame, |frame, _| frame.tab), 2);
    cx.simulate_keystrokes("delete");
    assert_eq!(
        cx.read_entity(&frame, |frame, _| frame.tabs.clone()),
        ["Inbox", "acme/widget#42"],
        "Delete closes the tab clicked"
    );
}
