//! A row of chips on two lines at most: the rest folded behind "+N more", which unfolds them and
//! folds them back.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId, Pixels,
    Point, SharedString, Size, Style, Window, div, point, relative, size,
};

use crate::tokens::{ControlSize, Space};
use crate::{Button, ButtonVariant};

/// How many lines the chips take at most, folded.
const LINES: usize = 2;

/// Chips one after the other, wrapping: on [`LINES`] lines at most, the last of them ending with
/// a "+N more" button that shows them all (and then "Show fewer", which folds them back). The
/// lines are measured as they are drawn: a chip is never cut by the fold, and the button never
/// goes to a line of its own. Its button is `{id}-more`, a tab stop named by what it does
/// ("+25 more", the count in it).
#[derive(IntoElement)]
pub(crate) struct ChipFold {
    id: ElementId,
    chips: Vec<AnyElement>,
    unfolded: bool,
}

impl ChipFold {
    /// The row `id` of `chips`.
    pub(crate) fn new(id: impl Into<ElementId>, chips: Vec<AnyElement>) -> Self {
        Self {
            id: id.into(),
            chips,
            unfolded: false,
        }
    }

    /// Unfolded at first: all its chips show until its button folds them.
    pub(crate) fn unfolded(mut self, unfolded: bool) -> Self {
        self.unfolded = unfolded;
        self
    }
}

impl RenderOnce for ChipFold {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let expanded = window.use_keyed_state((self.id.clone(), "expanded"), cx, |_, _| self.unfolded);
        let unfolded = *expanded.read(cx);
        let id = self.id.clone();
        // The button for `hidden` chips folded, or to fold them back once they all show.
        let button = move |hidden: usize, unfolded: bool| {
            let label: SharedString = if unfolded {
                "Show fewer".into()
            } else {
                format!("+{hidden} more").into()
            };
            let expanded = expanded.clone();
            // In the middle of its line's height.
            div()
                .flex()
                .items_center()
                .h_full()
                .child(
                    Button::new(ElementId::Name(format!("{id}-more").into()), label)
                        .variant(ButtonVariant::Ghost)
                        .size(ControlSize::Sm)
                        .on_click(move |_, _, cx| {
                            expanded.update(cx, |expanded, cx| {
                                *expanded = !*expanded;
                                cx.notify();
                            });
                        }),
                )
                .into_any_element()
        };
        Layout {
            unfolded,
            // Each in a box as tall as its line, which it fills, as a wrapping flex row's items do,
            // and as wide as it is or the row, whichever is narrower.
            chips: self
                .chips
                .into_iter()
                .map(|chip| div().flex().size_full().child(chip).into_any_element())
                .collect(),
            button: Rc::new(button),
            measured: Rc::default(),
        }
    }
}

/// Builds the fold's button: for `hidden` chips folded, or to fold them back (`unfolded`).
type ButtonBuilder = Rc<dyn Fn(usize, bool) -> AnyElement>;

/// The chips' widths and height at their natural size, and the button's width, folded and not.
#[derive(Default, Clone)]
struct Measured {
    widths: Vec<Pixels>,
    height: Pixels,
    gap: Pixels,
    more: Pixels,
    fewer: Pixels,
}

impl Measured {
    /// Where the chips (the first `shown` of them) and the button (`button`, its width) go on
    /// lines `width` wide: their places, and the lines they take.
    fn flow(&self, width: Pixels, shown: usize, button: Option<Pixels>) -> (Vec<Point<Pixels>>, usize) {
        let mut places = Vec::with_capacity(shown + 1);
        let (mut x, mut line) = (Pixels::ZERO, 0);
        for item in self.widths[..shown].iter().copied().chain(button) {
            let item = item.min(width);
            if x > Pixels::ZERO && x + item > width {
                x = Pixels::ZERO;
                line += 1;
            }
            places.push(point(x, (self.height + self.gap) * lines_f32(line)));
            x += item + self.gap;
        }
        let lines = if places.is_empty() { 0 } else { line + 1 };
        (places, lines)
    }

    /// How many chips show on lines `width` wide, `unfolded` or not, and the button after them
    /// (its width), if they don't all fit on [`LINES`] lines.
    fn fold(&self, width: Pixels, unfolded: bool) -> (usize, Option<Pixels>) {
        let count = self.widths.len();
        if self.flow(width, count, None).1 <= LINES {
            return (count, None);
        }
        if unfolded {
            return (count, Some(self.fewer));
        }
        // The most chips that leave room for the button on the last line.
        let shown = (0..count)
            .rev()
            .find(|&shown| self.flow(width, shown, Some(self.more)).1 <= LINES)
            .unwrap_or(0);
        (shown, Some(self.more))
    }

