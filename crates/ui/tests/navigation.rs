//! The rail and the editor tabs in a window: the keyboard reaches them, shows where it is, and
//! does what a click does.

use gargouille_model::{ItemState, ItemType};
use gargouille_ui::{
    AgentState, ItemMark, Rail, RailItem, Sidebar, SidebarGroup, SidebarItem, Tab, TabBar, TabVariant, ViewSwitch,
    samples,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::TestWindowExt as _;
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
                tabs.fold(TabBar::new("tabs", "Open"), TabBar::tab)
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
    chosen: [usize; 2],
}

impl Render for Bars {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bar = |at: usize, id: &'static str, variant: TabVariant, label: &'static str, cx: &mut Context<Self>| {
            TabBar::new(id, label)
                .variant(variant)
                .tab(Tab::new("Conversation"))
                .tab(Tab::new("Commits"))
                .tab(Tab::new("Files"))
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
            .child(bar(1, "underline", TabVariant::Underline, "Pull request views", cx))
    }
}

#[gpui_kit::test]
fn every_tab_bar_is_a_tab_list_named_by_its_label(cx: &mut TestAppContext) {
    init(cx);
    let (bars, cx) = cx.add_window_view(|_, _| Bars { chosen: [0, 1] });
    cx.update(|window, cx| {
        window.render_frame(cx);
        for (id, label) in [("editor", "Open items"), ("underline", "Pull request views")] {
            let list = window.find(id);
            assert_eq!(
                (list.role(), list.label()),
                (Some(Role::TabList), Some(label)),
                "the {id} bar is a tab list named by its label"
            );
        }
        let tabs: Vec<_> = ["underline-tab-0", "underline-tab-1", "underline-tab-2"]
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
                (Some(Role::Tab), Some("Commits".to_owned()), Some(true)),
                (Some(Role::Tab), Some("Files".to_owned()), Some(false)),
            ],
            "its tabs are in it, named, the chosen one selected"
        );
    });
    // A click chooses a tab of the underlined bar; the arrows then go from it, as the editor's.
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click("underline-tab-2", cx);
    });
    cx.run_until_parked();
    let chosen = |cx: &mut VisualTestContext| cx.read_entity(&bars, |bars, _| bars.chosen[1]);
    assert_eq!(chosen(cx), 2, "a click chooses Files");
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("underline-tab-2").focused(), Some(true));
    });
    cx.simulate_keystrokes("left");
    assert_eq!(chosen(cx), 1, "Left chooses the tab before");
    cx.simulate_keystrokes("home");
    assert_eq!(chosen(cx), 0, "Home chooses the first");
}

/// Fourteen open tabs in a bar narrower than them, the twelfth chosen.
struct Many {
    chosen: usize,
}

/// The titles of [`Many`]'s tabs: long ones, as an item's.
const MANY: [&str; 14] = [
    "ui: a LabelTag longer than its line is cut with an ellipsis",
    "ui: Select with groups (section headers)",
    "ui: a counts-only diff stat (+N −M)",
    "app: collapse the side panel; remember it",
    "ui: PanelHeader/SidePanel get a collapse button",
    "Side panel: a collapse button",
    "app: agent picker on a conversation start",
    "ui: ConversationStart takes an agent picker",
    "Views: the preview's head overflows in a view's tab",
    "Details: an item's changes coloured",
    "app: discussion order and composer position",
    "ui: Comment folds to one line",
    "Discussion: bots' comments folded by default",
    "app: check menu: Re-run, Open in the browser",
];

impl Render for Many {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs = MANY
            .iter()
            .map(|title| Tab::new(*title).on_close("Close", |_, _, _| {}));
        div().size_full().child(
            tabs.fold(TabBar::new("many", "Open"), TabBar::tab)
                .w(gargouille_ui::tokens::Width::Dialog)
                .trailing(
                    gpui_kit::TestSupportExt::test_support(div().id("many-trailing"))
                        .size(gargouille_ui::tokens::Space::Lg),
                )
                .selected(self.chosen)
                .on_select(cx.listener(|many, index: &usize, _, cx| {
                    many.chosen = *index;
                    cx.notify();
                })),
        )
    }
}

/// Draws `cx`'s window: twice, as the app does when the strip asks for it (its scroll and fades
/// follow its layout, a frame later).
fn settle(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
    });
}

