//! Several rows chosen at once in a grouped list: Ctrl/Cmd+click toggles a row, Shift+click
//! chooses a range, a plain click opens one row and clears the rest; Shift+arrows extend,
//! Ctrl/Cmd+arrows move the focus alone, Space toggles the focused row, Escape clears. The owner
//! keeps the rows chosen as keys, and the list keeps where its keys are by key too, so both stay
//! on their rows as the list changes; the item open stays open. While two or more are chosen, a
//! selection bar floats over the list's foot, with room under the last row to scroll it above
//! the bar; the focus goes back to the list when the bar goes. The pointer over the bar is its
//! own: no row under it is hovered, clicked or scrolled.

use gargouille_model::{ItemState, ItemType};
use gargouille_ui::{Button, ButtonVariant, GroupedList, ItemRow, ListBox, ListGroup, Menu, MenuItem, SelectionBar};
use gpui_kit::TestSupportExt as _;
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{ClickOptions, TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    Context, Entity, FocusHandle, Modifiers, MouseButton, Pixels, Point, ScrollDelta, ScrollEvent, SharedString,
    TestAppContext, VisualTestContext, Window, div, point,
};

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
}

/// An inbox of two open groups; each row's key is its name ("a", "b"…).
struct Inbox {
    focus: FocusHandle,
    groups: [Vec<&'static str>; 2],
    /// The row open, by key.
    open: Option<&'static str>,
    chosen: Vec<SharedString>,
    /// A short list, about four rows tall: it scrolls.
    short: bool,
    /// How wide it is: the side panel's default width unless told.
    width: gargouille_ui::tokens::Width,
    /// Whether each row ends with a probe that keeps whether the pointer is over it.
    probes: bool,
    /// The row whose probe the pointer is over.
    hovered: Option<&'static str>,
    /// How many times the bar's primary action ran.
    started: usize,
}

impl Inbox {
    fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            groups: [vec!["a", "b", "c"], vec!["d", "e", "f"]],
            open: None,
            chosen: Vec::new(),
            short: false,
            width: gargouille_ui::tokens::Width::Side,
            probes: false,
            hovered: None,
            started: 0,
        }
    }

    fn row(&self, key: &'static str, window: &Window, cx: &mut Context<Self>) -> ItemRow {
        let open = self.open == Some(key);
        ItemRow::new(
            format!("row-{key}"),
            ItemType::Issue,
            ItemState::Open,
            format!("Issue {key}"),
        )
        .when(self.probes, |row| {
            row.trailing(
                div()
                    .id(format!("probe-{key}"))
                    .test_support()
                    .size(gargouille_ui::tokens::Space::Md)
                    .on_hover(cx.listener(move |inbox, hovered: &bool, _, cx| {
                        if *hovered {
                            inbox.hovered = Some(key);
                        } else if inbox.hovered == Some(key) {
                            inbox.hovered = None;
                        }
                        cx.notify();
                    })),
            )
        })
        .selected(open)
        .highlighted(open && ListBox::shows_focus(&self.focus, window))
        .on_click(cx.listener(move |inbox, _, _, cx| {
            inbox.open = Some(key);
            cx.notify();
        }))
        .context_menu(move |_, _| Menu::new().item(MenuItem::new(format!("Open {key}"))))
    }

    fn place_of(&self, (group, at): (usize, usize)) -> &'static str {
        self.groups[group][at]
    }
}

fn rows(inbox: &Entity<Inbox>, group: usize) -> impl Fn(usize, &mut Window, &mut gpui_kit::App) -> ItemRow + 'static {
    let inbox = inbox.downgrade();
    move |at, window, cx| {
        inbox
            .update(cx, |inbox, cx| {
                let key = inbox.groups[group][at];
                inbox.row(key, window, cx)
            })
            .expect("the inbox")
    }
}

