//! How large an image is drawn in its room, and where: the arithmetic of the preview's zoom.

use gpui_kit::{Pixels, Point, Size, point};

/// The largest an image is drawn: eight times its size.
pub(super) const MAX: f32 = 8.;

/// The scales the zoom buttons stop at.
const STOPS: [f32; 15] = [
    0.1, 0.25, 0.33, 0.5, 0.67, 0.75, 1., 1.25, 1.5, 2., 2.5, 3., 4., 6., MAX,
];

/// Two scales closer than this are the same.
const SAME: f32 = 0.001;

/// How large the image is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Zoom {
    /// As large as its room, never past its own size: it follows the room.
    Fit,
    /// So many times its size, larger than fitted.
    Scale(f32),
}

/// An image in its room: its zoom, and how far its centre is from the room's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Placed {
    pub(super) zoom: Zoom,
    pub(super) offset: Point<Pixels>,
}

impl Default for Placed {
    fn default() -> Self {
        Self {
            zoom: Zoom::Fit,
            offset: Point::default(),
        }
    }
}

/// The sizes a placement is worked out from, in the window's pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Sizes {
    /// The image at 100%.
    pub(super) natural: Size<Pixels>,
    /// The room it has.
    pub(super) room: Size<Pixels>,
}

impl Sizes {
    /// The scale at which the image fits its room, at most 1: a small one is never blurred.
    pub(super) fn fit(self) -> f32 {
        let ratio = |room: Pixels, natural: Pixels| f32::from(room.max(Pixels::ZERO)) / f32::from(natural).max(1.);
        ratio(self.room.width, self.natural.width)
            .min(ratio(self.room.height, self.natural.height))
            .min(1.)
    }

    /// Whether an image drawn at `scale` is no larger than fitted.
    fn fits(self, scale: f32) -> bool {
        scale <= self.fit() + SAME
    }

    /// The scale `zoom` draws at.
    pub(super) fn scale(self, zoom: Zoom) -> f32 {
        match zoom {
            Zoom::Fit => self.fit(),
            Zoom::Scale(scale) => scale.max(self.fit()),
        }
    }

    /// How large the image is drawn with `zoom`.
    pub(super) fn drawn(self, zoom: Zoom) -> Size<Pixels> {
        let scale = self.scale(zoom);
        self.natural.map(|side| side * scale)
    }

    /// `placed` with its offset kept where the image covers its room: along a side it fits in, it
    /// is centred; along another, its edge goes no further than the room's. Once the room has
    /// grown to fit it, it is [`Zoom::Fit`] again.
    pub(super) fn kept(self, placed: Placed) -> Placed {
        if matches!(placed.zoom, Zoom::Scale(scale) if self.fits(scale)) {
            return Placed::default();
        }
        let drawn = self.drawn(placed.zoom);
        let along = |offset: Pixels, drawn: Pixels, room: Pixels| {
            let reach = ((drawn - room) / 2.).max(Pixels::ZERO);
            offset.max(-reach).min(reach)
        };
        Placed {
            zoom: placed.zoom,
            offset: point(
                along(placed.offset.x, drawn.width, self.room.width),
                along(placed.offset.y, drawn.height, self.room.height),
            ),
        }
    }

    /// `placed` drawn at `scale`, what is `at` (from the room's centre) staying there. Fitted or
    /// smaller, it is [`Zoom::Fit`] again, as it stays in no room at all.
    pub(super) fn zoomed(self, placed: Placed, scale: f32, at: Point<Pixels>) -> Placed {
        let before = self.scale(placed.zoom);
        let after = scale.clamp(self.fit(), MAX);
        if self.fits(after) || before <= 0. {
            return Placed::default();
        }
        let grown = after / before;
        self.kept(Placed {
            zoom: Zoom::Scale(after),
            offset: point(
                at.x - (at.x - placed.offset.x) * grown,
                at.y - (at.y - placed.offset.y) * grown,
            ),
        })
    }

    /// `placed` moved by `by`.
    pub(super) fn moved(self, placed: Placed, by: Point<Pixels>) -> Placed {
        self.kept(Placed {
            zoom: placed.zoom,
            offset: placed.offset + by,
        })
    }

    /// The stop above `zoom`, or `None` at the largest.
    pub(super) fn larger(self, zoom: Zoom) -> Option<f32> {
        let scale = self.scale(zoom);
        STOPS.into_iter().find(|stop| *stop > scale + SAME)
    }