/// Whether the tab `id` is in view in the strip of the bar `many`, clear of its fades.
fn in_view(cx: &mut VisualTestContext, id: &'static str) -> bool {
    cx.update(|window, _| {
        let fade = gargouille_ui::tokens::Space::Xl.rems().to_pixels(window.rem_size());
        let (strip, tab) = (window.find("many-tabs").bounds(), window.find(id).bounds());
        // The first tab, at the strip's start, has no fade before it.
        let start = if id == "many-tab-0" {
            strip.left()
        } else {
            strip.left() + fade
        };
        tab.left() >= start && tab.right() <= strip.right() - fade
    })
}

/// Whether the bar `bar` shows its fade at its start and at its end.
fn fades(cx: &mut VisualTestContext, bar: &str) -> (bool, bool) {
    let (start, end) = (format!("{bar}-fade-start"), format!("{bar}-fade-end"));
    cx.update(|window, _| (window.try_find(start).is_some(), window.try_find(end).is_some()))
}

#[gpui_kit::test]
fn many_tabs_keep_their_width_and_the_chosen_one_is_scrolled_into_view(cx: &mut TestAppContext) {
    init(cx);
    let (many, cx) = cx.add_window_view(|_, _| Many { chosen: 11 });
    settle(cx);
    assert!(in_view(cx, "many-tab-11"), "the chosen tab, in view clear of the fades");
    assert_eq!(fades(cx, "many"), (true, true), "cut at both ends");
    cx.update(|window, _| {
        let widest = gargouille_ui::tokens::Width::Sidebar
            .rems()
            .to_pixels(window.rem_size());
        for index in 0..MANY.len() {
            let width = window.find(format!("many-tab-{index}")).bounds().size.width;
            assert!(
                (width - widest).abs() < widest * 0.01,
                "tab {index} is {width:?} wide: a long title, cut at the widest a tab gets"
            );
        }
        let (bar, trailing) = (window.find("many").bounds(), window.find("many-trailing").bounds());
        assert!(trailing.right() <= bar.right(), "the trailing part stays in the bar");
    });

    // Choosing the first tab brings it into view; the strip is cut only at its end.
    cx.update(|_, cx| {
        many.update(cx, |many, cx| {
            many.chosen = 0;
            cx.notify();
        });
    });
    settle(cx);
    assert!(in_view(cx, "many-tab-0"), "the newly chosen tab, in view");
    assert_eq!(fades(cx, "many"), (false, true));

    // The wheel scrolls the strip, the fades following it.
    cx.update(|window, cx| {
        window.scroll(
            "many-tabs",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(pixels(0.), pixels(-20000.))),
            cx,
        );
    });
    settle(cx);
    assert!(!in_view(cx, "many-tab-0"), "scrolled by the wheel");
    assert_eq!(fades(cx, "many"), (true, false), "at the end, cut only at its start");

    // The keyboard coming to the bar brings the chosen tab, its tab stop, into view.
    cx.update(|window, cx| {
        for _ in 0..4 {
            if window.find("many-tab-0").focused() == Some(true) {
                break;
            }
            window.focus_next(cx);
            window.render_frame(cx);
        }
    });
    settle(cx);
    assert!(in_view(cx, "many-tab-0"), "the focused tab, in view");
}

#[gpui_kit::test]
fn a_few_tabs_keep_their_titles_width_without_fades(cx: &mut TestAppContext) {
    let (_, cx) = frame(cx);
    settle(cx);
    cx.update(|window, _| {
        let field = gargouille_ui::tokens::Width::Field.rems().to_pixels(window.rem_size());
        let inbox = window.find("tabs-tab-0").bounds().size.width;
        assert!(inbox < field, "a short title's tab is as wide as it: {inbox:?}");
    });
    assert_eq!(fades(cx, "tabs"), (false, false), "nothing is cut");
    // The wheel over a bar that fits does not fake a cut edge.
    cx.update(|window, cx| {
        window.scroll(
            "tabs-tabs",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(pixels(0.), pixels(-200.))),
            cx,
        );
    });
    settle(cx);
    assert_eq!(fades(cx, "tabs"), (false, false), "still nothing cut");
}

