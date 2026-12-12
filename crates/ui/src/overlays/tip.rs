//! A tooltip the keyboard sees as well as the pointer.
//!
//! gpui-kit's tooltips show on hover only, and the overlay that draws them is private to
//! gpui-component: this draws gpui-kit's own `Tooltip` view for the keyboard too, until gpui-kit
//! does (tracked in [#631](https://github.com/axel7083/gargouille/issues/631)).

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, AnyElement, AnyView, App, Bounds, ElementId, Entity, KeyDownEvent, Pixels, SharedString,
    TestSupportExt as _, Window, anchored, canvas, deferred, div,
};

use crate::keyboard;
use crate::tokens::Width;

/// Where an element was drawn last frame, in the window: kept across frames by its owner.
pub(crate) type Drawn = Rc<Cell<Option<Bounds<Pixels>>>>;

/// Escape for [`Tip`]s, owned by what holds the keys: the control focused (a button), the item
/// that is a tab stop, the list whose keys are on a row (an [`ItemGroup`](crate::ItemGroup)).
/// That owner calls [`Escape::frame`] as it draws and [`Escape::hides`] from its own key
/// handler; its tips say whether they show. One dismissal, whoever has the keys.
#[derive(Clone, Default)]
pub(crate) struct Escape(Rc<Cell<Escaped>>);

/// Whether a tooltip shows to the keyboard (last frame), and whether Escape hid it.
#[derive(Clone, Copy, Default)]
struct Escaped {
    open: bool,
    dismissed: bool,
}

impl Escape {
    /// On Escape: hides the tooltip the keyboard sees, if one shows; whether one did (the key is
    /// then the tooltip's, going no further).
    pub(crate) fn hides(&self) -> bool {
        let escaped = self.0.get();
        let hides = escaped.open && !escaped.dismissed;
        if hides {
            self.0.set(Escaped {
                open: false,
                dismissed: true,
            });
        }
        hides
    }

    /// From its owner's key handler: Escape hides the tooltip the keyboard sees, if one shows,
    /// and goes no further then; any other key, or Escape with none shown, goes on.
    pub(crate) fn on_key(&self, event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
        if keyboard::cancels(event) && self.hides() {
            cx.stop_propagation();
            window.refresh();
        }
    }

    /// The keys moved (another row) or left: its tooltip shows again.
    pub(crate) fn reset(&self) {
        self.0.set(Escaped::default());
    }

    /// Its owner draws: no tooltip shows yet.
    pub(crate) fn frame(&self) {
        self.0.set(Escaped {
            open: false,
            ..self.0.get()
        });
    }
}

/// What a [`Tip`] keeps across frames: the tooltip drawn for the text it last showed, and where
/// its trigger was drawn last.
#[derive(Default)]
struct TipState {
    drawn: Option<(SharedString, AnyView)>,
    trigger: Drawn,
}

/// A tooltip saying `text` over a trigger: while the pointer rests on it, as gpui-kit's do, and
/// while the keyboard is on it (the WAI-ARIA tooltip pattern). Escape, handled by the owner of
/// the keys through its [`Escape`], hides it until the keys move or leave, and goes no further
/// then. Built with [`Tip::new`], put on its trigger with [`Tip::wrap`]; the tooltip is
/// `{id}-tip`.
///
/// It only shows what the trigger is already named: its owner names it with `text`, or with a
/// name holding it.
pub(crate) struct Tip {
    id: ElementId,
    text: SharedString,
    whole: Option<Pixels>,
    keyboard: bool,
    shown: bool,
    over: Option<Drawn>,
    escape: Escape,
}

