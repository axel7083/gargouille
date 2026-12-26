//! The dialogs open in each window, the one on top last: what every kind of dialog shares,
//! whatever it draws. gpui-kit keeps such a list too, and tells nobody what is in it.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::base::layer_priority;
use gpui_kit::base::motion::{Presence, Transition};
use gpui_kit::component::dialog::{ANIMATION_DURATION, Cancel, DialogId};
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, window_paddings};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyWindowHandle, App, Bounds, Global, TestSupportExt as _, WeakFocusHandle, Window, canvas, deferred, div, fill,
    point,
};

/// What runs once a dialog closed.
pub(super) type CloseHandler = Rc<dyn Fn(&mut Window, &mut App)>;

/// A dialog that was opened: whether it still is, and what closes it.
///
/// Kept by who opened it, to not open it twice, or to close that one rather than the one on top.
/// The default one is of no dialog: not open.
#[derive(Clone, Default)]
pub struct DialogHandle(Rc<Opened>);

#[derive(Default)]
struct Opened {
    /// gpui-kit's name for it, while it is open.
    id: Cell<Option<DialogId>>,
    /// Whether another was open under it as it opened.
    stacked: bool,
    /// What had the focus as it opened.
    returns_to: RefCell<Option<WeakFocusHandle>>,
    on_close: RefCell<Option<CloseHandler>>,
}

impl DialogHandle {
    /// Whether it is open. Not while it fades out.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.0.id.get().is_some()
    }

    /// Closes it, wherever it is among the dialogs of `window`, the one it opened in; one that is
    /// closed stays so. On top, it gives the focus back; under another, it leaves the focus
    /// there, and the one over it gives it back in its place.
    pub fn close(&self, window: &mut Window, cx: &mut App) {
        let Some((id, on_top)) = self.leave(window, cx) else {
            return;
        };
        // Does nothing when gpui-kit closed it: Escape, a click outside.
        window.close_dialog_by_id(id, cx);
        if on_top && !self.focus_returns(window) {
            window.blur(cx);
        }
        if let Some(on_close) = self.0.on_close.take() {
            // Its owner may be what closes it, in the middle of its own update.
            window.defer(cx, move |window, cx| on_close(window, cx));
        }
    }

    /// Whether it opened over another dialog: in the middle of the window then, for its whole
    /// life, as gpui-kit's place for one alone would be against the top edge of a large one.
    pub(super) fn stacked(&self) -> bool {
        self.0.stacked
    }

    /// What dims the dialogs under it: nothing for one that opened alone. Drawn anywhere in the
    /// dialog, it takes no room there.
    pub(super) fn dim(&self, window: &Window, cx: &App) -> Option<Dim> {
        self.stacked().then(|| Dim {
            shown: self.is_over_another(window, cx),
        })
    }

    fn is_over_another(&self, window: &Window, cx: &App) -> bool {
        cx.try_global::<DialogStacks>()
            .and_then(|stacks| stacks.0.get(&window.window_handle()))
            .and_then(|stack| stack.iter().position(|dialog| dialog.is(self)))
            .is_some_and(|under| under > 0)
    }

    fn is(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }

    /// Whether what had the focus as it opened is there to have it again.
    fn focus_returns(&self, window: &Window) -> bool {
        self.0
            .returns_to
            .borrow()
            .as_ref()
            .and_then(WeakFocusHandle::upgrade)
            .is_some_and(|focus| focus.is_rendered(window))
    }

    /// Takes it off `window`'s stack: its id, and whether it was on top. `None` when it isn't there.
    fn leave(&self, window: &Window, cx: &mut App) -> Option<(DialogId, bool)> {
        let stacks = &mut cx.default_global::<DialogStacks>().0;
        let stack = stacks.get_mut(&window.window_handle())?;
        let place = stack.iter().position(|dialog| dialog.is(self))?;
        stack.remove(place);
        let on_top = match stack.get(place) {
            Some(over) => {
                over.0.returns_to.replace(self.0.returns_to.take());
                false
            }
            None => true,
        };
        if stack.is_empty() {
            stacks.remove(&window.window_handle());
        }
        Some((self.0.id.take()?, on_top))
    }
}