/// A distance on screen, in a test: how far to scroll.
#[expect(clippy::disallowed_methods, reason = "a test's positions, not sizes drawn")]
fn pixels(value: f32) -> gpui_kit::Pixels {
    gpui_kit::px(value)
}

/// Three tabs, each with a menu naming it.
struct Menus {
    chosen: usize,
}

impl Render for Menus {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs = ["Inbox", "acme/widget#42", "acme/widget#7"].map(|name| {
            Tab::new(name).context_menu(move |_, _| {
                gargouille_ui::Menu::new()
                    .item(gargouille_ui::MenuItem::new(format!("Close {name}")))
                    .item(gargouille_ui::MenuItem::new("Close other tabs"))
            })
        });
        div().size_full().child(
            tabs.into_iter()
                .fold(TabBar::new("menus", "Open"), TabBar::tab)
                .selected(self.chosen)
                .on_select(cx.listener(|menus, index: &usize, _, cx| {
                    menus.chosen = *index;
                    cx.notify();
                })),
        )
    }
}

/// Whether the menu item `label` is drawn.
fn menu_shows(cx: &mut VisualTestContext, label: &str) -> bool {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        gpui_kit::test::TestQueryExt::try_find_by_label(window, label).is_some()
    })
}

#[gpui_kit::test]
fn a_tab_opens_its_menu_by_right_click_and_shift_f10(cx: &mut TestAppContext) {
    init(cx);
    let (menus, cx) = cx.add_window_view(|_, _| Menus { chosen: 0 });
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.right_click("menus-tab-1", cx);
    });
    assert!(menu_shows(cx, "Close acme/widget#42"), "the right-clicked tab's menu");
    assert!(!menu_shows(cx, "Close Inbox"), "not another tab's");
    cx.update(|window, _| {
        assert_eq!(
            window.find("menus-tab-1").expanded(),
            Some(true),
            "the tab shows its menu is open"
        );
        assert_eq!(window.find("menus-tab-0").expanded(), Some(false));
        // The tab list holds its tabs only: no group around a tab with a menu.
        let groups: Vec<_> = gpui_kit::base::test_support::snapshots(window)
            .into_iter()
            .filter(|element| {
                element.role() == Some(Role::Group) && element.path().contains(&gpui_kit::ElementId::from("menus"))
            })
            .map(|element| element.path().to_vec())
            .collect();
        assert!(groups.is_empty(), "groups in the tab list: {groups:?}");
    });
    assert_eq!(
        cx.read_entity(&menus, |menus, _| menus.chosen),
        0,
        "a right click does not choose the tab"
    );
    cx.simulate_keystrokes("escape");
    assert!(!menu_shows(cx, "Close acme/widget#42"), "Escape closes it");
    cx.update(|window, _| {
        assert_eq!(
            window.find("menus-tab-1").expanded(),
            Some(false),
            "closed, the tab says so"
        );
    });

    // From the keyboard: the chosen tab has the focus, Shift+F10 opens its menu, Escape gives
    // the focus back to it.
    cx.update(|window, cx| {
        window.render_frame(cx);
        for _ in 0..4 {
            if window.find("menus-tab-0").focused() == Some(true) {
                break;
            }
            window.focus_next(cx);
            window.render_frame(cx);
        }
        assert_eq!(
            window.find("menus-tab-0").focused(),
            Some(true),
            "the keyboard is on the chosen tab"
        );
    });
    cx.simulate_keystrokes("right");
    cx.simulate_keystrokes("shift-f10");
    assert!(menu_shows(cx, "Close acme/widget#42"), "the focused tab's menu");
    cx.simulate_keystrokes("escape");
    assert!(!menu_shows(cx, "Close acme/widget#42"));
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("menus-tab-1").focused(),
            Some(true),
            "the focus is back on the tab"
        );
    });
}