impl Render for Inbox {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let inbox = cx.entity();
        let open = self.open.and_then(|key| {
            self.groups
                .iter()
                .enumerate()
                .find_map(|(group, keys)| Some((group, keys.iter().position(|row| *row == key)?)))
        });
        let keys = |group: usize| -> Vec<SharedString> { self.groups[group].iter().map(|key| (*key).into()).collect() };
        let count = self.chosen.len();
        let list = GroupedList::new("list", "Inbox")
            .keys(
                &self.focus,
                open,
                cx.listener(|inbox, place, _, cx| {
                    inbox.open = Some(inbox.place_of(*place));
                    cx.notify();
                }),
            )
            .multi_select(
                self.chosen.clone(),
                cx.listener(|inbox, chosen: &[SharedString], _, cx| {
                    inbox.chosen = chosen.to_vec();
                    cx.notify();
                }),
            )
            .selection_bar(
                SelectionBar::new("bar", format!("{count} selected"))
                    .on_clear(
                        "Clear selection",
                        cx.listener(|inbox, _, _, cx| {
                            inbox.chosen.clear();
                            cx.notify();
                        }),
                    )
                    .action(Button::new("bar-move", "Move to…"))
                    .action(Button::new("bar-done", "Done").on_click(cx.listener(|inbox, _, _, cx| {
                        // Done with them: the selection ends.
                        inbox.chosen.clear();
                        cx.notify();
                    })))
                    .primary(
                        Button::new("bar-start", format!("Start a session with {count} items"))
                            .variant(ButtonVariant::Primary)
                            .on_click(cx.listener(|inbox, _, _, cx| {
                                inbox.started += 1;
                                cx.notify();
                            })),
                    ),
            )
            .group(
                ListGroup::new("first", "First")
                    .open(true)
                    .row_keys(keys(0))
                    .rows(self.groups[0].len(), rows(&inbox, 0)),
            )
            .group(
                ListGroup::new("second", "Second")
                    .open(true)
                    .row_keys(keys(1))
                    .rows(self.groups[1].len(), rows(&inbox, 1)),
            );
        div()
            .w(self.width)
            .map(|frame| {
                // Its width kept: `size_full` would make it the window's.
                if self.short {
                    frame.h(gargouille_ui::tokens::Width::Sidebar)
                } else {
                    frame.h_full()
                }
            })
            .flex()
            .child(list)
    }
}

fn open(cx: &mut TestAppContext) -> (Entity<Inbox>, &mut VisualTestContext) {
    init(cx);
    cx.add_window_view(|_, cx| Inbox::new(cx))
}

fn chosen(inbox: &Entity<Inbox>, cx: &mut VisualTestContext) -> Vec<String> {
    cx.read(|cx| inbox.read(cx).chosen.iter().map(ToString::to_string).collect())
}

fn opened(inbox: &Entity<Inbox>, cx: &mut VisualTestContext) -> Option<&'static str> {
    cx.read(|cx| inbox.read(cx).open)
}

fn click(cx: &mut VisualTestContext, key: &str, modifiers: Modifiers) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click_with_options(format!("row-{key}"), ClickOptions::new().with_modifiers(modifiers), cx);
        window.render_frame(cx);
    });
}

fn secondary(cx: &mut VisualTestContext) -> Modifiers {
    cx.update(|_, cx| Modifiers::secondary_key(cx))
}

fn focus_list(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        for _ in 0..8 {
            if window.find("list").focused() == Some(true) {
                break;
            }
            window.focus_next(cx);
            window.render_frame(cx);
        }
        assert_eq!(window.find("list").focused(), Some(true));
    });
}

