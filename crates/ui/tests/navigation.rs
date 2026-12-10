//! The rail and the editor tabs in a window: the keyboard reaches them, shows where it is, and
//! does what a click does.

use gargouille_ui::{Rail, RailItem, Sidebar, SidebarGroup, SidebarItem, Tab, TabBar, TabVariant, ViewSwitch};
use gpui_kit::assets::IconName;
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Context, Role, TestAppContext, VisualTestContext, Window, div};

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
            .child(
                places.fold(Rail::new("rail", "Places"), Rail::item).bottom(
                    RailItem::new("place-settings", IconName::Settings, "Settings")
                        .active(self.place == 3)
                        .on_click(cx.listener(|frame, _, _, cx| {
                            frame.place = 3;
                            cx.notify();
                        })),
                ),
            )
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
fn the_rail_is_one_tab_stop_the_arrows_move_and_enter_goes_there(cx: &mut TestAppContext) {
    let (frame, cx) = frame(cx);
    let places = ["place-0", "place-1", "place-2", "place-settings"];
    let order = tab_order(cx, &places, 1);
    assert_eq!(order, ["place-0"], "the place shown is the first tab stop");

    let place = |cx: &mut VisualTestContext| cx.read_entity(&frame, |frame, _| frame.place);
    let focused = |cx: &mut VisualTestContext, id: &'static str| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.find(id).focused()
        })
    };
    gargouille_ui::test_support::press(cx, "down");
    assert_eq!(focused(cx, "place-1"), Some(true), "Down moves the focus");
    assert_eq!(place(cx), 0, "and only the focus");
    gargouille_ui::test_support::press(cx, "end");
    assert_eq!(focused(cx, "place-settings"), Some(true), "the bottom places too");
    gargouille_ui::test_support::press(cx, "down");
    assert_eq!(focused(cx, "place-settings"), Some(true), "the last stays the last");
    gargouille_ui::test_support::press(cx, "home");
    assert_eq!(focused(cx, "place-0"), Some(true));
    gargouille_ui::test_support::press(cx, "down");
    gargouille_ui::test_support::press(cx, "down");
    gargouille_ui::test_support::press(cx, "space");
    assert_eq!(place(cx), 0, "a link takes no Space");
    gargouille_ui::test_support::press(cx, "enter");
    assert_eq!(place(cx), 2, "Enter goes to the place focused");
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.focus_next(cx);
        window.render_frame(cx);
        window.focus_prev(cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("place-2").focused(),
            Some(true),
            "the place shown is the tab stop again"
        );
    });
}

#[gpui_kit::test]
fn the_sidebar_is_one_tab_stop_across_its_groups(cx: &mut TestAppContext) {
    init(cx);
    let (sidebar, cx) = cx.add_window_view(|_, _| Nav { entry: 1 });
    let entries = ["entry-0", "entry-1", "entry-2", "entry-3"];
    let order = tab_order(cx, &entries, 2);
    assert_eq!(order, ["entry-1", "entry-1"], "only the entry shown is a tab stop");
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("entry-1").selected(),
            Some(true),
            "it is marked as where the user is"
        );
    });
    gargouille_ui::test_support::press(cx, "down");
    gargouille_ui::test_support::press(cx, "down");
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("entry-3").focused(),
            Some(true),
            "Down goes on into the next group"
        );
    });
    gargouille_ui::test_support::press(cx, "up");
    gargouille_ui::test_support::press(cx, "enter");
    assert_eq!(
        cx.read_entity(&sidebar, |nav, _| nav.entry),
        2,
        "Enter opens the entry focused"
    );
}

#[gpui_kit::test]
fn a_group_on_its_own_is_one_tab_stop(cx: &mut TestAppContext) {
    init(cx);
    let (group, cx) = cx.add_window_view(|_, _| Group { entry: 0 });
    let order = tab_order(cx, &["entry-0", "entry-1", "entry-2"], 2);
    assert_eq!(order, ["entry-0", "entry-0"], "one tab stop");
    gargouille_ui::test_support::press(cx, "end");
    gargouille_ui::test_support::press(cx, "enter");
    assert_eq!(cx.read_entity(&group, |nav, _| nav.entry), 2);
}

struct Nav {
    entry: usize,
}