/// Each view's actions, naming it.
fn view_menu(name: &'static str) -> impl Fn(&mut Window, &mut gpui_kit::App) -> gargouille_ui::Menu + 'static {
    move |_, _| {
        gargouille_ui::Menu::new()
            .item(gargouille_ui::MenuItem::new(format!("Edit {name}")))
            .item(gargouille_ui::MenuItem::new("Hide this view"))
    }
}

const VIEWS: [&str; 3] = [
    "Open PRs I wrote",
    "Open PRs I'm asked to review",
    "Open issues assigned to me",
];

/// The Views list in a sidebar group, the first view where the user is.
struct ViewsGroup {
    chosen: usize,
}

impl Render for ViewsGroup {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let group = VIEWS
            .iter()
            .enumerate()
            .fold(SidebarGroup::new("Views"), |group, (at, name)| {
                group.item(
                    SidebarItem::new(("view", at), *name)
                        .active(at == self.chosen)
                        .on_click(cx.listener(move |views, _, _, cx| {
                            views.chosen = at;
                            cx.notify();
                        }))
                        .context_menu(view_menu(name)),
                )
            });
        div().size_full().child(group.id("views"))
    }
}

/// Whether the menu entry `label` is drawn.
fn entry_shows(cx: &mut VisualTestContext, label: &str) -> bool {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        gpui_kit::test::TestQueryExt::find_all_by_label(window, label)
            .iter()
            .any(|entry| entry.role() == Some(Role::MenuItem))
    })
}

#[gpui_kit::test]
fn a_sidebar_entry_opens_its_menu_by_right_click_and_shift_f10(cx: &mut TestAppContext) {
    init(cx);
    let (views, cx) = cx.add_window_view(|_, _| ViewsGroup { chosen: 0 });
    let view = |at: usize| gpui_kit::ElementId::from(("view", at));
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.right_click(view(1), cx);
    });
    assert!(
        entry_shows(cx, "Edit Open PRs I'm asked to review"),
        "the right-clicked entry's menu"
    );
    assert!(!entry_shows(cx, "Edit Open PRs I wrote"), "not another entry's");
    cx.update(|window, _| {
        assert_eq!(
            window.find(view(1)).expanded(),
            Some(true),
            "the entry shows its menu is open"
        );
        assert_eq!(window.find(view(0)).expanded(), Some(false));
        // The group holds its entries only: no group around an entry with a menu.
        let groups = gpui_kit::base::test_support::snapshots(window)
            .into_iter()
            .filter(|element| element.role() == Some(Role::Group))
            .count();
        assert_eq!(groups, 1, "only the Views group");
    });
    assert_eq!(
        cx.read_entity(&views, |views, _| views.chosen),
        0,
        "a right click does not open the view"
    );
    cx.simulate_keystrokes("escape");
    assert!(
        !entry_shows(cx, "Edit Open PRs I'm asked to review"),
        "Escape closes it"
    );

    // From the keyboard: Tab reaches the entry where the user is, the arrows move, Shift+F10
    // opens the focused entry's menu, Escape gives the focus back to it.
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.blur(cx);
        window.render_frame(cx);
        window.focus_next(cx);
        window.render_frame(cx);
        assert_eq!(
            window.find(view(0)).focused(),
            Some(true),
            "Tab: the entry where the user is"
        );
    });
    cx.simulate_keystrokes("down");
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find(view(1)).focused(), Some(true), "the arrows move");
    });
    cx.simulate_keystrokes("shift-f10");
    assert!(
        entry_shows(cx, "Edit Open PRs I'm asked to review"),
        "the focused entry's menu"
    );
    cx.simulate_keystrokes("escape");
    assert!(!entry_shows(cx, "Edit Open PRs I'm asked to review"));
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find(view(1)).focused(),
            Some(true),
            "the focus is back on the entry"
        );
    });
}

/// The Views list as the app's side panel draws it: entries of a grouped list, the list
/// keeping the keyboard and the selection.
struct ViewsList {
    focus: gpui_kit::FocusHandle,
    selected: Option<(usize, usize)>,
}

impl Render for ViewsList {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.selected;
        let row = move |at: usize, _: &mut Window, _: &mut gpui_kit::App| {
            SidebarItem::new(("list-view", at), VIEWS[at])
                .active(selected == Some((0, at)))
                .on_click(|_, _, _| {})
                .context_menu(view_menu(VIEWS[at]))
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                gargouille_ui::GroupedList::new("views-list", "Views")
                    .group(
                        gargouille_ui::ListGroup::new("views-group", "GitHub")
                            .open(true)
                            .rows(VIEWS.len(), row),
                    )
                    .keys(
                        &self.focus,
                        self.selected,
                        cx.listener(|views, place: &(usize, usize), _, cx| {
                            views.selected = Some(*place);
                            cx.notify();
                        }),
                    ),
            )
            // An entry on its own, where the user is, drawn after the list: not one of its rows.
            .child(
                SidebarItem::new("bare", "Connections")
                    .active(true)
                    .on_click(|_, _, _| {})
                    .context_menu(view_menu("Connections")),
            )
    }
}