    /// The stop under `zoom`, no smaller than fitted, or `None` when it is fitted.
    pub(super) fn smaller(self, zoom: Zoom) -> Option<f32> {
        let (scale, fit) = (self.scale(zoom), self.fit());
        (scale > fit + SAME).then(|| {
            STOPS
                .into_iter()
                .rev()
                .find(|stop| *stop < scale - SAME)
                .unwrap_or(fit)
                .max(fit)
        })
    }

    /// Whether `zoom` draws the image at its own size.
    pub(super) fn is_actual(self, zoom: Zoom) -> bool {
        (self.scale(zoom) - 1.).abs() < SAME
    }
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "a test's sizes, not the interface's")]
mod tests {
    use gpui_kit::{px, size};

    use super::*;

    /// A 1280 × 800 image in a room of `width` × `height`.
    fn shot(width: f32, height: f32) -> Sizes {
        Sizes {
            natural: size(px(1280.), px(800.)),
            room: size(px(width), px(height)),
        }
    }

    fn at(x: f32, y: f32) -> Point<Pixels> {
        point(px(x), px(y))
    }

    #[test]
    fn an_image_fits_its_room_and_is_never_enlarged_to() {
        assert!((shot(640., 600.).fit() - 0.5).abs() < SAME, "its width");
        assert!((shot(2000., 200.).fit() - 0.25).abs() < SAME, "its height");
        assert!((shot(4000., 4000.).fit() - 1.).abs() < SAME, "never past its size");
    }

    #[test]
    fn zooming_keeps_what_is_under_the_pointer_there() {
        let sizes = shot(640., 400.);
        let pointer = at(100., -50.);
        let placed = sizes.zoomed(Placed::default(), 1., pointer);
        assert_eq!(placed.zoom, Zoom::Scale(1.));
        // From 50% to 100%, what was 100 px from the centre is 200 px from the image's own.
        assert_eq!(placed.offset, at(-100., 50.));
        assert_eq!(sizes.zoomed(placed, 0.2, pointer), Placed::default(), "fitted again");
    }

    #[test]
    fn an_image_stays_over_its_room() {
        let sizes = shot(640., 400.);
        let zoomed = sizes.zoomed(Placed::default(), 1., Point::default());
        assert_eq!(sizes.moved(zoomed, at(9000., -9000.)).offset, at(320., -200.));
        assert_eq!(
            sizes.moved(Placed::default(), at(50., 50.)),
            Placed::default(),
            "a fitted one doesn't move"
        );
        // Wider than its room but not taller: it moves along its width only.
        let wide = shot(640., 2000.);
        let zoomed = wide.zoomed(Placed::default(), 1., Point::default());
        assert_eq!(wide.moved(zoomed, at(-10., -10.)).offset, at(-10., 0.));
    }

    #[test]
    fn the_buttons_go_through_the_stops_down_to_fitted() {
        let sizes = shot(768., 480.);
        assert_eq!(sizes.smaller(Zoom::Fit), None);
        assert_eq!(sizes.larger(Zoom::Fit), Some(0.67));
        assert_eq!(sizes.smaller(Zoom::Scale(1.)), Some(0.75));
        assert_eq!(sizes.smaller(Zoom::Scale(0.67)), Some(sizes.fit()), "never under it");
        assert_eq!(sizes.larger(Zoom::Scale(MAX)), None);
    }

    #[test]
    fn an_image_its_grown_room_fits_is_fitted_again() {
        let zoomed = shot(640., 400.).zoomed(Placed::default(), 0.75, at(50., 0.));
        assert_eq!(zoomed.zoom, Zoom::Scale(0.75));
        assert_eq!(shot(800., 500.).kept(zoomed).zoom, Zoom::Scale(0.75), "still larger");
        assert_eq!(shot(1280., 800.).kept(zoomed), Placed::default());
        assert_eq!(shot(960., 600.).kept(zoomed), Placed::default(), "exactly as large");
    }

    #[test]
    fn an_image_with_no_room_stays_fitted() {
        for sizes in [shot(0., 0.), shot(640., 0.)] {
            let placed = sizes.zoomed(Placed::default(), 1., Point::default());
            assert_eq!(placed, Placed::default(), "no offset that is no number");
        }
    }
}
