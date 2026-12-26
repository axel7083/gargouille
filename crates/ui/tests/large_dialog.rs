//! A large dialog in a window: its size and its place, what closes it and who hears of it, and
//! where the focus is, alone, with a field that wants Escape in it, and with a form, a question
//! or a menu over it.

#![expect(
    clippy::disallowed_methods,
    reason = "a test's window is a fixed size, not part of the interface"
)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gargouille_ui::test_support::press;
use gargouille_ui::{
    AlertDialog, Button, Dialog, DialogHandle, DropdownMenu, Input, InputState, LargeDialog, Menu, MenuItem,
    close_dialog, escape_first, has_open_dialog, open_alert_dialog, open_dialog, open_large_dialog,
};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    App, Bounds, Context, ElementId, Entity, FocusHandle, Modifiers, Pixels, Role, Size, TestAppContext,
    TestSupportExt as _, VisualTestContext, Window, div, point, px, size,
};

/// What the window shows under the dialog: replaced by another one while the dialog is open.
struct Page {
    open: FocusHandle,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(Button::new("open", "Open").track_focus(&self.open))
    }
}

/// What the window holds: its page, and the dialog it opened.
struct Owner {
    page: Entity<Page>,
    content: Entity<Content>,
    dialog: DialogHandle,
    /// What had the focus each time the dialog closed: something, or nothing.
    closed: Rc<RefCell<Vec<bool>>>,
    /// How many times it was asked what Escape is for.
    asked: Rc<Cell<usize>>,
}

impl Owner {
    fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.is_open() {
            return;
        }
        let (this, closed) = (cx.weak_entity(), self.closed.clone());
        let focus = self.content.read(cx).button.clone();
        let search = self.content.read(cx).search.clone();
        let asked = self.asked.clone();
        let dialog = LargeDialog::new("Preferences", "Close", self.content.clone())
            .initial_focus(&focus)
            .on_escape(move |window, cx| {
                asked.set(asked.get() + 1);
                let said = !search.read(cx).value().is_empty();
                if said {
                    search.update(cx, |search, cx| search.set_value("", window, cx));
                }
                said
            })
            .on_close(move |window, cx| {
                closed.borrow_mut().push(window.focused(cx).is_some());
                // Its owner may be updated here, even when it closed the dialog itself.
                this.update(cx, |_, cx| cx.notify()).expect("the owner");
            });
        self.dialog = open_large_dialog(window, cx, dialog);
    }
}

impl Render for Owner {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.page.clone())
    }
}

/// What the dialog holds: a search that Escape empties first while it has text, a button that opens a
/// form or asks a question, a menu.
struct Content {
    search: Entity<InputState>,
    name: Entity<InputState>,
    button: FocusHandle,
    asks: Rc<Cell<bool>>,
}

impl Render for Content {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (name, asks) = (self.name.clone(), self.asks.clone());
        div()
            .id("content")
            .test_support()
            .size_full()
            .child(Input::new("search", &self.search, "Search"))
            .child(
                Button::new("add", "Add")
                    .track_focus(&self.button)
                    .on_click(move |_, window, cx| {
                        if asks.get() {
                            open_question(window, cx);
                        } else {
                            open_form(&name, window, cx);
                        }
                    }),
            )
            .child(DropdownMenu::new(Button::new("more-button", "More"), |_, _| {
                Menu::new().item(MenuItem::new("Export"))
            }))
    }
}

fn open_question(window: &mut Window, cx: &mut App) {
    open_alert_dialog(window, cx, |_, _| {
        AlertDialog::new("Remove it?", "It can't be undone.", "Remove", "Cancel")
    });
}

fn open_form(name: &Entity<InputState>, window: &mut Window, cx: &mut App) {
    let name = name.clone();
    open_dialog(window, cx, move |_, _| {
        let name = name.clone();
        Dialog::new("Add a variable")
            .body(move |_, _| Input::new("name", &name, "Name").into_any_element())
            .action("Cancel", false, |_, _, _| {})
            // As an owner that closes its form itself, and then says it is done.
            .action("Save", true, |_, window, cx| close_dialog(window, cx))
    });
}