#[gpui_kit::test]
fn shift_f10_in_a_list_of_entries_opens_the_selected_ones_menu(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, cx| ViewsList {
        focus: cx.focus_handle(),
        selected: Some((0, 0)),
    });
    cx.update(|window, cx| {
        window.render_frame(cx);
        for _ in 0..4 {
            if window.find("views-list").focused() == Some(true) {
                break;
            }
            window.focus_next(cx);
            window.render_frame(cx);
        }
        assert_eq!(
            window.find("views-list").focused(),
            Some(true),
            "the list has the keyboard"
        );
    });
    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    cx.simulate_keystrokes("shift-f10");
    assert!(
        entry_shows(cx, "Edit Open PRs I'm asked to review"),
        "the selected entry's menu"
    );
    assert!(
        !entry_shows(cx, "Edit Connections"),
        "not that of an entry drawn after the list"
    );
    cx.simulate_keystrokes("escape");
    assert!(
        !entry_shows(cx, "Edit Open PRs I'm asked to review"),
        "Escape closes it"
    );
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("views-list").focused(),
            Some(true),
            "the focus is back on the list"
        );
    });
}

/// Closable tabs, each known by its name, with a menu that closes it or the others; the chosen
/// one follows as the app's does: a tab closed before it moves it down a place, and the chosen
/// one closed, the one taking its place is chosen.
struct Closing {
    tabs: Vec<&'static str>,
    chosen: usize,
}

impl Closing {
    /// Keeps the tabs `keep` says.
    fn keep(&mut self, keep: impl Fn(usize) -> bool, cx: &mut Context<Self>) {
        let before = (0..self.chosen).filter(|index| !keep(*index)).count();
        let mut index = 0;
        self.tabs.retain(|_| {
            index += 1;
            keep(index - 1)
        });
        self.chosen = (self.chosen - before).min(self.tabs.len().saturating_sub(1));
        cx.notify();
    }
}

impl Render for Closing {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let tabs = self.tabs.iter().enumerate().map(|(at, name)| {
            let (close, menu) = (this.clone(), this.clone());
            Tab::new(*name)
                .key(*name)
                .on_close(format!("Close {name}"), move |_, _, cx| {
                    close.update(cx, |tabs, cx| tabs.keep(|index| index != at, cx)).ok();
                })
                .context_menu(move |_, _| {
                    let (close, others) = (menu.clone(), menu.clone());
                    gargouille_ui::Menu::new()
                        .item(gargouille_ui::MenuItem::new("Close").on_click(move |_, _, cx| {
                            close.update(cx, |tabs, cx| tabs.keep(|index| index != at, cx)).ok();
                        }))
                        .item(
                            gargouille_ui::MenuItem::new("Close other tabs").on_click(move |_, _, cx| {
                                others.update(cx, |tabs, cx| tabs.keep(|index| index == at, cx)).ok();
                            }),
                        )
                })
        });
        div().size_full().child(
            tabs.fold(TabBar::new("closing", "Open"), TabBar::tab)
                .selected(self.chosen)
                .on_select(cx.listener(|tabs, index: &usize, _, cx| {
                    tabs.chosen = *index;
                    cx.notify();
                })),
        )
    }
}

/// The keyboard on the tab `index` of the bar `closing`, by Tab.
fn tab_to(cx: &mut VisualTestContext, index: usize) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        for _ in 0..6 {
            if window.find(format!("closing-tab-{index}")).focused() == Some(true) {
                break;
            }
            window.focus_next(cx);
            window.render_frame(cx);
        }
    });
}

/// Chooses the open menu's entry at `place` (from 0) from the keyboard: the arrows, then Enter.
fn choose_by_keys(cx: &mut VisualTestContext, place: usize) {
    for _ in 0..=place {
        cx.simulate_keystrokes("down");
    }
    cx.simulate_keystrokes("enter");
}