#[gpui_kit::test]
fn ctrl_click_toggles_rows_and_keeps_the_open_one_open(cx: &mut TestAppContext) {
    let (inbox, cx) = open(cx);
    click(cx, "a", Modifiers::none());
    assert_eq!(opened(&inbox, cx), Some("a"));
    assert_eq!(chosen(&inbox, cx), none(), "one row open, none chosen");

    let toggle = secondary(cx);
    click(cx, "c", toggle);
    assert_eq!(chosen(&inbox, cx), ["a", "c"], "the open row and the one toggled");
    assert_eq!(opened(&inbox, cx), Some("a"), "the open row stays open");
    click(cx, "e", toggle);
    assert_eq!(chosen(&inbox, cx), ["a", "c", "e"]);
    click(cx, "a", toggle);
    assert_eq!(chosen(&inbox, cx), ["c", "e"], "toggled out");
    assert_eq!(opened(&inbox, cx), Some("a"));

    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("row-c").selected(), Some(true));
        assert_eq!(window.find("row-e").selected(), Some(true));
        assert_ne!(window.find("row-a").selected(), Some(true), "open, not chosen");
        // A right click keeps the rows chosen: its menu acts on them.
        window.right_click("row-c", cx);
        window.render_frame(cx);
    });
    assert_eq!(chosen(&inbox, cx), ["c", "e"], "a right click chooses nothing");
}

#[gpui_kit::test]
fn shift_click_chooses_a_range_across_groups_and_a_plain_click_clears_it(cx: &mut TestAppContext) {
    let (inbox, cx) = open(cx);
    click(cx, "b", Modifiers::none());
    click(cx, "e", Modifiers::shift());
    assert_eq!(chosen(&inbox, cx), ["b", "c", "d", "e"]);
    assert_eq!(opened(&inbox, cx), Some("b"));
    click(cx, "a", Modifiers::shift());
    assert_eq!(chosen(&inbox, cx), ["a", "b"], "from the same anchor");

    // Shift with Ctrl/Cmd adds a range to those chosen.
    let toggle = secondary(cx);
    click(cx, "d", toggle);
    click(cx, "f", Modifiers { shift: true, ..toggle });
    assert_eq!(chosen(&inbox, cx), ["a", "b", "d", "e", "f"]);

    click(cx, "f", Modifiers::none());
    assert_eq!(chosen(&inbox, cx), none(), "a plain click clears the rows chosen");
    assert_eq!(opened(&inbox, cx), Some("f"), "and opens the row");
}

#[gpui_kit::test]
fn the_keys_extend_toggle_and_clear_with_the_focus_apart_from_the_open_row(cx: &mut TestAppContext) {
    let (inbox, cx) = open(cx);
    focus_list(cx);
    cx.simulate_keystrokes("down");
    assert_eq!(opened(&inbox, cx), Some("a"));
    cx.simulate_keystrokes("shift-down shift-down");
    assert_eq!(chosen(&inbox, cx), ["a", "b", "c"]);
    assert_eq!(opened(&inbox, cx), Some("a"), "extending opens nothing");

    // The focus moves alone, then Space toggles the row it is on.
    cx.simulate_keystrokes("secondary-down secondary-down");
    assert_eq!(opened(&inbox, cx), Some("a"));
    assert_eq!(chosen(&inbox, cx), ["a", "b", "c"]);
    cx.simulate_keystrokes("space");
    assert_eq!(chosen(&inbox, cx), ["a", "b", "c", "e"]);
    cx.simulate_keystrokes("space");
    assert_eq!(chosen(&inbox, cx), ["a", "b", "c"], "toggled out again");
    assert_eq!(opened(&inbox, cx), Some("a"), "Space opens nothing");

    // Shift+F10: the menu of the row the focus is on, not the open one's.
    assert_eq!(menu_on_shift_f10(cx), "e");
    focus_list(cx);
    cx.simulate_keystrokes("escape");
    assert_eq!(chosen(&inbox, cx), none(), "Escape clears the rows chosen");
    assert_eq!(opened(&inbox, cx), Some("a"));

    cx.simulate_keystrokes("shift-down");
    assert_eq!(chosen(&inbox, cx), ["e", "f"], "from the focus");
    cx.simulate_keystrokes("up");
    assert_eq!(chosen(&inbox, cx), none(), "a plain move clears the rows chosen");
    assert_eq!(opened(&inbox, cx), Some("e"), "and opens the row it goes to");
}