const WINDOW: Size<Pixels> = size(px(1600.), px(1100.));

struct Opened {
    owner: Entity<Owner>,
    content: Entity<Content>,
    closed: Rc<RefCell<Vec<bool>>>,
}

/// A window of `size`, its page's button focused, then the dialog open.
fn open(size: Size<Pixels>, cx: &mut TestAppContext) -> (Opened, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let mut owner = None;
    let window = cx.add_window(|window, cx| {
        let content = cx.new(|cx| Content {
            search: cx.new(|cx| InputState::new(window, cx)),
            name: cx.new(|cx| InputState::new(window, cx)),
            button: cx.focus_handle(),
            asks: Rc::default(),
        });
        let view = cx.new(|cx| Owner {
            page: new_page(cx),
            content,
            dialog: DialogHandle::default(),
            closed: Rc::default(),
            asked: Rc::default(),
        });
        owner = Some(view.clone());
        gpui_kit::base::Root::new(view, window, cx)
    });
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    cx.simulate_resize(size);
    let owner = owner.expect("the view");
    settle(cx);
    cx.update(|window, cx| {
        let focus = owner.read(cx).page.read(cx).open.clone();
        window.focus(&focus, cx);
    });
    settle(cx);
    open_it(&owner, cx);
    assert!(is_drawn(cx, "large-dialog"), "the dialog is open");
    let (content, closed) = cx.update(|_, cx| (owner.read(cx).content.clone(), owner.read(cx).closed.clone()));
    (Opened { owner, content, closed }, cx)
}

fn new_page(cx: &mut App) -> Entity<Page> {
    cx.new(|cx| Page {
        open: cx.focus_handle(),
    })
}

fn open_it(owner: &Entity<Owner>, cx: &mut VisualTestContext) {
    cx.update(|window, cx| owner.update(cx, |owner, cx| owner.open(window, cx)));
    settle(cx);
}

/// Draws what changed, and lets the dialogs' transitions end.
fn settle(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.executor().advance_clock(std::time::Duration::from_millis(400));
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.refresh();
            window.render_frame(cx);
        });
    }
    cx.run_until_parked();
}

fn is_drawn(cx: &mut VisualTestContext, id: &'static str) -> bool {
    cx.update(|window, _| window.try_find(id).is_some())
}

fn bounds(cx: &mut VisualTestContext, id: &'static str) -> Bounds<Pixels> {
    cx.update(|window, _| window.find(id).bounds())
}

/// Whether the drawn element `id` has the focus.
fn focused(cx: &mut VisualTestContext, id: &'static str) -> bool {
    let id = ElementId::from(id);
    cx.update(|window, cx| {
        window.render_frame(cx);
        window
            .elements()
            .iter()
            .any(|element| element.focused() == Some(true) && element.path().contains(&id))
    })
}

fn keys(cx: &mut VisualTestContext, key: &'static str) {
    press(cx, key);
    settle(cx);
}

/// Clicks the window's edge, under its title bar's height: outside every dialog.
fn click_outside(cx: &mut VisualTestContext) {
    let y = cx.update(|window, _| window.viewport_size().height) / 2.;
    cx.simulate_click(point(px(8.), y), Modifiers::none());
    settle(cx);
}

/// The form open over the dialog, from its button, the focus in its field.
fn with_form(cx: &mut TestAppContext) -> (Opened, &mut VisualTestContext) {
    let (opened, cx) = open(WINDOW, cx);
    keys(cx, "enter");
    assert!(is_drawn(cx, "name"), "the form is open");
    cx.update(|window, cx| window.click("name", cx));
    settle(cx);
    (opened, cx)
}

