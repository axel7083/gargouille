//! Where a popup opened from a trigger goes: on the side its owner prefers when it fits there,
//! on the other side when it fits only there or has more room there, no taller than the room on
//! the side it goes (#802).
//!
//! gpui-kit places a popup by one of its corners at its trigger's, then shifts it into the window:
//! that keeps it inside, along the trigger's edge (shadcn-svelte's `avoidCollisions` shift), but a
//! popup too tall for the room under its trigger is pushed up over it. gpui-base has the rule
//! (`Positioner::side`: flip, then shift), but gpui-kit's popup host can't be given it
//! ([#841](https://github.com/gargouille-dev/gargouille/issues/841), which removes this module). So
//! the corner is chosen here before gpui-kit lays the popup out: the popup is measured as it
//! opens, and its side kept while it is open, so it doesn't jump as it grows or shrinks.
//!
//! What gpui-kit keeps clear around a popup is mirrored here ([`KIT_WINDOW_MARGIN`],
//! [`kit_gap`]): its values, not design tokens.

use gpui_kit::component::Selectable;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Decorations, ElementId, Entity, Interactivity, Pixels, StyleRefinement,
    Window, canvas, div, point, size,
};

/// gpui-base's `WINDOW_MARGIN`: what its popup host keeps between a popup and the window's edge.
#[expect(clippy::disallowed_methods, reason = "gpui-base's own value, mirrored (#841)")]
const KIT_WINDOW_MARGIN: Pixels = gpui_kit::px(8.);

/// gpui-component's popover offset: the gap it leaves between a popup and its trigger, a quarter
/// of the rem.
fn kit_gap(window: &Window) -> Pixels {
    window.rem_size() * 0.25
}

/// What a popup opened from a trigger knows of where it opens.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(crate) struct Opening {
    /// Its trigger's bounds in the window, as last drawn.
    trigger: Option<Bounds<Pixels>>,
    /// Where it is in its life.
    stage: Stage,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
enum Stage {
    /// Closed: its owner's side.
    #[default]
    Closed,
    /// Opening: measured on its next draw, its side chosen then.
    Opening,
    /// Open where it was placed as it opened.
    Open(Placed),
}

/// Where a popup was placed as it opened.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(crate) struct Placed {
    /// On the side opposite its owner's.
    pub(crate) flipped: bool,
    /// The height it has on that side, the gap to its trigger and the window's margin left out:
    /// it is no taller, and scrolls. `None` until its trigger is drawn.
    pub(crate) room: Option<Pixels>,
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

/// Where the popup goes: when it is opening and its trigger was drawn, measured by `measure` (its
/// size at its natural width, or within `width`) and placed; kept while it is open. `above`: its
/// owner prefers it over its trigger.
pub(crate) fn placed(
    opening: &Entity<Opening>,
    above: bool,
    room: Bounds<Pixels>,
    measure: impl FnOnce(&mut Window, &mut App) -> AnyElement,
    width: Option<Pixels>,
    window: &mut Window,
    cx: &mut App,
) -> Placed {
    let Opening { trigger, stage } = *opening.read(cx);
    match (stage, trigger) {
        (Stage::Open(placed), _) => placed,
        (Stage::Opening, Some(trigger)) => {
            let space = size(
                width.map_or(AvailableSpace::MaxContent, AvailableSpace::Definite),
                AvailableSpace::MaxContent,
            );
            let height = measure(window, cx).layout_as_root(space, window, cx).height;
            let gap = kit_gap(window);
            let flipped = flips(above, trigger, height, gap, room);
            let (below, over) = sides(trigger, gap, room);
            let placed = Placed {
                flipped,
                room: Some(if flipped == above { below } else { over }),
            };
            opening.update(cx, |opening, _| opening.stage = Stage::Open(placed));
            placed
        }
        _ => Placed::default(),
    }
}

/// The room a popup may take in `window`: the window, less what gpui-kit keeps clear at its edges
/// (its frame where the app draws it, and its margin).
pub(crate) fn room(window: &Window) -> Bounds<Pixels> {
    let viewport = window.viewport_size();
    let inset = window.client_inset().unwrap_or_default();
    let margin = KIT_WINDOW_MARGIN;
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

/// The height a popup has under its `trigger` and over it in `room`, `gap` from it.
fn sides(trigger: Bounds<Pixels>, gap: Pixels, room: Bounds<Pixels>) -> (Pixels, Pixels) {
    (
        (room.bottom() - trigger.bottom() - gap).max(Pixels::ZERO),
        (trigger.top() - room.top() - gap).max(Pixels::ZERO),
    )
}

/// The height a popup has on the larger side of a trigger drawn at `trigger` in `window`: what a
/// popup's content keeps to when it can't know its side yet.
pub(crate) fn larger_side(trigger: Option<Bounds<Pixels>>, window: &Window) -> Pixels {
    let room = room(window);
    trigger.map_or(room.size.height, |trigger| {
        let (below, over) = sides(trigger, kit_gap(window), room);
        below.max(over)
    })
}

/// Whether a popup `height` tall, preferring to open `above` its `trigger` (or under it), goes on
/// the other side in `room`: when it doesn't fit on its own side, and fits on the other or has
/// more room there. gpui-base's `resolve_placement`, for the two sides of a trigger.
pub(crate) fn flips(above: bool, trigger: Bounds<Pixels>, height: Pixels, gap: Pixels, room: Bounds<Pixels>) -> bool {
    let (below, over) = sides(trigger, gap, room);
    let (own, other) = if above { (over, below) } else { (below, over) };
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