#[gpui_kit::test]
fn shift_f10_opens_the_focused_rows_menu_above_the_rows_chosen(cx: &mut TestAppContext) {
    let (inbox, cx) = open(cx);
    focus_list(cx);
    cx.simulate_keystrokes("down shift-down shift-down");
    assert_eq!(chosen(&inbox, cx), ["a", "b", "c"]);
    cx.simulate_keystrokes("secondary-up secondary-up");
    assert_eq!(
        menu_on_shift_f10(cx),
        "a",
        "the focused row's, not the last chosen drawn"
    );
}

#[gpui_kit::test]
fn space_and_enter_shift_space_and_select_all(cx: &mut TestAppContext) {
    let (inbox, cx) = open(cx);
    focus_list(cx);
    cx.simulate_keystrokes("down secondary-down secondary-down shift-space");
    assert_eq!(
        chosen(&inbox, cx),
        ["a", "b", "c"],
        "Shift+Space: from where it started"
    );
    cx.simulate_keystrokes("secondary-a");
    assert_eq!(chosen(&inbox, cx), ["a", "b", "c", "d", "e", "f"], "Ctrl/Cmd+A: all");
    cx.simulate_keystrokes("secondary-a");
    assert_eq!(chosen(&inbox, cx), none(), "again: none");
    cx.simulate_keystrokes("shift-down enter");
    assert_eq!(chosen(&inbox, cx), none(), "Enter opens one and clears");
    assert_eq!(opened(&inbox, cx), Some("d"));
}

#[gpui_kit::test]
fn the_anchor_and_the_focus_stay_on_their_rows_as_rows_arrive_above(cx: &mut TestAppContext) {
    let (inbox, cx) = open(cx);
    click(cx, "a", Modifiers::none());
    let toggle = secondary(cx);
    click(cx, "d", toggle);
    insert(&inbox, cx, 0, 1, "x");
    click(cx, "f", Modifiers::shift());
    assert_eq!(chosen(&inbox, cx), ["d", "e", "f"], "from d, not from where d was");

    // The open row moves: the keys stay where they were.
    insert(&inbox, cx, 0, 0, "y");
    click(cx, "e", Modifiers::shift());
    assert_eq!(chosen(&inbox, cx), ["d", "e"], "still from d");

    // The focus too: Space toggles the row the keys were on.
    focus_list(cx);
    cx.simulate_keystrokes("secondary-down");
    insert(&inbox, cx, 1, 0, "z");
    cx.simulate_keystrokes("space");
    assert_eq!(chosen(&inbox, cx), ["d", "e", "f"], "f, where the keys went");
}

#[gpui_kit::test]
fn rows_of_a_folded_group_stay_chosen_until_cleared_and_gone_rows_drop(cx: &mut TestAppContext) {
    let (inbox, cx) = open(cx);
    click(cx, "a", Modifiers::none());
    let toggle = secondary(cx);
    click(cx, "d", toggle);
    click(cx, "e", toggle);
    assert_eq!(chosen(&inbox, cx), ["a", "d", "e"]);

    // Folded: a toggle keeps them.
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click((gpui_kit::ElementId::from("second"), "header"), cx);
        window.render_frame(cx);
    });
    click(cx, "a", toggle);
    assert_eq!(chosen(&inbox, cx), ["d", "e"], "the folded ones stay");
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("bar").label(), Some("2 selected"), "the bar counts them");
    });
    // Escape clears them, though none shows.
    focus_list(cx);
    cx.simulate_keystrokes("escape");
    assert_eq!(chosen(&inbox, cx), none());

    // A row chosen that goes drops out, and the bar with it.
    click(cx, "b", Modifiers::none());
    click(cx, "c", toggle);
    assert_eq!(chosen(&inbox, cx), ["b", "c"]);
    cx.update(|_, cx| {
        inbox.update(cx, |inbox, cx| {
            inbox.groups[0].retain(|key| *key != "c");
            cx.notify();
        });
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(
            window.try_find_by_label("Clear selection").is_none(),
            "one row left: no bar"
        );
    });
    cx.run_until_parked();
    assert_eq!(chosen(&inbox, cx), ["b"], "its owner told");
}

