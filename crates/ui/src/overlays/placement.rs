//! Where a popup opened from a trigger goes: on the side its owner prefers when it fits there,
//! on the other side when it fits only there or has more room there (#802).
//!
//! gpui-kit places a popup by one of its corners at its trigger's, then shifts it into the window:
//! that keeps it inside, along the trigger's edge (shadcn-svelte's `avoidCollisions` shift), but a
//! popup too tall for the room under its trigger is pushed up over it. Choosing the corner needs
//! the popup's size before it is laid out, so the popup is measured as it opens, and its side kept
//! while it is open: it does not jump as it grows or shrinks.

use gpui_kit::component::Selectable;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Decorations, ElementId, Entity, Interactivity, Pixels, StyleRefinement,
    Window, canvas, div, point, size,
};

use crate::tokens::Space;

/// What a popup opened from a trigger knows of where it opens.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(crate) struct Opening {
    /// Its trigger's bounds in the window, as last drawn.
    trigger: Option<Bounds<Pixels>>,
    /// Where it is in its life.
    stage: Stage,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Closed: its owner's side.
    #[default]
    Closed,
    /// Opening: measured on its next draw, its side chosen then.
    Opening,
    /// Open on the side chosen as it opened: flipped to the other side or not.
    Open { flipped: bool },
}

/// The state of the popup `id` of a trigger, kept with it; `open` when it is first drawn open.
pub(crate) fn opening(id: &ElementId, open: bool, window: &mut Window, cx: &mut App) -> Entity<Opening> {
    window.use_keyed_state((id.clone(), "opening"), cx, move |_, _| Opening {
        trigger: None,
        stage: if open { Stage::Opening } else { Stage::Closed },
    })
}

/// Notes that the popup opens (`true`) or closes: as it opens, it is measured on its next draw.
pub(crate) fn set_open(opening: &Entity<Opening>, open: bool, cx: &mut App) {
    opening.update(cx, |opening, _| {
        opening.stage = match (open, opening.stage) {
            (false, _) => Stage::Closed,
            (true, Stage::Closed) => Stage::Opening,
            (true, stage) => stage,
        };
    });
}

/// Whether the popup goes on the side opposite its owner's: when it is opening, measured by
/// `measure` (its size at its natural width, or within `width`), and its trigger was drawn. Kept
/// while it is open.
pub(crate) fn flipped(
    opening: &Entity<Opening>,
    above: bool,
    room: Bounds<Pixels>,
    measure: impl FnOnce(&mut Window, &mut App) -> AnyElement,
    width: Option<Pixels>,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    let Opening { trigger, stage } = *opening.read(cx);
    match (stage, trigger) {
        (Stage::Open { flipped }, _) => flipped,
        (Stage::Opening, Some(trigger)) => {
            let space = size(
                width.map_or(AvailableSpace::MaxContent, AvailableSpace::Definite),
                AvailableSpace::MaxContent,
            );
            let height = measure(window, cx).layout_as_root(space, window, cx).height;
            let flipped = flips(above, trigger, height, gap(window), room);
            opening.update(cx, |opening, _| opening.stage = Stage::Open { flipped });
            flipped
        }
        _ => false,
    }
}

/// The room a popup may take in `window`: the window, less what gpui-kit keeps clear at its edges
/// (its frame where the app draws it, and a margin).
pub(crate) fn room(window: &Window) -> Bounds<Pixels> {
    let viewport = window.viewport_size();
    let inset = window.client_inset().unwrap_or_default();
    let margin = Space::Sm.rems().to_pixels(window.rem_size());
    let (top, right, bottom, left) = match window.window_decorations() {
        Decorations::Server => (margin, margin, margin, margin),
        Decorations::Client { tiling } => {
            let edge = |tiled: bool| if tiled { margin } else { margin + inset };
            (
                edge(tiling.top),
                edge(tiling.right),
                edge(tiling.bottom),
                edge(tiling.left),
            )
        }
    };
    Bounds::from_corners(
        point(left, top),
        point(viewport.width - right, viewport.height - bottom),
    )
}