#[gpui_kit::test]
fn it_is_in_the_middle_clear_of_the_windows_edges(cx: &mut TestAppContext) {
    let (_, cx) = open(WINDOW, cx);
    let near = |a: Pixels, b: Pixels| f32::from(a - b).abs() <= 1.;
    for (window, wanted) in [
        (WINDOW, size(px(1200.), px(960.))),
        (size(px(848.), px(480.)), size(px(768.), px(400.))),
    ] {
        cx.simulate_resize(window);
        settle(cx);
        let surface = bounds(cx, "surface");
        assert!(near(surface.size.width, wanted.width), "{surface:?} in {window:?}");
        assert!(near(surface.size.height, wanted.height), "{surface:?} in {window:?}");
        assert!(near(surface.center().x, window.width / 2.), "{surface:?} in {window:?}");
        assert!(
            near(surface.center().y, window.height / 2.),
            "{surface:?} in {window:?}"
        );
        // The content fills what the bar leaves.
        let (bar, content) = (bounds(cx, "large-dialog-bar"), bounds(cx, "content"));
        assert!(near(content.top(), bar.bottom()) && near(content.bottom(), surface.bottom()));
        // Inside the surface's border.
        let inside = surface.size.width - px(2.);
        assert!(near(bar.size.width, inside) && near(content.size.width, inside));
        let title = bounds(cx, "large-dialog-title");
        assert!(near(title.center().x, surface.center().x), "the title is in the middle");
    }
}

#[gpui_kit::test]
fn it_is_named_by_its_title(cx: &mut TestAppContext) {
    let (_, cx) = open(WINDOW, cx);
    cx.update(|window, _| {
        let dialog = window.find("large-dialog");
        assert_eq!(dialog.role(), Some(Role::Group));
        assert_eq!(dialog.label(), Some("Preferences"));
        assert_eq!(window.find("large-dialog-close").label(), Some("Close"));
    });
}

#[gpui_kit::test]
fn everything_that_closes_it_gives_the_focus_back_and_says_so_once(cx: &mut TestAppContext) {
    let (opened, cx) = open(WINDOW, cx);
    let by_key: fn(&Entity<Owner>, &mut VisualTestContext) = |_, cx| keys(cx, "escape");
    let by_button: fn(&Entity<Owner>, &mut VisualTestContext) = |_, cx| {
        let at = bounds(cx, "large-dialog-close").center();
        cx.simulate_click(at, Modifiers::none());
        settle(cx);
    };
    let by_enter_on_its_button: fn(&Entity<Owner>, &mut VisualTestContext) = |_, cx| {
        for _ in 0..8 {
            if focused(cx, "large-dialog-close") {
                break;
            }
            press(cx, "tab");
        }
        assert!(focused(cx, "large-dialog-close"), "Tab reaches it");
        keys(cx, "enter");
    };
    let by_click: fn(&Entity<Owner>, &mut VisualTestContext) = |_, cx| click_outside(cx);
    let by_code: fn(&Entity<Owner>, &mut VisualTestContext) = |owner, cx| {
        cx.update(|window, cx| owner.update(cx, |owner, cx| owner.dialog.close(window, cx)));
        settle(cx);
    };
    for (index, close) in [by_key, by_button, by_enter_on_its_button, by_click, by_code]
        .into_iter()
        .enumerate()
    {
        open_it(&opened.owner, cx);
        assert!(focused(cx, "add"), "{index}: its owner chose the first focus");
        close(&opened.owner, cx);
        assert!(!is_drawn(cx, "large-dialog"), "{index}: closed");
        assert!(!cx.update(|_, cx| opened.owner.read(cx).dialog.is_open()), "{index}");
        assert!(focused(cx, "open"), "{index}: the focus is back");
        assert_eq!(opened.closed.take(), [true], "{index}: said once");
    }
}

#[gpui_kit::test]
fn an_owner_that_asks_first_opens_it_once(cx: &mut TestAppContext) {
    let (opened, cx) = open(WINDOW, cx);
    open_it(&opened.owner, cx);
    keys(cx, "escape");
    assert!(!is_drawn(cx, "large-dialog"), "there was one");
}