#[gpui_kit::test]
fn the_rows_chosen_are_keys_and_stay_chosen_as_the_list_changes(cx: &mut TestAppContext) {
    let (inbox, cx) = open(cx);
    click(cx, "b", Modifiers::none());
    click(cx, "d", Modifiers::shift());
    assert_eq!(chosen(&inbox, cx), ["b", "c", "d"]);

    // A row comes first, one chosen leaves for the other group.
    cx.update(|_, cx| {
        inbox.update(cx, |inbox, cx| {
            inbox.groups = [vec!["z", "a", "b"], vec!["c", "d", "e", "f"]];
            cx.notify();
        });
    });
    cx.update(|window, cx| {
        window.render_frame(cx);
        for (key, chosen) in [
            ("z", false),
            ("a", false),
            ("b", true),
            ("c", true),
            ("d", true),
            ("e", false),
        ] {
            assert_eq!(
                window.find(format!("row-{key}")).selected() == Some(true),
                chosen,
                "{key}"
            );
        }
    });
    let toggle = secondary(cx);
    click(cx, "z", toggle);
    assert_eq!(chosen(&inbox, cx), ["z", "b", "c", "d"], "in the list's order");
}

#[gpui_kit::test]
fn the_bar_shows_while_two_or_more_are_chosen_fits_the_side_panel_and_its_cross_clears(cx: &mut TestAppContext) {
    let (inbox, cx) = open(cx);
    click(cx, "a", Modifiers::none());
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find_by_label("Clear selection").is_none(), "one row: no bar");
    });
    let toggle = secondary(cx);
    click(cx, "b", toggle);
    click(cx, "c", toggle);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let bar = window.find("bar");
        assert_eq!(bar.role(), Some(gpui_kit::Role::Toolbar));
        assert_eq!(bar.label(), Some("3 selected"));
        // At the side panel's width, every action within the bar, in order.
        let bar = bar.bounds();
        let [moving, done, start] = ["bar-move", "bar-done", "bar-start"].map(|id| window.find(id).bounds());
        assert!(
            bar.left() <= moving.left() && moving.right() <= done.left(),
            "{moving:?} {done:?}"
        );
        assert!(
            done.right() <= start.left() && start.right() <= bar.right(),
            "{start:?} in {bar:?}"
        );
    });
    // From the keyboard: Tab to its ×, Enter; the keys go back to the list.
    cx.update(|window, cx| {
        window.render_frame(cx);
        for _ in 0..16 {
            if window.find_by_label("Clear selection").focused() == Some(true) {
                break;
            }
            window.focus_next(cx);
            window.render_frame(cx);
        }
        assert_eq!(window.find_by_label("Clear selection").focused(), Some(true));
    });
    // gpui-kit's button acts as the key comes up.
    gargouille_ui::test_support::press(cx, "enter");
    assert_eq!(chosen(&inbox, cx), none());
    assert_eq!(opened(&inbox, cx), Some("a"));
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("list").focused(), Some(true), "the focus back in the list");
    });
}

#[gpui_kit::test]
fn an_action_that_ends_the_selection_gives_the_focus_back_to_the_list(cx: &mut TestAppContext) {
    let (inbox, cx) = open(cx);
    click(cx, "a", Modifiers::none());
    let toggle = secondary(cx);
    click(cx, "b", toggle);
    cx.update(|window, cx| {
        window.render_frame(cx);
        for _ in 0..16 {
            if window.find("bar-done").focused() == Some(true) {
                break;
            }
            window.focus_next(cx);
            window.render_frame(cx);
        }
        assert_eq!(window.find("bar-done").focused(), Some(true));
    });
    gargouille_ui::test_support::press(cx, "enter");
    assert_eq!(chosen(&inbox, cx), none());
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("bar").is_none(), "the bar is gone");
        assert_eq!(window.find("list").focused(), Some(true), "the focus back in the list");
    });
}