/// The gap gpui-kit leaves between a popup and its trigger.
fn gap(window: &Window) -> Pixels {
    Space::Xs.rems().to_pixels(window.rem_size())
}

/// Whether a popup `height` tall, preferring to open `above` its `trigger` (or under it), goes on
/// the other side in `room`: when it doesn't fit on its own side, and fits on the other or has
/// more room there.
pub(crate) fn flips(above: bool, trigger: Bounds<Pixels>, height: Pixels, gap: Pixels, room: Bounds<Pixels>) -> bool {
    let below_room = room.bottom() - trigger.bottom() - gap;
    let above_room = trigger.top() - room.top() - gap;
    let (own, other) = if above {
        (above_room, below_room)
    } else {
        (below_room, above_room)
    };
    height > own && (height <= other || other > own)
}

/// A popup's trigger, its bounds noted in its [`Opening`] each time it is drawn: inside gpui-kit's
/// popup host, so they are the bounds the popup is anchored to.
#[derive(IntoElement)]
pub(crate) struct Tracked<T: IntoElement + 'static> {
    trigger: T,
    opening: Entity<Opening>,
}

impl<T: IntoElement + 'static> Tracked<T> {
    /// `trigger`, noted in `opening`.
    pub(crate) fn new(trigger: T, opening: Entity<Opening>) -> Self {
        Self { trigger, opening }
    }
}

impl<T: IntoElement + Selectable + 'static> Selectable for Tracked<T> {
    fn selected(self, selected: bool) -> Self {
        Self {
            trigger: self.trigger.selected(selected),
            ..self
        }
    }

    fn is_selected(&self) -> bool {
        self.trigger.is_selected()
    }

    fn open(self, open: bool) -> Self {
        Self {
            trigger: self.trigger.open(open),
            ..self
        }
    }

    fn is_open(&self) -> bool {
        self.trigger.is_open()
    }
}

impl<T: IntoElement + Styled + 'static> Styled for Tracked<T> {
    fn style(&mut self) -> &mut StyleRefinement {
        self.trigger.style()
    }
}

impl<T: IntoElement + InteractiveElement + 'static> InteractiveElement for Tracked<T> {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.trigger.interactivity()
    }
}

impl<T: IntoElement + 'static> RenderOnce for Tracked<T> {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let opening = self.opening;
        // A block of its own in the host, as wide as the host, as tall as the trigger.
        div().relative().child(self.trigger).child(
            canvas(
                move |bounds, _, cx| {
                    opening.update(cx, |opening, _| opening.trigger = Some(bounds));
                },
                |_, (), _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
    }
}

/// A button whose menu is placed by its trigger's room.
impl gpui_kit::component::menu::DropdownMenu for Tracked<gpui_kit::component::button::Button> {}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "geometry in pixels, as a window has")]
mod tests {
    use gpui_kit::px;

    use super::*;

    fn bounds(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
    }

    const ROOM: (f32, f32, f32, f32) = (8., 8., 624., 384.);

    fn room() -> Bounds<Pixels> {
        bounds(ROOM.0, ROOM.1, ROOM.2, ROOM.3)
    }

    #[test]
    fn it_stays_under_its_trigger_where_it_fits() {
        assert!(!flips(false, bounds(10., 10., 32., 32.), px(200.), px(4.), room()));
    }

    #[test]
    fn it_opens_above_a_trigger_at_the_bottom() {
        assert!(flips(false, bounds(10., 360., 32., 32.), px(90.), px(4.), room()));
    }

    #[test]
    fn it_stays_under_when_neither_side_fits_and_under_has_more_room() {
        assert!(!flips(false, bounds(10., 100., 32., 32.), px(380.), px(4.), room()));
    }

    #[test]
    fn it_goes_where_there_is_more_room_when_neither_side_fits() {
        assert!(flips(false, bounds(10., 300., 32., 32.), px(380.), px(4.), room()));
    }

    #[test]
    fn one_preferring_above_goes_under_a_trigger_at_the_top() {
        assert!(flips(true, bounds(10., 10., 32., 32.), px(90.), px(4.), room()));
        assert!(!flips(true, bounds(10., 300., 32., 32.), px(90.), px(4.), room()));
    }
}
