//! A large dialog over a window: a list and a page in it, alone, under a form, and in the
//! smallest window the app has.

#![expect(
    clippy::disallowed_methods,
    reason = "a story's canvas is a fixed size, not part of the interface"
)]

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, FocusHandle, Window, div, rems, size};

use super::Story;
use crate::tokens::{Radius, Space, Width};
use crate::{
    Dialog, Field, FormSection, Input, InputState, Item, ItemGroup, ItemSize, LargeDialog, SidebarItem, open_dialog,
    open_large_dialog,
};

pub(super) fn stories() -> Vec<Story> {
    let story = |name, render| Story {
        component: "LargeDialog",
        name,
        size: size(rems(1600. / 14.), rems(1100. / 14.)),
        render,
    };
    vec![
        story("large-dialog", |window, cx| over_a_window(false, window, cx)),
        story("large-dialog-form", |window, cx| over_a_window(true, window, cx)),
        Story {
            size: size(rems(848. / 14.), rems(480. / 14.)),
            ..story("large-dialog-small-window", |window, cx| {
                over_a_window(false, window, cx)
            })
        },
    ]
}

/// A window, the dialog really opened over it, and a form over that one: what dims what is only
/// so in a window's own layers.
fn over_a_window(form: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    window.use_keyed_state("large-dialog-opened", cx, |window, cx| {
        window.defer(cx, move |window, cx| {
            let pages = cx.new(|cx| Pages {
                focus: cx.focus_handle(),
            });
            let focus = pages.read(cx).focus.clone();
            open_large_dialog(
                window,
                cx,
                LargeDialog::new("Preferences", "Close", pages).initial_focus(&focus),
            );
            if form {
                open_form(window, cx);
            }
        });
    });
    super::views::a_list(window, cx)
}

fn open_form(window: &mut Window, cx: &mut App) {
    let name = cx.new(|cx| InputState::new(window, cx).default_value("HTTPS_PROXY"));
    let value = cx.new(|cx| InputState::new(window, cx).default_value("http://proxy.acme.example:3128"));
    open_dialog(window, cx, move |_, _| {
        let (name, value) = (name.clone(), value.clone());
        Dialog::new("Add a variable")
            .description("For the next session.")
            .body(move |_, _| {
                div()
                    .flex()
                    .flex_col()
                    .gap(Space::Lg)
                    .child(Field::new("name-field", "Name").control(Input::new("name", &name, "Name")))
                    .child(Field::new("value-field", "Value").control(Input::new("value", &value, "Value")))
                    .into_any_element()
            })
            .action("Cancel", false, |_, _, _| {})
            .action("Add", true, |_, _, _| {})
    });
}

/// A list of pages beside one of them, longer than the smallest window.
struct Pages {
    focus: FocusHandle,
}

impl Render for Pages {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let list = ["General", "Editor", "Network", "Updates"].map(|name| {
            SidebarItem::new(name, name)
                .active(name == "Network")
                .on_click(|_, _, _| {})
        });
        let section = |id: &'static str, title: &'static str, rows: [(&'static str, &'static str); 3], cx: &App| {
            let rows = rows.into_iter().fold(ItemGroup::new(id, title), |group, (row, about)| {
                group.item(Item::new(row).size(ItemSize::Sm).title(row).description(about))
            });
            FormSection::new((id, 0_usize), title).child(
                div()
                    .rounded(Radius::Lg.get(cx))
                    .bg(cx.theme().muted)
                    .p(Space::Xxs)
                    .child(rows),
            )
        };
        div()
            .size_full()
            .flex()
            .track_focus(&self.focus)
            .child(
                div()
                    .flex_none()
                    .w(Width::Sidebar)
                    .h_full()
                    .p(Space::Md)
                    .border_r_1()
                    .border_color(cx.theme().border)
                    .children(list),
            )
            .child(
                div()
                    .id("page")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scroll()
                    .px(Space::Xl)
                    .py(Space::Lg)
                    .flex()
                    .flex_col()
                    .gap(Space::Xl)
                    .child(section(
                        "proxy",
                        "Proxy",
                        [
                            ("Address", "Asked for every request but the local ones."),
                            ("Sign in", "Kept in the system keychain."),
                            ("Exceptions", "Reached without the proxy."),
                        ],
                        cx,
                    ))
                    .child(section(
                        "limits",
                        "Limits",
                        [
                            ("Requests at once", "To the same host."),
                            ("Time to wait", "Before a request is given up."),
                            ("Retries", "After a failure of the network."),
                        ],
                        cx,
                    )),
            )
    }
}
