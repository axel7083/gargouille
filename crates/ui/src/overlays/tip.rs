//! A tooltip the keyboard sees as well as the pointer: gpui-kit's show on hover only.

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    Anchor, AnyView, App, Bounds, Div, ElementId, Entity, FocusHandle, KeyDownEvent, Pixels, SharedString, Stateful,
    TestSupportExt as _, Window, anchored, canvas, deferred, div,
};

/// What a [`tip`] keeps across frames: whether Escape hid it, until the focus leaves, the
/// tooltip drawn for the text it last showed, and where its trigger was drawn last.
#[derive(Default)]
struct TipState {
    dismissed: bool,
    drawn: Option<(SharedString, AnyView)>,
    trigger: Rc<Cell<Option<Bounds<Pixels>>>>,
}

/// `trigger`, a control focused by `focus` inside it, showing `text` in a tooltip: while the
/// pointer rests on it, as gpui-kit's do, and while the keyboard focused the control (the
/// WAI-ARIA tooltip pattern), under it, or over it where the window has no room under it. Escape hides it
/// until the focus leaves, and goes no further then. `shown` draws it whatever the focus does:
/// for a story of it. The tooltip is `{id}-tip`.
///
/// It only shows what the control is already named: its owner names it with `text`, or with a
/// name holding it. Without `text` (nothing to add yet: a label drawn whole), no tooltip; the
/// trigger is still measured, so that one shows at once when there is text.
pub(crate) fn tip(
    trigger: Stateful<Div>,
    id: &ElementId,
    text: Option<SharedString>,
    focus: &FocusHandle,
    shown: bool,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let state = window.use_keyed_state((id.clone(), "tip"), cx, |_, _| TipState::default());
    let focused = focus.is_focused(window);
    if !focused && state.read(cx).dismissed {
        state.update(cx, |state, _| state.dismissed = false);
    }
    let by_keyboard = focused && window.last_input_was_keyboard() && !state.read(cx).dismissed;
    let open = text.is_some() && (shown || by_keyboard);
    let view = text
        .as_ref()
        .filter(|_| open)
        .map(|text| drawn(&state, text, window, cx));
    // Where the trigger is, measured as it is drawn: the tooltip hangs from it the frame after.
    let at = state.read(cx).trigger.clone();
    let placed = at.get();
    let measure = canvas(
        move |bounds, window, _| {
            if at.replace(Some(bounds)) != Some(bounds) && open {
                window.request_animation_frame();
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0();
    trigger
        .relative()
        .child(measure)
        // One tooltip at a time: the keyboard's, or the pointer's.
        .when_some(text.filter(|_| !open), |trigger, text| {
            trigger.tooltip(move |window, cx| Tooltip::new(text.clone()).build(window, cx))
        })
        .when(open && by_keyboard, |trigger| {
            trigger.on_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    state.update(cx, |state, _| state.dismissed = true);
                    cx.stop_propagation();
                    window.refresh();
                }
            })
        })
        .children(view.zip(placed).map(|(view, placed)| {
            // Over everything, its top-left corner on the trigger's bottom-left one.
            deferred(
                anchored()
                    .anchor(Anchor::TopLeft)
                    .attach(placed, Anchor::BottomLeft)
                    .child(
                        div()
                            .id(ElementId::Name(format!("{id}-tip").into()))
                            .test_support()
                            .child(view),
                    ),
            )
        }))
}

/// The tooltip drawn for `text`: the one kept, unless its text changed.
fn drawn(state: &Entity<TipState>, text: &SharedString, window: &mut Window, cx: &mut App) -> AnyView {
    if let Some((drawn, view)) = &state.read(cx).drawn
        && drawn == text
    {
        return view.clone();
    }
    let view = Tooltip::new(text.clone()).build(window, cx);
    state.update(cx, |state, _| state.drawn = Some((text.clone(), view.clone())));
    view
}