impl Render for Nav {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let item = |index: usize, cx: &mut Context<Self>| {
            SidebarItem::new(format!("entry-{index}"), format!("Entry {index}"))
                .active(index == self.entry)
                .on_click(cx.listener(move |nav, _, _, cx| {
                    nav.entry = index;
                    cx.notify();
                }))
        };
        Sidebar::new("nav", "Navigation")
            .group(SidebarGroup::untitled().item(item(0, cx)).item(item(1, cx)))
            .group(SidebarGroup::new("Feeds").item(item(2, cx)).item(item(3, cx)))
    }
}

struct Group {
    entry: usize,
}

impl Render for Group {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        (0..3).fold(SidebarGroup::new("Sections").id("sections"), |group, index| {
            group.item(
                SidebarItem::new(format!("entry-{index}"), format!("Entry {index}"))
                    .active(index == self.entry)
                    .on_click(cx.listener(move |nav, _, _, cx| {
                        nav.entry = index;
                        cx.notify();
                    })),
            )
        })
    }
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
    let order = tab_order(cx, &tabs, 4);
    // Past the rail, the chosen tab, then round again: no other tab, no close button.
    assert_eq!(order, ["tabs-tab-1", "tabs-tab-1"], "only the chosen tab is a tab stop");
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

struct Hosted {
    entry: usize,
}

impl Render for Hosted {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Rows of a list that keeps the keyboard itself (a `GroupedList`): not tab stops.
        div().children((0..2).map(|index| {
            SidebarItem::new(format!("row-{index}"), format!("Row {index}"))
                .active(index == self.entry)
                .on_click(cx.listener(move |hosted, _, _, cx| {
                    hosted.entry = index;
                    cx.notify();
                }))
        }))
    }
}

#[gpui_kit::test]
fn an_entry_outside_a_sidebar_leaves_the_keyboard_to_its_list(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| Hosted { entry: 0 });
    let order = tab_order(cx, &["row-0", "row-1"], 2);
    assert!(order.is_empty(), "no tab stop of its own: {order:?}");
}

#[gpui_kit::test]
fn a_titled_group_on_its_own_is_named_and_skips_what_goes_nowhere(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| Partial);
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("partial").label(), Some("Sections"));
    });
    let order = tab_order(cx, &["p-0", "p-1", "p-2"], 1);
    assert_eq!(order, ["p-0"]);
    gargouille_ui::test_support::press(cx, "down");
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("p-2").focused(),
            Some(true),
            "Down skips the entry that goes nowhere"
        );
    });
}

struct Partial;

impl Render for Partial {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        SidebarGroup::new("Sections")
            .id("partial")
            .item(SidebarItem::new("p-0", "First").active(true).on_click(|_, _, _| {}))
            .item(SidebarItem::new("p-1", "A heading, not a place"))
            .item(SidebarItem::new("p-2", "Second").on_click(|_, _, _| {}))
    }
}

struct Views {
    view: usize,
}

impl Render for Views {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().child(
            ViewSwitch::new("view", "Session view")
                .view("Conversation")
                .view("Changes")
                .view("Files")
                .selected(self.view)
                .on_select(cx.listener(|views, index: &usize, _, cx| {
                    views.view = *index;
                    cx.notify();
                })),
        )
    }
}

#[gpui_kit::test]
fn a_view_switch_is_a_tab_list_of_views_found_by_their_ids(cx: &mut TestAppContext) {
    init(cx);
    let (views, cx) = cx.add_window_view(|_, _| Views { view: 1 });
    cx.update(|window, cx| {
        window.render_frame(cx);
        let list = window.find("view");
        assert_eq!((list.role(), list.label()), (Some(Role::TabList), Some("Session view")));
        let tabs: Vec<_> = ["view-0", "view-1", "view-2"]
            .into_iter()
            .map(|id| {
                let tab = window.find(id);
                (tab.role(), tab.label().map(str::to_owned), tab.selected())
            })
            .collect();
        assert_eq!(
            tabs,
            [
                (Some(Role::Tab), Some("Conversation".to_owned()), Some(false)),
                (Some(Role::Tab), Some("Changes".to_owned()), Some(true)),
                (Some(Role::Tab), Some("Files".to_owned()), Some(false)),
            ]
        );
        let painted: Vec<String> = gpui_kit::base::test_support::texts(window)
            .iter()
            .map(|text| text.text().to_owned())
            .collect();
        assert!(painted.iter().any(|text| text == "Changes"), "{painted:?}");
        window.click("view-2", cx);
    });
    cx.run_until_parked();
    assert_eq!(cx.read_entity(&views, |views, _| views.view), 2);
}

