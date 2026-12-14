//! A menu entry with a description: two lines, named by its label, chosen as any entry is, with
//! the pointer and with the keyboard; disabled, it says why and can't be chosen.

use std::cell::RefCell;
use std::rc::Rc;

use gargouille_ui::{Button, DropdownMenu, Menu, MenuItem};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Context, Role, TestAppContext, VisualTestContext, Window, div};

type Chosen = Rc<RefCell<Vec<&'static str>>>;

struct Where {
    chosen: Chosen,
}

impl Render for Where {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let chosen = self.chosen.clone();
        div()
            .size_full()
            .child(DropdownMenu::new(Button::new("where", "New worktree"), move |_, _| {
                let pick = |name: &'static str| {
                    let chosen = chosen.clone();
                    move |_: &_, _: &mut Window, _: &mut gpui_kit::App| chosen.borrow_mut().push(name)
                };
                Menu::new()
                    .item(
                        MenuItem::new("New worktree")
                            .description("A detached copy, your clone untouched")
                            .checked(true)
                            .on_click(pick("worktree")),
                    )
                    .item(
                        MenuItem::new("Local")
                            .description("In your clone, its branch and files as they are")
                            .checked(false)
                            .on_click(pick("local")),
                    )
                    .item(
                        MenuItem::new("Re-run all jobs")
                            .description("You can't write to podman-desktop/podman-desktop")
                            .disabled(true)
                            .on_click(pick("re-run")),
                    )
            }))
    }
}

fn window(cx: &mut TestAppContext) -> (Chosen, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let chosen = Chosen::default();
    let (_, cx) = cx.add_window_view({
        let chosen = chosen.clone();
        move |_, _| Where { chosen }
    });
    (chosen, cx)
}

fn open(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click("where", cx);
    });
    cx.run_until_parked();
}

/// The entry named `label`: a menu item.
fn entry_id(window: &Window, label: &str) -> gpui_kit::ElementId {
    let entry = window
        .find_all_by_label(label)
        .into_iter()
        .find(|entry| entry.role() == Some(Role::MenuItem))
        .unwrap_or_else(|| panic!("an entry {label}"));
    entry.path().last().expect("an id").clone()
}

fn texts(window: &Window) -> Vec<String> {
    gpui_kit::base::test_support::texts(window)
        .into_iter()
        .map(|text| text.text().to_owned())
        .collect()
}

fn press(cx: &mut VisualTestContext, key: &'static str) {
    let keystroke = gpui_kit::Keystroke::parse(key).expect("a keystroke");
    cx.simulate_event(gpui_kit::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui_kit::KeyUpEvent { keystroke });
    cx.run_until_parked();
}

#[gpui_kit::test]
fn a_described_entry_is_named_by_its_label_and_shows_its_description(cx: &mut TestAppContext) {
    let (_, cx) = window(cx);
    open(cx);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let worktree = entry_id(window, "New worktree");
        assert_eq!(
            window.find(worktree).checked(),
            Some(true),
            "its check, as a plain entry's"
        );
        let local = entry_id(window, "Local");
        assert_ne!(window.find(local).checked(), Some(true), "unchecked");
        assert!(
            window
                .try_find_by_label("New worktree A detached copy, your clone untouched")
                .is_none(),
            "the description is not part of its name"
        );
        let texts = texts(window);
        for line in [
            "A detached copy, your clone untouched",
            "In your clone, its branch and files as they are",
            "You can't write to podman-desktop/podman-desktop",
        ] {
            assert!(texts.iter().any(|text| text == line), "{line} is drawn");
        }
    });
}

#[gpui_kit::test]
fn a_described_entry_is_chosen_with_a_click(cx: &mut TestAppContext) {
    let (chosen, cx) = window(cx);
    open(cx);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let local = entry_id(window, "Local");
        window.click(local, cx);
    });
    cx.run_until_parked();
    assert_eq!(*chosen.borrow(), ["local"]);
}