/// Whether the tab `index` of the bar `closing` shows the keyboard's ring, in the frame gpui
/// draws on its own (none drawn here): it has the focus, and the last input was a key.
fn shows_ring(cx: &mut VisualTestContext, index: usize) -> bool {
    cx.run_until_parked();
    cx.update(|window, _| {
        window.find(format!("closing-tab-{index}")).focused() == Some(true) && window.last_input_was_keyboard()
    })
}

fn names(cx: &mut VisualTestContext, tabs: &gpui_kit::Entity<Closing>) -> Vec<&'static str> {
    cx.read_entity(tabs, |tabs, _| tabs.tabs.clone())
}

#[gpui_kit::test]
fn a_tabs_menu_entry_closing_it_leaves_the_focus_on_a_tab_of_the_bar(cx: &mut TestAppContext) {
    init(cx);
    let (tabs, cx) = cx.add_window_view(|_, _| Closing {
        tabs: vec!["Inbox", "acme/widget#42", "acme/widget#7"],
        chosen: 1,
    });
    // The keyboard on the second tab, its menu opened, "Close other tabs" chosen.
    tab_to(cx, 1);
    cx.simulate_keystrokes("shift-f10");
    assert!(menu_shows(cx, "Close other tabs"));
    choose_by_keys(cx, 1);
    assert_eq!(names(cx, &tabs), ["acme/widget#42"]);
    assert!(
        shows_ring(cx, 0),
        "the tab kept, now the first, has the focus and shows it"
    );
    // The keyboard still works there: its menu opens again.
    cx.simulate_keystrokes("shift-f10");
    assert!(
        menu_shows(cx, "Close other tabs"),
        "Shift+F10 opens the kept tab's menu"
    );
    cx.simulate_keystrokes("escape");
    assert!(shows_ring(cx, 0), "Escape gives it back to the tab");
}

#[gpui_kit::test]
fn closing_the_last_tab_from_its_menu_leaves_the_focus_on_the_one_before(cx: &mut TestAppContext) {
    init(cx);
    let (tabs, cx) = cx.add_window_view(|_, _| Closing {
        tabs: vec!["Inbox", "acme/widget#42", "acme/widget#7"],
        chosen: 2,
    });
    tab_to(cx, 2);
    cx.simulate_keystrokes("shift-f10");
    assert!(menu_shows(cx, "Close"));
    choose_by_keys(cx, 0);
    assert_eq!(names(cx, &tabs), ["Inbox", "acme/widget#42"]);
    assert!(shows_ring(cx, 1), "the one before it has the focus and shows it");
}

#[gpui_kit::test]
fn closing_a_tab_before_the_focused_one_leaves_the_focus_on_it(cx: &mut TestAppContext) {
    init(cx);
    let (tabs, cx) = cx.add_window_view(|_, _| Closing {
        tabs: vec!["A", "B", "C", "D"],
        chosen: 2,
    });
    tab_to(cx, 2);
    // From the keyboard on C: the first tab's menu, by a right click, "Close" chosen by keys.
    cx.update(|window, cx| window.right_click("closing-tab-0", cx));
    assert!(menu_shows(cx, "Close other tabs"));
    choose_by_keys(cx, 0);
    assert_eq!(names(cx, &tabs), ["B", "C", "D"]);
    assert_eq!(cx.read_entity(&tabs, |tabs, _| tabs.chosen), 1, "C, still chosen");
    assert!(shows_ring(cx, 1), "C, now second, keeps the focus");
}

#[gpui_kit::test]
fn delete_on_a_tab_known_by_its_key_leaves_the_focus_on_the_chosen_one(cx: &mut TestAppContext) {
    init(cx);
    let (tabs, cx) = cx.add_window_view(|_, _| Closing {
        tabs: vec!["A", "B", "C"],
        chosen: 1,
    });
    tab_to(cx, 1);
    cx.simulate_keystrokes("delete");
    assert_eq!(names(cx, &tabs), ["A", "C"]);
    assert!(shows_ring(cx, 1), "C took B's place and is chosen: it has the focus");
}

/// One tab whose menu closes every tab and gives the focus to the empty place's action, drawn
/// once no tab is left; a button given the view's focus handle.
struct LastTab {
    open: bool,
    start: gpui_kit::FocusHandle,
}

