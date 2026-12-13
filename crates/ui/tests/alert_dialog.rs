//! An alert dialog in a window gives the focus back as it closes, at once: to the button that
//! opened it after Cancel, Escape or a confirm, its ring shown when a key closed it; after a
//! confirm that removed that button, to where its owner says; after a confirm whose handler moved
//! the focus, where the handler put it. Enter on a focused Cancel cancels.

use std::cell::Cell;
use std::rc::Rc;

use gargouille_ui::test_support::press;
use gargouille_ui::{AlertDialog, Button, open_alert_dialog};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Context, ElementId, Entity, FocusHandle, TestAppContext, VisualTestContext, Window, div};

/// What the dialog's confirm does.
#[derive(Clone, Copy, Default)]
struct Confirming {
    /// It removes the row, its Delete with it.
    removes: bool,
    /// Its owner names "Next" as where the focus goes after it.
    names_next: bool,
    /// Its handler gives the focus to "Next" itself.
    focuses_next: bool,
}

/// A row with a Delete button that asks first, and a "Next" button below it.
struct Rows {
    /// Whether the row (and its Delete) is still drawn.
    row: Rc<Cell<bool>>,
    /// How many times the dialog was confirmed.
    confirmed: Rc<Cell<usize>>,
    delete: FocusHandle,
    next: FocusHandle,
    confirming: Confirming,
}

impl Render for Rows {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (row, confirmed, next, confirming, this) = (
            self.row.clone(),
            self.confirmed.clone(),
            self.next.clone(),
            self.confirming,
            cx.entity(),
        );
        div()
            .size_full()
            .when(self.row.get(), |rows| {
                rows.child(
                    Button::new("delete", "Delete")
                        .track_focus(&self.delete)
                        .on_click(move |_, window, cx| {
                            let (row, confirmed, next, this) =
                                (row.clone(), confirmed.clone(), next.clone(), this.clone());
                            open_alert_dialog(window, cx, move |_, _| {
                                let (row, confirmed, focus, this) =
                                    (row.clone(), confirmed.clone(), next.clone(), this.clone());
                                let dialog =
                                    AlertDialog::new("Delete this row?", "It can't be undone.", "Delete", "Cancel")
                                        .destructive()
                                        .on_confirm(move |window, cx| {
                                            confirmed.set(confirmed.get() + 1);
                                            if confirming.removes {
                                                row.set(false);
                                                this.update(cx, |_, cx| cx.notify());
                                            }
                                            if confirming.focuses_next {
                                                window.focus(&focus, cx);
                                            }
                                        });
                                if confirming.names_next {
                                    dialog.after_confirm_focus(&next)
                                } else {
                                    dialog
                                }
                            });
                        }),
                )
            })
            .child(Button::new("next", "Next").track_focus(&self.next))
    }
}

fn open(cx: &mut TestAppContext, confirming: Confirming) -> (Entity<Rows>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let mut rows = None;
    let window = cx.add_window(|window, cx| {
        let view = cx.new(|cx| Rows {
            row: Rc::new(Cell::new(true)),
            confirmed: Rc::default(),
            delete: cx.focus_handle(),
            next: cx.focus_handle(),
            confirming,
        });
        rows = Some(view.clone());
        gpui_kit::base::Root::new(view, window, cx)
    });
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    let rows = rows.expect("the view");
    settle(cx);
    (rows, cx)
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

/// Whether the drawn element `id` has the focus: not a handle left focused on nothing drawn.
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

/// The keyboard on Delete, Enter: the dialog opens with the focus in it.
fn ask(rows: &Entity<Rows>, cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        let delete = rows.read(cx).delete.clone();
        window.focus(&delete, cx);
    });
    press(cx, "enter");
    settle(cx);
    assert!(
        cx.update(|window, _| window.try_find("ok").is_some()),
        "the dialog is open"
    );
    assert!(!focused(cx, "delete"), "the dialog has the focus while open");
}

/// Tabs in the dialog until its button `id` ("ok", "cancel") has the focus, then Enter.
fn press_in_dialog(cx: &mut VisualTestContext, id: &'static str) {
    for _ in 0..4 {
        if focused(cx, id) {
            break;
        }
        press(cx, "tab");
    }
    assert!(focused(cx, id), "{id} has the focus");
    press(cx, "enter");
    settle(cx);
}