#[gpui_kit::test]
fn the_last_row_scrolls_above_the_bar(cx: &mut TestAppContext) {
    let (inbox, cx) = open(cx);
    cx.update(|_, cx| {
        inbox.update(cx, |inbox, _| {
            inbox.short = true;
            inbox.chosen = vec!["a".into(), "b".into()];
        });
    });
    focus_list(cx);
    // The focus alone goes to the last row, keeping the rows chosen, and brings it into view.
    cx.simulate_keystrokes("secondary-end");
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let (last, bar) = (window.find("row-f").bounds(), window.find("bar").bounds());
        let whole = window.find("list").bounds();
        assert!(bar.bottom() <= whole.bottom(), "the bar is over the list");
        assert!(last.bottom() <= bar.top(), "{last:?} under {bar:?}");
    });
}

/// A short inbox, scrolled to its top, rows "a" and "b" chosen: the bar over its foot covers
/// rows. Each row ends with a probe that keeps whether the pointer is over it.
fn bar_over_rows(cx: &mut TestAppContext) -> (Entity<Inbox>, &mut VisualTestContext) {
    let (inbox, cx) = open(cx);
    cx.update(|_, cx| {
        inbox.update(cx, |inbox, _| {
            inbox.short = true;
            inbox.probes = true;
            inbox.chosen = vec!["a".into(), "b".into()];
        });
    });
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
    });
    (inbox, cx)
}

/// The row drawn under `at`, if any.
fn row_under(cx: &mut VisualTestContext, at: Point<Pixels>) -> Option<&'static str> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        ["a", "b", "c", "d", "e", "f"].into_iter().find(|key| {
            window
                .try_find(format!("row-{key}"))
                .is_some_and(|row| row.visible() && row.bounds().contains(&at))
        })
    })
}

/// The row whose probe the pointer is over, once the pointer moved to `at`.
fn hovered_at(inbox: &Entity<Inbox>, cx: &mut VisualTestContext, at: Point<Pixels>) -> Option<&'static str> {
    cx.simulate_mouse_move(at, None, Modifiers::none());
    cx.run_until_parked();
    cx.read(|cx| inbox.read(cx).hovered)
}

/// Where the bar's primary action is, and where the room between its two last actions is.
fn bar_points(cx: &mut VisualTestContext) -> (Point<Pixels>, Point<Pixels>) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        let (done, start) = (window.find("bar-done").bounds(), window.find("bar-start").bounds());
        assert!(done.right() < start.left(), "room between {done:?} and {start:?}");
        let gap = point((done.right() + start.left()) / 2., start.center().y);
        (start.center(), gap)
    })
}

#[gpui_kit::test]
fn the_pointer_over_the_bar_hovers_none_of_the_rows_behind_it(cx: &mut TestAppContext) {
    let (inbox, cx) = bar_over_rows(cx);
    // A row's probe partly behind the bar's primary action, and one out of the bar's way.
    let (behind, button, padding, out) = cx.update(|window, cx| {
        window.render_frame(cx);
        let (bar, start) = (window.find("bar").bounds(), window.find("bar-start").bounds());
        let (behind, probe) = ["a", "b", "c", "d", "e", "f"]
            .into_iter()
            .find_map(|key| {
                let probe = window.try_find(format!("probe-{key}"))?;
                (probe.visible() && probe.bounds().intersects(&start)).then(|| (key, probe.bounds()))
            })
            .expect("a row's probe behind the primary action");
        // On the button, and beside it in the bar.
        let button = probe.intersect(&start).center();
        let padding = probe.center();
        assert!(
            bar.contains(&padding) && !start.contains(&padding),
            "{probe:?} {start:?}"
        );
        (behind, button, padding, window.find("probe-a").bounds().center())
    });
    assert_ne!(behind, "a");
    assert_eq!(
        hovered_at(&inbox, cx, out),
        Some("a"),
        "a row out of the bar's way is hovered"
    );
    for at in [button, padding] {
        assert_eq!(
            hovered_at(&inbox, cx, at),
            None,
            "{behind} hovered through the bar at {at:?}"
        );
    }
    assert_eq!(opened(&inbox, cx), None);
}