#[gpui_kit::test]
fn a_described_entry_is_chosen_with_the_keyboard(cx: &mut TestAppContext) {
    let (chosen, cx) = window(cx);
    open(cx);
    press(cx, "down");
    press(cx, "down");
    press(cx, "enter");
    assert_eq!(*chosen.borrow(), ["local"]);
}

#[gpui_kit::test]
fn a_disabled_described_entry_is_not_chosen(cx: &mut TestAppContext) {
    let (chosen, cx) = window(cx);
    open(cx);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let re_run = entry_id(window, "Re-run all jobs");
        assert_eq!(
            window.find(re_run.clone()).disabled(),
            Some(true),
            "disabled to assistive technology"
        );
        window.click(re_run, cx);
    });
    cx.run_until_parked();
    assert!(chosen.borrow().is_empty(), "a disabled entry does nothing");
}

/// Options with icons and descriptions of different lengths, both checked (as several options of
/// a menu may be): their checks at the end, lined up.
struct Worktree;

impl Render for Worktree {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(DropdownMenu::new(Button::new("where", "New worktree"), |_, _| {
                Menu::new()
                    .item(
                        MenuItem::new("New worktree")
                            .icon(gargouille_ui::IconName::GitBranchPlus)
                            .description("A detached copy, your clone untouched")
                            .checked(true),
                    )
                    .item(
                        MenuItem::new("Local")
                            .icon(gargouille_ui::IconName::GitBranch)
                            .description("In your clone")
                            .checked(true),
                    )
            }))
    }
}

#[gpui_kit::test]
fn described_options_fill_their_entries_so_their_checks_line_up(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| Worktree);
    open(cx);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let end = |label: &str| {
            window
                .find(gpui_kit::ElementId::Name(format!("menu-described-{label}").into()))
                .bounds()
                .right()
        };
        assert_eq!(
            end("New worktree"),
            end("Local"),
            "both fill their entries: the check after them is at the same place"
        );
    });
}

const LONG: &str = "In your clone at ~/src/github.com/podman-desktop/podman-desktop, its branch and files as \
                    they are, the agent's changes mixed with yours";

/// A menu whose description is longer than a menu is wide.
struct Long;

impl Render for Long {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(DropdownMenu::new(Button::new("where", "Local"), |_, _| {
                Menu::new()
                    .item(MenuItem::new("New worktree").description("A detached copy, your clone untouched"))
                    .item(MenuItem::new("Local").description(LONG))
            }))
    }
}

#[gpui_kit::test]
fn a_description_longer_than_the_menu_wraps_inside_it(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| Long);
    open(cx);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let menu = window
            .find_all_by_role(Role::Menu)
            .first()
            .expect("the menu, open")
            .bounds();
        let texts: Vec<_> = gpui_kit::base::test_support::texts(window)
            .into_iter()
            .filter(|text| LONG.starts_with(text.text()) || text.text().contains("mixed with yours"))
            .collect();
        assert!(!texts.is_empty(), "the description is drawn");
        // As wide as the side panel at most: the menu widens up to that, no further.
        let rem = window.rem_size();
        // Layout rounds to the half pixel.
        let widest = gargouille_ui::tokens::Width::Side.rems().to_pixels(rem)
            + gargouille_ui::tokens::Space::Xxs.rems().to_pixels(rem);
        for text in &texts {
            assert!(
                text.bounds().right() <= menu.right(),
                "the description ends inside the menu, {:?} past it",
                text.bounds().right() - menu.right()
            );
            assert!(
                text.bounds().size.width <= widest,
                "no wider than the side panel: {:?}",
                text.bounds().size.width
            );
        }
        let whole: String = texts.iter().map(|text| text.text()).collect::<Vec<_>>().join(" ");
        assert!(whole.contains("mixed with yours"), "whole: {whole}");
        let tall = texts
            .iter()
            .map(|text| text.bounds().size.height)
            .fold(gpui_kit::Pixels::ZERO, gpui_kit::Pixels::max);
        let line_height = gargouille_ui::tokens::Typography::Xs
            .line_height()
            .to_pixels(window.rem_size());
        assert!(tall > line_height * 1.5, "on more than one line: {tall:?} tall");
    });
}
