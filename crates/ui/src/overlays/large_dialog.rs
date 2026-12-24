//! A dialog as large as a window of its own, and what every large dialog shares.

use std::rc::Rc;

use gpui_kit::component::dialog::{Cancel, Dialog as KitDialog};
use gpui_kit::component::input::Escape;
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, window_paddings};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyView, App, Div, FocusHandle, FontWeight, Pixels, Rems, Role, SharedString, Size, TestSupportExt as _, Window,
    div, size,
};

use super::dialog_stack::{self, CloseHandler, DialogHandle};
use crate::theme::ActiveSurfaces as _;
use crate::tokens::{self, ControlSize, Radius, Space};
use crate::{Button, ButtonVariant, IconName, Label};

/// A task that needs a window of its own, over the window: a title bar, and content that lays
/// itself out under it. One size whatever it shows, smaller only when the window is.
///
/// Opened with [`open_large_dialog`]. Its content is a view, drawn with each frame of the dialog:
/// it lives as long as the dialog, whatever becomes of what is under it. Other dialogs and popups
/// open over it. Escape, its close button and a click outside close it, when nothing is open over
/// it; what its content does with Escape (a field that empties) comes first, and an Escape it
/// lets go on closes the dialog.
///
/// One at a time in a window: what is large enough to need one holds all of its task, and its parts
/// are found by one id each (`large-dialog`, `large-dialog-close`).
///
/// Closed, the focus goes back to what had it when it opened. When that is gone, nothing has the
/// focus: [`on_close`](Self::on_close) is where its owner gives it a place.
///
/// Follows [shadcn-svelte's dialog](https://www.shadcn-svelte.com/docs/components/dialog).
#[derive(Clone)]
pub struct LargeDialog {
    title: SharedString,
    close: SharedString,
    content: AnyView,
    focus: Option<FocusHandle>,
    on_escape: Option<EscapeHandler>,
    on_close: Option<CloseHandler>,
}

/// What Escape does; `true`: it was for that, and the dialog stays.
type EscapeHandler = Rc<dyn Fn(&mut Window, &mut App) -> bool>;

impl LargeDialog {
    /// `content` under a bar titled `title`, which names the dialog to assistive technology too;
    /// `close` names its close button ("Close"). The content fills its room with `size_full`, and
    /// scrolls what is longer.
    pub fn new(title: impl Into<SharedString>, close: impl Into<SharedString>, content: impl Into<AnyView>) -> Self {
        Self {
            title: title.into(),
            close: close.into(),
            content: content.into(),
            focus: None,
            on_escape: None,
            on_close: None,
        }
    }

    /// What has the focus as it opens, in its content; its first control, the close button,
    /// without this.
    #[must_use]
    pub fn initial_focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    /// What Escape does first, wherever the focus is in it: ends a search, say. Saying `true`, it
    /// took it and the dialog stays; `false`, the dialog closes. What has the focus and wants
    /// Escape for itself (an open menu) comes before.
    #[must_use]
    pub fn on_escape(mut self, handler: impl Fn(&mut Window, &mut App) -> bool + 'static) -> Self {
        self.on_escape = Some(Rc::new(handler));
        self
    }

    /// Runs once it closed, however it did (Escape, its button, a click outside,
    /// [`DialogHandle::close`]), after the focus went back: `window.focused` says whether what
    /// had it was still there. Deferred, so it may update what closed it.
    #[must_use]
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }

    fn into_kit(self, dialog: KitDialog, handle: &DialogHandle, window: &Window, cx: &App) -> KitDialog {
        let frame = window_paddings(window);
        let room = window.viewport_size() - size(frame.left + frame.right, frame.top + frame.bottom);
        let size = tokens::large_dialog(room, window.rem_size());
        let handle = handle.clone();
        large(dialog, size, cx).content(move |content, window, cx| {
            content.p_0().size_full().child(
                // gpui-kit names a dialog only by a title it draws itself: this group, which has
                // the focus in it, is named.
                div()
                    .id("large-dialog")
                    .test_support()
                    .role(Role::Group)
                    .aria_label(self.title.clone())
                    .when_some(self.on_escape.clone(), |group, first| {
                        // From a field, which has an Escape of its own, then from anywhere.
                        let from_field = first.clone();
                        group
                            .on_action(move |_: &Escape, window, cx| {
                                if !from_field(window, cx) {
                                    cx.propagate();
                                }
                            })
                            .on_action(move |_: &Cancel, window, cx| {
                                if !first(window, cx) {
                                    cx.propagate();
                                }
                            })
                    })
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(self.title_bar(&handle, cx))
                    .child(div().flex_1().min_h_0().overflow_hidden().child(self.content.clone()))
                    .children(handle.dim(window, cx)),
            )
        })
    }

    /// The title in the middle, the close button at the end, a line under them.
    fn title_bar(&self, handle: &DialogHandle, cx: &App) -> impl IntoElement + use<> {
        let handle = handle.clone();
        bar(cx)
            .id("large-dialog-bar")
            .test_support()
            .relative()
            .justify_center()
            // As much on both sides as the button takes, so the title is in the middle.
            .px(bar_height())
            .border_b_1()
            .border_color(cx.theme().border)
            .bg(cx.surfaces().canvas)
            .child(
                Label::new(self.title.clone())
                    .id("large-dialog-title")
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate(),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right(Space::Sm)
                    .flex()
                    .items_center()
                    .child(
                        Button::icon("large-dialog-close", IconName::Close, self.close.clone())
                            .variant(ButtonVariant::Ghost)
                            .size(ControlSize::Sm)
                            .tooltip(format!("{} (Esc)", self.close))
                            .on_click(move |_, window, cx| handle.close(window, cx)),
                    ),
            )
    }
}

impl std::fmt::Debug for LargeDialog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LargeDialog")
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}

/// Opens `dialog` over the window. Its owner keeps the handle: it says whether the dialog is
/// still open, so as not to open a second one, and closes it.
pub fn open_large_dialog(window: &mut Window, cx: &mut App, dialog: LargeDialog) -> DialogHandle {
    let (focus, on_close) = (dialog.focus.clone(), dialog.on_close.clone());
    let handle = dialog_stack::open(window, cx, on_close, |handle, window, cx| {
        window.open_dialog(cx, move |kit, window, cx| {
            let closed = handle.clone();
            dialog
                .clone()
                .into_kit(kit, &handle, window, cx)
                .on_close(move |_, window, cx| closed.close(window, cx))
        })
    });
    if let Some(focus) = focus {
        window.focus(&focus, cx);
    }
    handle
}

/// `dialog` as a surface of `size` in the middle of the window, with nothing of gpui-kit's on it:
/// its content draws all of it, its [`bar`] first.
pub(super) fn large(dialog: KitDialog, size: Size<Pixels>, cx: &App) -> KitDialog {
    dialog
        .w(size.width)
        .max_w(size.width)
        .h(size.height)
        .centered()
        .close_button(false)
        .p_0()
        .overflow_hidden()
        .rounded(Radius::Xl.get(cx))
        // Enter closes nothing: what is focused takes it.
        .on_ok(|_, _, _| false)
}

/// The bar over a large dialog's content. It rounds its own top corners: the dialog doesn't cut
/// what it holds at its own.
pub(super) fn bar(cx: &App) -> Div {
    div()
        .flex_none()
        .h(bar_height())
        .flex()
        .items_center()
        .rounded_t(Radius::Xl.inside_border(cx))
}

/// How tall a [`bar`] is.
pub(super) fn bar_height() -> Rems {
    ControlSize::Sm.height() + Space::Sm.rems() + Space::Sm.rems()
}