#[gpui_kit::test]
fn a_click_on_the_bar_is_the_bars_alone(cx: &mut TestAppContext) {
    let (inbox, cx) = bar_over_rows(cx);
    let (start, gap) = bar_points(cx);
    assert!(
        row_under(cx, start).is_some() && row_under(cx, gap).is_some(),
        "rows behind the bar"
    );
    cx.simulate_click(start, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(cx.read(|cx| inbox.read(cx).started), 1, "the primary action ran");
    assert_eq!(opened(&inbox, cx), None, "no row opened behind it");
    assert_eq!(chosen(&inbox, cx), ["a", "b"], "the rows chosen stay");
    // The room between its actions takes the click too, and does nothing.
    cx.simulate_click(gap, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(cx.read(|cx| inbox.read(cx).started), 1);
    assert_eq!(opened(&inbox, cx), None, "no row opened behind the room");
    assert_eq!(chosen(&inbox, cx), ["a", "b"]);
    // A right click on a row out of the bar's way opens its menu; Escape closes it.
    let a = cx.update(|window, _| window.find("row-a").bounds().center());
    cx.simulate_mouse_down(a, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(a, MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find_by_label("Open a").is_some(), "the row's menu opens");
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(
            window.find_all_by_role(gpui_kit::Role::Menu).is_empty(),
            "Escape closes it"
        );
    });
    // A right click on the bar opens no row's menu behind it.
    for at in [start, gap] {
        cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.render_frame(cx);
            assert!(
                window.find_all_by_role(gpui_kit::Role::Menu).is_empty(),
                "no menu at {at:?}"
            );
        });
    }
}

#[gpui_kit::test]
fn the_wheel_over_the_bar_scrolls_nothing_behind_it(cx: &mut TestAppContext) {
    let (_, cx) = bar_over_rows(cx);
    let (_, gap) = bar_points(cx);
    let top = |cx: &mut VisualTestContext| cx.update(|window, _| window.find("row-a").bounds().top());
    let before = top(cx);
    let wheel = |cx: &mut VisualTestContext, position| {
        cx.simulate_mouse_move(position, None, Modifiers::none());
        cx.simulate_event(ScrollEvent {
            position,
            delta: ScrollDelta::Lines(point(0., -2.)),
            ..Default::default()
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.render_frame(cx));
    };
    wheel(cx, gap);
    assert_eq!(top(cx), before, "the list stays where it was");
    // Over a row out of its way, the list scrolls.
    let a = cx.update(|window, _| window.find("row-a").bounds().center());
    wheel(cx, a);
    assert!(top(cx) < before, "the wheel over a row scrolls the list");
}

/// Three rows chosen in `inbox`, `width` wide.
fn three_chosen(inbox: &Entity<Inbox>, cx: &mut VisualTestContext, width: gargouille_ui::tokens::Width) {
    cx.update(|_, cx| inbox.update(cx, |inbox, _| inbox.width = width));
    click(cx, "a", Modifiers::none());
    let toggle = secondary(cx);
    click(cx, "b", toggle);
    click(cx, "c", toggle);
    // Drawn twice: it measures its primary action as it draws it.
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
    });
    assert_eq!(chosen(inbox, cx), ["a", "b", "c"]);
}

/// Tab, from the keyboard, to the bar's primary action, the last of the bar.
fn tab_to_start(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        for _ in 0..16 {
            window.render_frame(cx);
            if window.find("bar-start").focused() == Some(true) {
                break;
            }
            window.focus_next(cx);
        }
    });
    // Tab is a key down: a key with no binding makes the focus the keyboard's.
    cx.simulate_keystrokes("shift");
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("bar-start").focused(), Some(true), "Tab reaches it");
    });
}