impl std::fmt::Debug for DialogHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DialogHandle")
            .field("open", &self.is_open())
            .finish_non_exhaustive()
    }
}

/// The open dialogs of each window that has some, the one on top last.
#[derive(Default)]
struct DialogStacks(HashMap<AnyWindowHandle, Vec<DialogHandle>>);

impl Global for DialogStacks {}

/// Opens the dialog `show` gives gpui-kit, over those open in `window`. `show` has the kit call
/// [`DialogHandle::close`] when it closes the dialog itself. `on_close` runs once, however it
/// closes, the focus already given back.
pub(super) fn open(
    window: &mut Window,
    cx: &mut App,
    on_close: Option<CloseHandler>,
    show: impl FnOnce(DialogHandle, &mut Window, &mut App) -> DialogId,
) -> DialogHandle {
    let this = window.window_handle();
    let windows = cx.windows();
    let stacks = &mut cx.default_global::<DialogStacks>().0;
    // A window closed with a dialog open told nobody.
    stacks.retain(|window, _| *window == this || windows.contains(window));
    let handle = DialogHandle(Rc::new(Opened {
        id: Cell::new(None),
        stacked: stacks.contains_key(&this),
        returns_to: RefCell::new(window.focused(cx).map(|focus| focus.downgrade())),
        on_close: RefCell::new(on_close),
    }));
    let id = show(handle.clone(), window, cx);
    handle.0.id.set(Some(id));
    cx.default_global::<DialogStacks>()
        .0
        .entry(this)
        .or_default()
        .push(handle.clone());
    handle
}

/// Whether a dialog is open in `window`. While one is, gpui-kit keeps the focus in the one on top
/// (what had it in there gone, what is around it has it): nothing under it should take it.
#[must_use]
pub fn has_open_dialog(window: &Window, cx: &App) -> bool {
    cx.try_global::<DialogStacks>()
        .is_some_and(|stacks| stacks.0.contains_key(&window.window_handle()))
}

/// Gives `part`, a part of a dialog, Escape while the focus is in it, before the dialog: `handler`
/// ends what the part is in the middle of (a row edited in place), and says whether it did. If
/// not, Escape goes on, and closes the dialog. What has the focus and has a use for Escape itself
/// (an open menu, a field that empties) comes before.
#[must_use]
pub fn escape_first<E: InteractiveElement>(part: E, handler: impl Fn(&mut Window, &mut App) -> bool + 'static) -> E {
    part.on_action(move |_: &Cancel, window, cx| {
        if !handler(window, cx) {
            cx.propagate();
        }
    })
}

/// Closes the dialog on top.
pub fn close_dialog(window: &mut Window, cx: &mut App) {
    let top = cx
        .try_global::<DialogStacks>()
        .and_then(|stacks| stacks.0.get(&window.window_handle())?.last().cloned());
    if let Some(top) = top {
        top.close(window, cx);
    }
}

/// The dim between a dialog and those under it. gpui-kit draws one alone, under them all.
#[derive(IntoElement)]
pub(super) struct Dim {
    shown: bool,
}

impl RenderOnce for Dim {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // As long as the dialog itself comes and goes.
        let sample = Presence::new("dialog-dim", self.shown)
            .transition(Transition::new(*ANIMATION_DURATION))
            .sample(window, cx);
        let color = cx.theme().overlay.opacity(sample.progress);
        // Painted over the window's frame itself, not laid out there: from where the dialog holds
        // it, a layout is a fraction of a pixel off. In the lowest place of this dialog's layer:
        // over the dialogs under it and their popups, under its own surface.
        deferred(div().id("dialog-dim").test_support().absolute().child(canvas(
            |_, _, _| {},
            move |_, (), window, _| {
                let (frame, whole) = (window_paddings(window), window.viewport_size());
                let bounds = Bounds::from_corners(
                    point(frame.left, frame.top),
                    point(whole.width - frame.right, whole.height - frame.bottom),
                );
                window.paint_quad(fill(bounds, color));
            },
        )))
        .with_priority(layer_priority(0))
    }
}