#[gpui_kit::test]
fn it_outlives_what_is_under_it_and_then_its_owner_places_the_focus(cx: &mut TestAppContext) {
    let (opened, cx) = open(WINDOW, cx);
    cx.update(|_, cx| {
        opened.owner.update(cx, |owner, cx| {
            owner.page = new_page(cx);
            cx.notify();
        });
    });
    settle(cx);
    assert!(is_drawn(cx, "large-dialog"), "it stays open");
    assert!(focused(cx, "add"), "the focus stays in it");
    keys(cx, "escape");
    assert_eq!(
        opened.closed.take(),
        [false],
        "nothing has the focus: its owner decides"
    );
}

#[gpui_kit::test]
fn escape_ends_what_its_owner_says_first(cx: &mut TestAppContext) {
    let (opened, cx) = open(WINDOW, cx);
    let text = |cx: &mut VisualTestContext| cx.update(|_, cx| opened.content.read(cx).search.read(cx).value());
    // From the field, which has an Escape of its own, and from elsewhere in the dialog.
    for elsewhere in [false, true] {
        cx.update(|window, cx| window.click("search", cx));
        settle(cx);
        cx.simulate_input("proxy");
        settle(cx);
        assert_eq!(text(cx), "proxy");
        if elsewhere {
            cx.update(|window, cx| {
                let focus = opened.content.read(cx).button.clone();
                window.focus(&focus, cx);
            });
            settle(cx);
        }
        keys(cx, "escape");
        assert_eq!(text(cx), "", "the first ends the search");
        let focus = if elsewhere { "add" } else { "search" };
        assert!(is_drawn(cx, "large-dialog") && focused(cx, focus), "and that is all");
    }
    // From the empty field, which lets it go on: asked once, not again as it goes on.
    cx.update(|window, cx| window.click("search", cx));
    settle(cx);
    let asked = cx.update(|_, cx| opened.owner.read(cx).asked.clone());
    asked.set(0);
    keys(cx, "escape");
    assert_eq!(asked.get(), 1);
    assert!(!is_drawn(cx, "large-dialog"), "the next one closes the dialog");
}

#[gpui_kit::test]
fn a_form_over_it_closes_alone(cx: &mut TestAppContext) {
    let (opened, cx) = with_form(cx);
    for close in ["escape", "enter", "outside"] {
        if !is_drawn(cx, "name") {
            keys(cx, "enter");
            cx.update(|window, cx| window.click("name", cx));
            settle(cx);
        }
        assert!(focused(cx, "name"), "{close}: the field has the focus");
        if close == "outside" {
            click_outside(cx);
        } else {
            keys(cx, close);
        }
        assert!(!is_drawn(cx, "name"), "{close}: the form is closed");
        assert!(is_drawn(cx, "large-dialog"), "{close}: not the dialog under it");
        assert!(focused(cx, "add"), "{close}: the focus is where it was in the dialog");
    }
    assert!(opened.closed.borrow().is_empty());
    keys(cx, "escape");
    assert!(!is_drawn(cx, "large-dialog"));
}

#[gpui_kit::test]
fn a_question_over_it_closes_alone(cx: &mut TestAppContext) {
    let (opened, cx) = open(WINDOW, cx);
    cx.update(|_, cx| opened.content.read(cx).asks.set(true));
    for close in ["escape", "enter"] {
        keys(cx, "enter");
        assert!(is_drawn(cx, "ok"), "{close}: the question is open");
        assert!(is_drawn(cx, "dialog-dim"), "{close}: over the dialog, dimmed");
        keys(cx, close);
        assert!(!is_drawn(cx, "ok"), "{close}: answered");
        assert!(is_drawn(cx, "large-dialog") && focused(cx, "add"), "{close}");
    }
}