impl Tip {
    /// A tooltip `id` saying `text`, hidden by the `escape` of what holds the keys.
    pub(crate) fn new(id: impl Into<ElementId>, text: impl Into<SharedString>, escape: Escape) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            whole: None,
            keyboard: false,
            shown: false,
            over: None,
            escape,
        }
    }

    /// Only while the trigger is drawn narrower than `whole`, the width that shows all of what
    /// it cuts (a label shortened): measured as it is drawn, it shows from the frame after.
    pub(crate) fn when_narrower_than(mut self, whole: Pixels) -> Self {
        self.whole = Some(whole);
        self
    }

    /// Whether the keyboard is on the trigger: its owner says (a control focused from the
    /// keyboard, the row the keys of a list are on, a toggletip focused by a click too).
    pub(crate) fn keyboard(mut self, on: bool) -> Self {
        self.keyboard = on;
        self
    }

    /// Shows it whatever the keyboard does: for a story.
    pub(crate) fn shown(mut self, shown: bool) -> Self {
        self.shown = shown;
        self
    }

    /// Over the element drawn at `over` (the bar a button is in), its bottom-right corner on its
    /// top-right one, rather than under the trigger: so that it covers nothing of that element.
    pub(crate) fn over(mut self, over: Drawn) -> Self {
        self.over = Some(over);
        self
    }

    /// `trigger` with the tooltip: measured as it is drawn.
    pub(crate) fn wrap<E>(self, trigger: E, window: &mut Window, cx: &mut App) -> E
    where
        E: StatefulInteractiveElement + ParentElement + Styled + FluentBuilder,
    {
        let Self {
            id,
            text,
            whole,
            keyboard,
            shown,
            over,
            escape,
        } = self;
        let state = window.use_keyed_state((id.clone(), "tip"), cx, |_, _| TipState::default());
        // The keys left: hidden no more.
        if !keyboard {
            escape.reset();
        }
        let dismissed = escape.0.get().dismissed;
        let at = state.read(cx).trigger.clone();
        // Cut last frame: narrower than its whole width.
        let narrower = move |bounds: Option<Bounds<Pixels>>| match whole {
            None => true,
            Some(whole) => bounds.is_some_and(|bounds| bounds.size.width.round() < whole.round()),
        };
        let cut = narrower(at.get());
        let by_keyboard = cut && keyboard && !dismissed;
        if by_keyboard {
            escape.0.set(Escaped {
                open: true,
                dismissed: false,
            });
        }
        let open = cut && (shown || by_keyboard);
        let view = open.then(|| drawn(&state, &text, window, cx));
        let placed = match &over {
            Some(over) => over.get().map(|bounds| (bounds, Anchor::BottomRight, Anchor::TopRight)),
            None => at.get().map(|bounds| (bounds, Anchor::TopLeft, Anchor::BottomLeft)),
        };
        // Measured as it is drawn: a change of what shows draws once more.
        let measure = canvas(
            move |bounds, window, _| {
                let before = at.replace(Some(bounds));
                if before != Some(bounds) && (open || narrower(before) != narrower(Some(bounds))) {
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
            .when(cut && !open, |trigger| {
                let text = text.clone();
                trigger.tooltip(move |window, cx| tooltip(&text).build(window, cx))
            })
            .children(view.zip(placed).map(|(view, (bounds, anchor, corner))| {
                // Over everything, on the other side if the window has no room on this one.
                deferred(
                    anchored().anchor(anchor).attach(bounds, corner).child(
                        div()
                            .id(ElementId::Name(format!("{id}-tip").into()))
                            .test_support()
                            .test_text(text)
                            .child(view),
                    ),
                )
            }))
    }
}

/// What a part's natural width was measured for (its text, the rem size) and that width.
type Natural = Option<(SharedString, gpui_kit::Pixels, gpui_kit::Pixels)>;

/// The width of the `part` of the element `id` saying `text`, laid out by `natural` at its natural
/// width on one line: measured again only when its text or the rem size changes.
pub(crate) fn natural_width(
    id: &ElementId,
    part: &'static str,
    text: &SharedString,
    natural: impl FnOnce(&mut Window, &mut App) -> AnyElement,
    window: &mut Window,
    cx: &mut App,
) -> gpui_kit::Pixels {
    let rem = window.rem_size();
    let kept = window.use_keyed_state((id.clone(), part), cx, |_, _| Natural::None);
    if let Some((measured, at, width)) = kept.read(cx).clone()
        && measured == *text
        && at == rem
    {
        return width;
    }
    let width = natural(window, cx)
        .layout_as_root(
            gpui_kit::size(
                gpui_kit::AvailableSpace::MaxContent,
                gpui_kit::AvailableSpace::MaxContent,
            ),
            window,
            cx,
        )
        .width;
    kept.update(cx, |kept, _| *kept = Some((text.clone(), rem, width)));
    width
}

/// The tooltip drawn for `text`: the one kept, unless its text changed.
fn drawn(state: &Entity<TipState>, text: &SharedString, window: &mut Window, cx: &mut App) -> AnyView {
    if let Some((drawn, view)) = &state.read(cx).drawn
        && drawn == text
    {
        return view.clone();
    }
    let view = tooltip(text).build(window, cx);
    state.update(cx, |state, _| state.drawn = Some((text.clone(), view.clone())));
    view
}

/// gpui-kit's tooltip saying `text`, no wider than a side panel: a long text wraps.
fn tooltip(text: &SharedString) -> Tooltip {
    Tooltip::new(text.clone()).max_w(Width::Sidebar)
}
