//! Several rows chosen at once in a grouped list: Ctrl/Cmd+click toggles a row, Shift+click
//! chooses a range, a plain click opens one row and clears the rest; Shift+arrows extend,
//! Ctrl/Cmd+arrows move the focus alone, Ctrl/Cmd+Space toggles the focused row, Escape clears.
//! The owner keeps the rows chosen as keys, so they stay chosen as the list changes, and the item
//! open stays open. While two or more are chosen, a selection bar floats over the list's foot,
//! with room under the last row to scroll it above the bar.

use gargouille_model::{ItemState, ItemType};
use gargouille_ui::{Button, GroupedList, ItemRow, ListBox, ListGroup, Menu, MenuItem, SelectionBar};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{ClickOptions, TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Context, Entity, FocusHandle, Modifiers, SharedString, TestAppContext, VisualTestContext, Window, div};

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
}

impl Inbox {
    fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            groups: [vec!["a", "b", "c"], vec!["d", "e", "f"]],
            open: None,
            chosen: Vec::new(),
            short: false,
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
                    .action(Button::new("bar-done", "Done")),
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
            .w(gargouille_ui::tokens::Width::Side)
            .map(|frame| {
                if self.short {
                    frame.h(gargouille_ui::tokens::Width::Sidebar)
                } else {
                    frame.size_full()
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
    assert_eq!(chosen(&inbox, cx), Vec::<String>::new(), "one row open, none chosen");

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

    click(cx, "f", Modifiers::none());
    assert_eq!(
        chosen(&inbox, cx),
        Vec::<String>::new(),
        "a plain click clears the rows chosen"
    );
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

    // The focus moves alone, then toggles the row it is on.
    cx.simulate_keystrokes("secondary-down secondary-down");
    assert_eq!(opened(&inbox, cx), Some("a"));
    assert_eq!(chosen(&inbox, cx), ["a", "b", "c"]);
    cx.simulate_keystrokes("secondary-space");
    assert_eq!(chosen(&inbox, cx), ["a", "b", "c", "e"]);
    cx.simulate_keystrokes("secondary-space");
    assert_eq!(chosen(&inbox, cx), ["a", "b", "c"], "toggled out again");

    // Shift+F10: the menu of the row the focus is on, not the open one's.
    cx.simulate_keystrokes("shift-f10");
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find_by_label("Open e").is_some(), "the focused row's menu");
        assert!(window.try_find_by_label("Open a").is_none());
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();

    focus_list(cx);
    cx.simulate_keystrokes("escape");
    assert_eq!(
        chosen(&inbox, cx),
        Vec::<String>::new(),
        "Escape clears the rows chosen"
    );
    assert_eq!(opened(&inbox, cx), Some("a"));

    cx.simulate_keystrokes("shift-down");
    assert_eq!(chosen(&inbox, cx), ["e", "f"], "from the focus");
    cx.simulate_keystrokes("up");
    assert_eq!(
        chosen(&inbox, cx),
        Vec::<String>::new(),
        "a plain move clears the rows chosen"
    );
    assert_eq!(opened(&inbox, cx), Some("e"), "and opens the row it goes to");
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
fn the_bar_shows_while_two_or_more_are_chosen_and_its_cross_clears_them(cx: &mut TestAppContext) {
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
        window.click(
            window
                .find_by_label("Clear selection")
                .path()
                .last()
                .cloned()
                .expect("an id"),
            cx,
        );
        window.render_frame(cx);
    });
    assert_eq!(chosen(&inbox, cx), Vec::<String>::new());
    assert_eq!(opened(&inbox, cx), Some("a"));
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