impl Render for LastTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        if !self.open {
            return div().size_full().child(
                gargouille_ui::Empty::new("none", IconName::Inbox, "Nothing open")
                    .action(gargouille_ui::Button::new("start", "New session").track_focus(&self.start)),
            );
        }
        let tab = Tab::new("Inbox").key("Inbox").context_menu(move |_, _| {
            let close = this.clone();
            gargouille_ui::Menu::new().item(gargouille_ui::MenuItem::new("Close all tabs").on_click(
                move |_, window, cx| {
                    close
                        .update(cx, |view, cx| {
                            view.open = false;
                            window.focus(&view.start, cx);
                            cx.notify();
                        })
                        .ok();
                },
            ))
        });
        div()
            .size_full()
            .child(TabBar::new("closing", "Open").tab(tab).selected(0))
    }
}

#[gpui_kit::test]
fn a_button_takes_the_focus_its_owner_gives_it(cx: &mut TestAppContext) {
    init(cx);
    let start = cx.update(|cx| cx.focus_handle());
    let (_, cx) = cx.add_window_view({
        let start = start.clone();
        |_, _| LastTab { open: false, start }
    });
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.focus(&start, cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("start").focused(),
            Some(true),
            "the owner's handle focuses it"
        );
        assert!(
            !window.last_input_was_keyboard(),
            "focused by its owner without a key: no ring"
        );
    });
    cx.simulate_keystrokes("shift");
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(
            window.find("start").focused() == Some(true) && window.last_input_was_keyboard(),
            "after a key, its ring shows"
        );
    });
}

#[gpui_kit::test]
fn a_tab_menu_entry_moving_the_focus_out_of_the_bar_keeps_it_there(cx: &mut TestAppContext) {
    init(cx);
    let start = cx.update(|cx| cx.focus_handle());
    let (_, cx) = cx.add_window_view({
        let start = start.clone();
        |_, _| LastTab { open: true, start }
    });
    tab_to(cx, 0);
    cx.simulate_keystrokes("shift-f10");
    assert!(menu_shows(cx, "Close all tabs"));
    choose_by_keys(cx, 0);
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(
            window.find("start").focused() == Some(true) && window.last_input_was_keyboard(),
            "the empty place's action keeps the focus the entry gave it, with its ring: a close by keys"
        );
    });
}

/// Session tabs on an item, a pull request with its forge's mark, chosen, and one on its own, a
/// bot: in the agent's state `status`, if any.
struct Sessions(Option<AgentState>);

impl Render for Sessions {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let with = |tab: Tab| match self.0 {
            Some(AgentState::NeedsYou) => tab.status(AgentState::NeedsYou, "Waiting for you"),
            Some(state) => tab.status(state, "Working"),
            None => tab,
        };
        div().size_full().child(
            TabBar::new("sessions", "Open")
                .tab(with(
                    Tab::new("Fix the cache")
                        .leading(|_, _| {
                            ItemMark::new(ItemType::PullRequest, ItemState::Open, samples::GITHUB).into_any_element()
                        })
                        .on_close("Close Fix the cache", |_, _, _| {}),
                ))
                .tab(with(
                    Tab::new("Release notes")
                        .icon(IconName::Bot)
                        .on_close("Close Release notes", |_, _, _| {}),
                ))
                .selected(0),
        )
    }
}

/// Whether `id` is drawn and seen, the frame drawn.
fn seen(cx: &mut VisualTestContext, id: &str) -> bool {
    let id = id.to_owned();
    cx.update(move |window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some_and(|found| found.visible())
    })
}

/// Each tab's label origin and width, the frame drawn.
fn tab_layout(cx: &mut VisualTestContext) -> Vec<(gpui_kit::Point<gpui_kit::Pixels>, gpui_kit::Pixels)> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        (0..2)
            .map(|index| {
                (
                    window.find(format!("sessions-label-{index}")).bounds().origin,
                    window.find(format!("sessions-tab-{index}")).bounds().size.width,
                )
            })
            .collect()
    })
}