    /// The height the row takes on lines `width` wide.
    fn height(&self, width: Pixels, unfolded: bool) -> Pixels {
        let (shown, button) = self.fold(width, unfolded);
        let lines = self.flow(width, shown, button).1;
        if lines == 0 {
            return Pixels::ZERO;
        }
        self.height * lines_f32(lines) + self.gap * lines_f32(lines - 1)
    }
}

/// `lines`, to multiply a line's height by: a row has a few lines, never past `u16`.
fn lines_f32(lines: usize) -> f32 {
    f32::from(u16::try_from(lines).unwrap_or(u16::MAX))
}

/// The element that lays the chips out: see [`ChipFold`].
struct Layout {
    unfolded: bool,
    chips: Vec<AnyElement>,
    button: ButtonBuilder,
    measured: Rc<RefCell<Measured>>,
}

/// The size an element takes at its natural size, on one line.
fn natural(element: &mut AnyElement, window: &mut Window, cx: &mut App) -> Size<Pixels> {
    element.layout_as_root(size(AvailableSpace::MaxContent, AvailableSpace::MaxContent), window, cx)
}

impl Element for Layout {
    type RequestLayoutState = ();
    type PrepaintState = Vec<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        // Each chip at its natural size, and the button's two labels at their widest.
        let sizes: Vec<Size<Pixels>> = self.chips.iter_mut().map(|chip| natural(chip, window, cx)).collect();
        let count = self.chips.len();
        let more = natural(&mut (self.button)(count, false), window, cx).width;
        let fewer = natural(&mut (self.button)(count, true), window, cx).width;
        let measured = Measured {
            widths: sizes.iter().map(|size| size.width).collect(),
            height: sizes.iter().map(|size| size.height).fold(Pixels::ZERO, Pixels::max),
            gap: Space::Xs.rems().to_pixels(window.rem_size()),
            more,
            fewer,
        };
        *self.measured.borrow_mut() = measured.clone();
        let unfolded = self.unfolded;
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let layout_id = window.request_measured_layout(style, move |known, available, _, _| {
            let width = known.width.unwrap_or(match available.width {
                AvailableSpace::Definite(width) => width,
                // Unbounded: all of them on one line.
                AvailableSpace::MinContent | AvailableSpace::MaxContent => measured
                    .widths
                    .iter()
                    .fold(Pixels::ZERO, |sum, width| sum + *width + measured.gap),
            });
            size(width, measured.height(width, unfolded))
        });
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let measured = self.measured.borrow().clone();
        let width = bounds.size.width;
        let (shown, button) = measured.fold(width, self.unfolded);
        let (places, _) = measured.flow(width, shown, button);
        let mut drawn: Vec<AnyElement> = std::mem::take(&mut self.chips).into_iter().take(shown).collect();
        if button.is_some() {
            drawn.push((self.button)(measured.widths.len() - shown, self.unfolded));
        }
        let line = AvailableSpace::Definite(measured.height);
        let widths = measured.widths[..shown].iter().copied().chain(button);
        for ((element, place), natural) in drawn.iter_mut().zip(places).zip(widths) {
            element.layout_as_root(size(AvailableSpace::Definite(natural.min(width)), line), window, cx);
            element.prepaint_at(bounds.origin + place, window, cx);
        }
        drawn
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        drawn: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        for element in drawn {
            element.paint(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measured(widths: &[f32]) -> Measured {
        Measured {
            widths: widths.iter().copied().map(Pixels::from).collect(),
            height: Pixels::from(20.),
            gap: Pixels::from(4.),
            more: Pixels::from(60.),
            fewer: Pixels::from(80.),
        }
    }

    #[test]
    fn chips_that_fit_on_two_lines_are_not_folded() {
        let row = measured(&[100., 100., 100.]);
        assert_eq!(row.fold(Pixels::from(210.), false), (3, None));
        assert_eq!(row.height(Pixels::from(210.), false), Pixels::from(44.));
    }

    #[test]
    fn the_button_ends_the_second_line() {
        // Two chips a line: four on two lines, but the button takes the fourth's place.
        let row = measured(&[100.; 10]);
        let (shown, button) = row.fold(Pixels::from(210.), false);
        assert_eq!((shown, button), (3, Some(Pixels::from(60.))));
        assert_eq!(row.flow(Pixels::from(210.), shown, button).1, 2);
    }

    #[test]
    fn unfolded_all_show_then_the_button() {
        let row = measured(&[100.; 10]);
        assert_eq!(row.fold(Pixels::from(210.), true), (10, Some(Pixels::from(80.))));
        assert_eq!(row.flow(Pixels::from(210.), 10, Some(Pixels::from(80.))).1, 6);
    }

    #[test]
    fn a_chip_wider_than_the_row_takes_a_line() {
        let row = measured(&[500., 100., 100., 100.]);
        let (shown, _) = row.fold(Pixels::from(210.), false);
        assert_eq!(
            shown, 2,
            "the wide chip alone on the first line, one more and the button on the second"
        );
    }
}