#[gpui_kit::test]
fn a_menu_over_it_closes_alone(cx: &mut TestAppContext) {
    let (_, cx) = open(WINDOW, cx);
    let exports = |cx: &mut VisualTestContext| {
        cx.update(|window, _| {
            window
                .elements()
                .iter()
                .any(|element| element.role() == Some(Role::MenuItem))
        })
    };
    cx.update(|window, cx| window.click("more-button", cx));
    settle(cx);
    assert!(exports(cx), "the menu is open");
    keys(cx, "escape");
    assert!(!exports(cx), "Escape closes it");
    assert!(is_drawn(cx, "large-dialog"), "and not the dialog");
    assert!(focused(cx, "add"), "the focus is where it was before the menu");
}

#[gpui_kit::test]
fn tab_stays_in_the_dialog_on_top(cx: &mut TestAppContext) {
    let (_, cx) = with_form(cx);
    for _ in 0..8 {
        press(cx, "tab");
        assert!(
            !focused(cx, "large-dialog") && !focused(cx, "open"),
            "the form keeps the focus"
        );
    }
}

#[gpui_kit::test]
fn a_form_over_it_is_in_the_middle_and_dims_what_is_under(cx: &mut TestAppContext) {
    let (_, cx) = open(WINDOW, cx);
    assert!(!is_drawn(cx, "dialog-dim"), "alone, it dims nothing more");
    keys(cx, "enter");
    let field = bounds(cx, "name").center();
    assert!(f32::from(field.x - WINDOW.width / 2.).abs() < 1.);
    assert!(
        f32::from(field.y - WINDOW.height / 2.).abs() < 40.,
        "{field:?}: in the middle, not against the top edge"
    );
    assert!(is_drawn(cx, "dialog-dim"));
    keys(cx, "escape");
    assert!(!is_drawn(cx, "dialog-dim"));
}

#[gpui_kit::test]
fn closed_under_a_form_it_leaves_the_form_open(cx: &mut TestAppContext) {
    let (opened, cx) = with_form(cx);
    cx.update(|window, cx| opened.owner.update(cx, |owner, cx| owner.dialog.close(window, cx)));
    settle(cx);
    assert!(!is_drawn(cx, "large-dialog") && is_drawn(cx, "name"));
    assert!(focused(cx, "name"), "the form keeps the focus");
    keys(cx, "escape");
    assert!(focused(cx, "open"), "and gives it back in its place");
}

/// Something under a dialog that would take the focus asks first.
#[gpui_kit::test]
fn a_window_says_whether_a_dialog_is_open_in_it(cx: &mut TestAppContext) {
    let (_, cx) = with_form(cx);
    let any = |cx: &mut VisualTestContext| cx.update(|window, cx| has_open_dialog(window, cx));
    assert!(any(cx), "two");
    keys(cx, "escape");
    assert!(any(cx), "the one under it");
    keys(cx, "escape");
    assert!(!any(cx));
}

/// A dialog's content with a row edited in place.
struct Edited {
    name: Entity<InputState>,
    editing: Rc<Cell<bool>>,
}

impl Render for Edited {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let editing = self.editing.clone();
        escape_first(div(), move |_, _| editing.replace(false)).child(Input::new("edited", &self.name, "Name"))
    }
}

#[gpui_kit::test]
fn a_part_of_it_in_the_middle_of_something_has_escape_first(cx: &mut TestAppContext) {
    let (_, cx) = open(WINDOW, cx);
    let editing = Rc::new(Cell::new(true));
    cx.update(|window, cx| {
        close_dialog(window, cx);
        let content = cx.new(|cx| Edited {
            name: cx.new(|cx| InputState::new(window, cx)),
            editing: editing.clone(),
        });
        open_large_dialog(window, cx, LargeDialog::new("Edited", "Close", content));
    });
    settle(cx);
    cx.update(|window, cx| window.click("edited", cx));
    settle(cx);
    keys(cx, "escape");
    assert!(!editing.get(), "ended");
    assert!(is_drawn(cx, "large-dialog"), "and that is all");
    keys(cx, "escape");
    assert!(!is_drawn(cx, "large-dialog"), "nothing to end: the dialog closes");
}