#[gpui_kit::test]
fn a_shortened_primary_shows_its_whole_label_to_the_keyboard_until_escape(cx: &mut TestAppContext) {
    let (inbox, cx) = open(cx);
    // Narrower than its label: the tests' font is narrower than the app's.
    three_chosen(&inbox, cx, gargouille_ui::tokens::Width::Sidebar);
    cx.update(|window, _| {
        assert_eq!(
            window.find("bar-start").label(),
            Some("Start a session with 3 items"),
            "named by its whole label"
        );
        assert!(window.try_find("bar-primary-tip").is_none(), "no tooltip at rest");
    });
    tab_to_start(cx);
    cx.update(|window, _| {
        let (tip, bar) = (window.find("bar-primary-tip").bounds(), window.find("bar").bounds());
        assert!(
            tip.bottom() <= bar.top(),
            "over the bar, covering none of it: {tip:?} {bar:?}"
        );
        assert!(
            painted(window)
                .iter()
                .any(|text| text == "Start a session with 3 items"),
            "it says the whole label"
        );
    });
    // Escape hides the tooltip, and only that: the rows stay chosen.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("bar-primary-tip").is_none(), "Escape hides it");
        assert_eq!(window.find("bar-start").focused(), Some(true), "the focus stays");
    });
    assert_eq!(chosen(&inbox, cx), ["a", "b", "c"], "Escape went no further");
}

/// The text the window drew.
fn painted(window: &Window) -> Vec<String> {
    gpui_kit::base::test_support::texts(window)
        .iter()
        .map(|text| text.text().to_owned())
        .collect()
}

#[gpui_kit::test]
fn the_tooltip_follows_the_width_while_the_keyboard_is_on_it(cx: &mut TestAppContext) {
    let (inbox, cx) = open(cx);
    three_chosen(&inbox, cx, gargouille_ui::tokens::Width::Sheet);
    tab_to_start(cx);
    cx.update(|window, _| assert!(window.try_find("bar-primary-tip").is_none(), "whole: none"));
    // Narrower while the keyboard is on it: the frame the bar asks for shows the tooltip.
    cx.update(|_, cx| {
        inbox.update(cx, |inbox, cx| {
            inbox.width = gargouille_ui::tokens::Width::Sidebar;
            cx.notify();
        });
    });
    // The notify draws it narrower and measures it; the next frame shows it. (The test window
    // does not draw a frame asked for with `request_animation_frame`: it is drawn here by hand.)
    cx.update(|window, cx| window.render_frame(cx));
    cx.update(|window, _| assert!(window.try_find("bar-primary-tip").is_some(), "cut: shown"));
}

#[gpui_kit::test]
fn a_whole_primary_label_has_no_tooltip(cx: &mut TestAppContext) {
    let (inbox, cx) = open(cx);
    three_chosen(&inbox, cx, gargouille_ui::tokens::Width::Sheet);
    tab_to_start(cx);
    cx.update(|window, _| {
        assert!(
            window.try_find("bar-primary-tip").is_none(),
            "nothing to add to what shows"
        );
    });
}

fn none() -> Vec<String> {
    Vec::new()
}

/// Inserts the row `key` at `at` in group `group`.
fn insert(inbox: &Entity<Inbox>, cx: &mut VisualTestContext, group: usize, at: usize, key: &'static str) {
    cx.update(|window, cx| {
        inbox.update(cx, |inbox, cx| {
            inbox.groups[group].insert(at, key);
            cx.notify();
        });
        window.render_frame(cx);
    });
}

/// Which row's menu Shift+F10 opens in the list, then closes it.
fn menu_on_shift_f10(cx: &mut VisualTestContext) -> String {
    cx.simulate_keystrokes("shift-f10");
    cx.run_until_parked();
    let opened = cx.update(|window, cx| {
        window.render_frame(cx);
        ["a", "b", "c", "d", "e", "f"]
            .into_iter()
            .filter(|key| window.try_find_by_label(&format!("Open {key}")).is_some())
            .collect::<Vec<_>>()
            .join(",")
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    opened
}
