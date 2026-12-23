//! A dialog in a window, from the keyboard: Enter in its field runs its primary action, once, and
//! closes it only when that action says so; Enter on a focused action runs that one alone; with no
//! primary action, Enter in the field does nothing. Closed, the focus is back on what opened it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gargouille_ui::test_support::press;
use gargouille_ui::{Button, Dialog, Input, InputState, open_dialog};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Context, ElementId, Entity, FocusHandle, TestAppContext, VisualTestContext, Window, div};

/// What the dialog offers, and what its actions did.
#[derive(Clone, Default)]
struct Offered {
    /// It has a primary "Save", after "Cancel".
    save: bool,
    /// Save is not done: the dialog stays open.
    refuses: Rc<Cell<bool>>,
    /// The actions run, in order.
    ran: Rc<RefCell<Vec<&'static str>>>,
}

/// A "Rename" button that opens a dialog with one field.
struct Page {
    name: Entity<InputState>,
    rename: FocusHandle,
    offered: Offered,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (name, offered) = (self.name.clone(), self.offered.clone());
        div()
            .size_full()
            .child(
                Button::new("rename", "Rename")
                    .track_focus(&self.rename)
                    .on_click(move |_, window, cx| {
                        let (name, offered) = (name.clone(), offered.clone());
                        open_dialog(window, cx, move |_, _| {
                            let (field, cancelled, saved) = (name.clone(), offered.ran.clone(), offered.ran.clone());
                            let refuses = offered.refuses.clone();
                            let dialog = Dialog::new("Rename")
                                .body(move |_, _| Input::new("name", &field, "Name").into_any_element())
                                .action("Cancel", false, move |_, _, _| cancelled.borrow_mut().push("cancel"));
                            if offered.save {
                                dialog.checked_action("Save", true, move |_, _, _| {
                                    saved.borrow_mut().push("save");
                                    !refuses.get()
                                })
                            } else {
                                dialog
                            }
                        });
                    }),
            )
    }
}

/// The window, its dialog open from the keyboard and the focus in the field.
fn open(cx: &mut TestAppContext, offered: Offered) -> &mut VisualTestContext {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let mut page = None;
    let window = cx.add_window(|window, cx| {
        let view = cx.new(|cx| Page {
            name: cx.new(|cx| InputState::new(window, cx)),
            rename: cx.focus_handle(),
            offered,
        });
        page = Some(view.clone());
        gpui_kit::base::Root::new(view, window, cx)
    });
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    let page = page.expect("the view");
    settle(cx);
    cx.update(|window, cx| {
        let rename = page.read(cx).rename.clone();
        window.focus(&rename, cx);
    });
    press(cx, "enter");
    settle(cx);
    assert!(is_open(cx), "the dialog is open");
    cx.update(|window, cx| window.click("name", cx));
    settle(cx);
    assert!(focused(cx, "name"), "the field has the focus");
    cx
}

/// Draws what changed, with no time passing: what happens at once, not after a transition.
fn settle(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.refresh();
            window.render_frame(cx);
        });
    }
    cx.run_until_parked();
}

fn is_open(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, _| window.try_find("name").is_some())
}

/// Whether the drawn element `id` has the focus.
fn focused(cx: &mut VisualTestContext, id: impl Into<ElementId>) -> bool {
    let id = id.into();
    cx.update(|window, cx| {
        window.render_frame(cx);
        window
            .elements()
            .iter()
            .any(|element| element.focused() == Some(true) && element.path().contains(&id))
    })
}

/// Tabs until action `index` has the focus, then presses `key`.
fn press_on_action(cx: &mut VisualTestContext, index: usize, key: &'static str) {
    for _ in 0..5 {
        if focused(cx, ("dialog-action", index)) {
            break;
        }
        press(cx, "tab");
    }
    assert!(focused(cx, ("dialog-action", index)), "action {index} has the focus");
    press(cx, key);
    settle(cx);
}

#[gpui_kit::test]
fn enter_in_a_field_runs_the_primary_action_and_closes(cx: &mut TestAppContext) {
    let offered = Offered {
        save: true,
        ..Offered::default()
    };
    let cx = open(cx, offered.clone());
    press(cx, "enter");
    settle(cx);
    assert_eq!(*offered.ran.borrow(), ["save"]);
    assert!(!is_open(cx), "the dialog is closed");
    assert!(focused(cx, "rename"), "what opened it has the focus again");
}

#[gpui_kit::test]
fn enter_in_a_field_keeps_the_dialog_when_the_action_is_not_done(cx: &mut TestAppContext) {
    let offered = Offered {
        save: true,
        ..Offered::default()
    };
    offered.refuses.set(true);
    let cx = open(cx, offered.clone());
    press(cx, "enter");
    settle(cx);
    assert_eq!(*offered.ran.borrow(), ["save"]);
    assert!(is_open(cx), "the dialog stays");
    assert!(focused(cx, "name"), "the field keeps the focus");
}

#[gpui_kit::test]
fn enter_or_space_on_a_focused_action_runs_that_one_alone(cx: &mut TestAppContext) {
    let offered = Offered {
        save: true,
        ..Offered::default()
    };
    let cx = open(cx, offered.clone());
    for (index, key, ran) in [
        (0, "enter", "cancel"),
        (1, "enter", "save"),
        (0, "space", "cancel"),
        (1, "space", "save"),
    ] {
        if !is_open(cx) {
            assert!(focused(cx, "rename"), "what opened it has the focus again");
            press(cx, "enter");
            settle(cx);
        }
        press_on_action(cx, index, key);
        assert_eq!(*offered.ran.borrow(), [ran], "{key} on action {index}");
        assert!(!is_open(cx), "{key} on action {index} closes");
        offered.ran.borrow_mut().clear();
    }
}

#[gpui_kit::test]
fn enter_in_a_field_does_nothing_without_a_primary_action(cx: &mut TestAppContext) {
    let offered = Offered::default();
    let cx = open(cx, offered.clone());
    press(cx, "enter");
    settle(cx);
    assert!(offered.ran.borrow().is_empty(), "nothing ran");
    assert!(is_open(cx), "the dialog stays");
}