#[gpui_kit::test]
fn a_tabs_status_dot_takes_its_close_buttons_box_and_nothing_moves(cx: &mut TestAppContext) {
    init(cx);
    let mut layouts = Vec::new();
    for state in [None, Some(AgentState::Working), Some(AgentState::NeedsYou)] {
        let (_, cx) = cx.add_window_view(move |_, _| Sessions(state));
        layouts.push(tab_layout(cx));
        if state.is_some() {
            cx.update(|window, cx| {
                window.render_frame(cx);
                for index in 0..2 {
                    let (dot, close) = (
                        window.find(format!("sessions-status-{index}")).bounds(),
                        window.find(format!("sessions-close-{index}")).bounds(),
                    );
                    assert_eq!(dot, close, "{state:?}, tab {index}: the dot in the close button's box");
                }
            });
            // Hovered, the close button in place of the dot: nothing moves either.
            let at = cx.update(|window, _| window.find("sessions-tab-1").bounds().center());
            cx.simulate_mouse_move(at, None, gpui_kit::Modifiers::default());
            layouts.push(tab_layout(cx));
        }
    }
    assert!(layouts.windows(2).all(|pair| pair[0] == pair[1]), "{layouts:?}");
}

#[gpui_kit::test]
fn a_tabs_status_dot_gives_way_to_its_close_button_on_hover_and_focus(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| Sessions(Some(AgentState::Working)));
    for index in 0..2 {
        assert!(
            seen(cx, &format!("sessions-status-{index}")),
            "tab {index}: the dot at rest"
        );
        assert!(
            !seen(cx, &format!("sessions-close-{index}")),
            "tab {index}: not its close button"
        );
    }

    let (at, away) = cx.update(|window, _| {
        (
            window.find("sessions-tab-1").bounds().center(),
            gpui_kit::Point::default(),
        )
    });
    cx.simulate_mouse_move(at, None, gpui_kit::Modifiers::default());
    assert!(seen(cx, "sessions-close-1"), "hovered: the close button");
    assert!(!seen(cx, "sessions-status-1"), "hovered: no dot");
    assert!(seen(cx, "sessions-status-0"), "the other tab keeps its dot");
    cx.simulate_mouse_move(away, None, gpui_kit::Modifiers::default());
    assert!(seen(cx, "sessions-status-1"), "the pointer gone: the dot again");

    // The keyboard sees what the pointer does: the tab with the focus shows its close button.
    let order = tab_order(cx, &["sessions-tab-0"], 1);
    assert_eq!(order, ["sessions-tab-0"], "Tab reaches the chosen tab");
    assert!(seen(cx, "sessions-close-0"), "focused: the close button");
    assert!(!seen(cx, "sessions-status-0"), "focused: no dot");
    gargouille_ui::test_support::press(cx, "right");
    assert!(seen(cx, "sessions-close-1"), "the focus moved: its close button");
    assert!(seen(cx, "sessions-status-0"), "and the dot back on the tab it left");
}

#[gpui_kit::test]
fn a_tab_without_status_shows_its_close_button_as_before(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| Sessions(None));
    assert!(seen(cx, "sessions-close-0"), "the chosen tab shows its close button");
    assert!(!seen(cx, "sessions-close-1"), "the others while hovered or focused");
    assert!(
        !seen(cx, "sessions-status-0") && !seen(cx, "sessions-status-1"),
        "no dot"
    );
}

#[gpui_kit::test]
fn a_tabs_status_is_said_after_its_name_once(cx: &mut TestAppContext) {
    init(cx);
    for (state, said) in [
        (None, None),
        (Some(AgentState::Working), Some("Working")),
        (Some(AgentState::NeedsYou), Some("Waiting for you")),
    ] {
        let (_, cx) = cx.add_window_view(move |_, _| Sessions(state));
        cx.update(|window, cx| {
            window.render_frame(cx);
            for (index, name) in ["Fix the cache", "Release notes"].into_iter().enumerate() {
                let tab = window.find(format!("sessions-tab-{index}"));
                assert_eq!(tab.label(), Some(name));
                assert_eq!(tab.description(), said, "tab {index}: its name, then its status");
                let close = window.find(format!("sessions-close-{index}"));
                assert_eq!(close.role(), Some(Role::Button), "tab {index}: still a close button");
                assert_eq!(close.label().map(str::to_owned), Some(format!("Close {name}")));
                if let Some(dot) = window.try_find(format!("sessions-status-{index}")) {
                    // The dot pictures what the tab says: nothing more to say.
                    assert_eq!((dot.role(), dot.label()), (None, None), "tab {index}: a decorative dot");
                }
            }
        });
    }
}