#[gpui_kit::test]
fn cancel_gives_the_focus_back_to_the_button_that_opened_it(cx: &mut TestAppContext) {
    let (rows, cx) = open(cx, Confirming::default());
    ask(&rows, cx);
    press_in_dialog(cx, "cancel");
    assert!(
        cx.update(|window, _| window.try_find("ok").is_none()),
        "the dialog is closed"
    );
    assert_eq!(
        cx.update(|_, cx| rows.read(cx).confirmed.get()),
        0,
        "Enter on Cancel cancels: nothing confirmed"
    );
    assert!(focused(cx, "delete"), "Delete has the focus again");
    assert!(
        cx.update(|window, _| window.last_input_was_keyboard()),
        "its ring shows"
    );
}

#[gpui_kit::test]
fn escape_gives_the_focus_back_to_the_button_that_opened_it(cx: &mut TestAppContext) {
    let (rows, cx) = open(cx, Confirming::default());
    ask(&rows, cx);
    press(cx, "escape");
    settle(cx);
    assert_eq!(cx.update(|_, cx| rows.read(cx).confirmed.get()), 0, "nothing confirmed");
    assert!(focused(cx, "delete"), "Delete has the focus again");
    assert!(
        cx.update(|window, _| window.last_input_was_keyboard()),
        "its ring shows"
    );
}

#[gpui_kit::test]
fn a_confirm_that_removes_the_button_gives_the_focus_to_the_owners_target(cx: &mut TestAppContext) {
    let (rows, cx) = open(
        cx,
        Confirming {
            removes: true,
            names_next: true,
            ..Confirming::default()
        },
    );
    ask(&rows, cx);
    press_in_dialog(cx, "ok");
    assert!(!cx.update(|_, cx| rows.read(cx).row.get()), "the row is gone");
    assert!(focused(cx, "next"), "the owner's target has the focus");
    assert!(
        cx.update(|window, _| window.last_input_was_keyboard()),
        "its ring shows"
    );
}

#[gpui_kit::test]
fn a_confirm_with_no_target_gives_the_focus_back_where_it_was(cx: &mut TestAppContext) {
    let (rows, cx) = open(cx, Confirming::default());
    ask(&rows, cx);
    press_in_dialog(cx, "ok");
    assert_eq!(cx.update(|_, cx| rows.read(cx).confirmed.get()), 1, "confirmed once");
    assert!(
        cx.update(|window, _| window.try_find("ok").is_none()),
        "the dialog is closed"
    );
    assert!(
        focused(cx, "delete"),
        "Delete, which had the focus before, has it again"
    );
}

#[gpui_kit::test]
fn a_confirm_handler_that_moves_the_focus_keeps_it_there(cx: &mut TestAppContext) {
    let (rows, cx) = open(
        cx,
        Confirming {
            removes: true,
            focuses_next: true,
            ..Confirming::default()
        },
    );
    ask(&rows, cx);
    press_in_dialog(cx, "ok");
    assert!(focused(cx, "next"), "where the handler put it");
}

#[gpui_kit::test]
fn a_click_on_cancel_gives_the_focus_back_without_a_ring(cx: &mut TestAppContext) {
    let (rows, cx) = open(cx, Confirming::default());
    ask(&rows, cx);
    cx.update(|window, cx| window.click("cancel", cx));
    settle(cx);
    assert_eq!(cx.update(|_, cx| rows.read(cx).confirmed.get()), 0, "nothing confirmed");
    assert!(focused(cx, "delete"), "Delete has the focus again");
    assert!(
        !cx.update(|window, _| window.last_input_was_keyboard()),
        "no ring after a click"
    );
}

#[gpui_kit::test]
fn enter_right_after_it_opens_cancels(cx: &mut TestAppContext) {
    let (rows, cx) = open(cx, Confirming::default());
    ask(&rows, cx);
    assert!(
        focused(cx, "cancel"),
        "it opens with the focus on Cancel, no Tab pressed"
    );
    press(cx, "enter");
    settle(cx);
    assert_eq!(cx.update(|_, cx| rows.read(cx).confirmed.get()), 0, "nothing confirmed");
    assert!(focused(cx, "delete"), "Delete has the focus again");
}