#[gpui_kit::test]
fn a_view_switch_is_one_tab_stop_and_the_arrows_choose(cx: &mut TestAppContext) {
    init(cx);
    let (views, cx) = cx.add_window_view(|_, _| Views { view: 1 });
    let focused = |cx: &mut VisualTestContext, id: &'static str| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.find(id).focused()
        })
    };
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.focus_next(cx);
    });
    assert_eq!(focused(cx, "view-1"), Some(true), "the shown view is the tab stop");
    cx.update(|window, cx| window.focus_next(cx));
    assert_eq!(focused(cx, "view-1"), Some(true), "and the only one");
    let chosen = |cx: &mut VisualTestContext| cx.read_entity(&views, |views, _| views.view);
    cx.simulate_keystrokes("right");
    assert_eq!(chosen(cx), 2);
    assert_eq!(focused(cx, "view-2"), Some(true), "the focus goes with the choice");
    cx.simulate_keystrokes("home");
    assert_eq!(chosen(cx), 0);
    cx.simulate_keystrokes("end left");
    assert_eq!(chosen(cx), 1);
    assert_eq!(focused(cx, "view-1"), Some(true));
}

/// A tab bar of each look, each named.
struct Bars {
    chosen: [usize; 3],
}

impl Render for Bars {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bar = |at: usize, id: &'static str, variant: TabVariant, label: &'static str, cx: &mut Context<Self>| {
            TabBar::new(id)
                .variant(variant)
                .label(label)
                .tab(Tab::new("List"))
                .tab(Tab::new("Tree"))
                .tab(Tab::new("Board"))
                .selected(self.chosen[at])
                .on_select(cx.listener(move |bars, index: &usize, _, cx| {
                    bars.chosen[at] = *index;
                    cx.notify();
                }))
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(bar(0, "editor", TabVariant::Editor, "Open items", cx))
            .child(bar(1, "underline", TabVariant::Underline, "Item views", cx))
            .child(
                div()
                    .flex()
                    .child(bar(2, "segmented", TabVariant::Segmented, "Show the files as", cx)),
            )
    }
}

#[gpui_kit::test]
fn every_tab_bar_is_a_tab_list_named_by_its_label(cx: &mut TestAppContext) {
    init(cx);
    let (bars, cx) = cx.add_window_view(|_, _| Bars { chosen: [0, 1, 0] });
    cx.update(|window, cx| {
        window.render_frame(cx);
        for (id, label) in [
            ("editor", "Open items"),
            ("underline", "Item views"),
            ("segmented", "Show the files as"),
        ] {
            let list = window.find(id);
            assert_eq!(
                (list.role(), list.label()),
                (Some(Role::TabList), Some(label)),
                "the {id} bar is a tab list named by its label"
            );
        }
        let names: Vec<_> = window
            .elements()
            .iter()
            .filter(|element| {
                element.role() == Some(Role::Tab) && element.path().iter().any(|id| *id == "underline".into())
            })
            .map(|tab| (tab.label().map(str::to_owned), tab.selected()))
            .collect();
        assert_eq!(
            names,
            [
                (Some("List".to_owned()), Some(false)),
                (Some("Tree".to_owned()), Some(true)),
                (Some("Board".to_owned()), Some(false)),
            ],
            "its tabs are in it, named, the chosen one selected"
        );
    });
    // A click on a tab chooses it, in every look.
    for (at, id) in [(1, "underline"), (2, "segmented")] {
        let board = cx.update(|window, cx| {
            window.render_frame(cx);
            window
                .elements()
                .into_iter()
                .find(|element| {
                    element.role() == Some(Role::Tab)
                        && element.label() == Some("Board")
                        && element.path().iter().any(|part| *part == id.into())
                })
                .expect("a Board tab")
                .bounds()
                .center()
        });
        cx.simulate_click(board, gpui_kit::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(
            cx.read_entity(&bars, |bars, _| bars.chosen[at]),
            2,
            "the {id} bar's Board is chosen"
        );
    }
    // From the keyboard, as the editor's: the clicked tab has the focus, Left chooses the one
    // before.
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("segmented-tab-2").focused(), Some(true));
    });
    cx.simulate_keystrokes("left");
    assert_eq!(
        cx.read_entity(&bars, |bars, _| bars.chosen[2]),
        1,
        "Left chooses the tab before"
    );
}
