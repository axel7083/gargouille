//! A row of chips on two lines at most: the rest folded behind "+N more", which unfolds them and
//! folds them back.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, Entity, FocusHandle, GlobalElementId,
    InspectorElementId, LayoutId, Pixels, Point, SharedString, Style, Window, div, point, relative, size,
};

use crate::measure::{natural, natural_width};
use crate::tokens::{ControlSize, Space, Width};
use crate::{AttachmentChip, Button, ButtonVariant, ContextChip};

/// The words of a row of chips folded past two lines, translated by its owner: the count too, so
/// each language says it its own way.
#[derive(Clone)]
pub struct ChipFoldLabels {
    /// The button that shows the chips folded away, given how many: "+25 more".
    pub more: Rc<dyn Fn(usize) -> SharedString>,
    /// The button that folds them back: "Show fewer".
    pub fewer: SharedString,
}

impl std::fmt::Debug for ChipFoldLabels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChipFoldLabels")
            .field("fewer", &self.fewer)
            .finish_non_exhaustive()
    }
}

/// A chip attached to a [`Composer`](crate::Composer): a [`ContextChip`] or an
/// [`AttachmentChip`]. The composer owns its ×'s focus: when a chip goes with the focus on its ×,
/// the focus goes to the previous chip's ×, else the next one's, else the field.
pub struct ComposerChip(Chip);

enum Chip {
    Context(ContextChip),
    Attachment(AttachmentChip),
}

impl From<ContextChip> for ComposerChip {
    fn from(chip: ContextChip) -> Self {
        Self(Chip::Context(chip))
    }
}

impl From<AttachmentChip> for ComposerChip {
    fn from(chip: AttachmentChip) -> Self {
        Self(Chip::Attachment(chip))
    }
}

impl std::fmt::Debug for ComposerChip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("ComposerChip").field(self.id()).finish()
    }
}

impl ComposerChip {
    /// The chip's id.
    pub(crate) fn id(&self) -> &ElementId {
        match &self.0 {
            Chip::Context(chip) => chip.id(),
            Chip::Attachment(chip) => chip.id(),
        }
    }

    /// The chip, its × focused through `remove`.
    pub(crate) fn into_element(self, remove: FocusHandle) -> AnyElement {
        match self.0 {
            Chip::Context(chip) => chip.remove_focus(remove).into_any_element(),
            Chip::Attachment(chip) => chip.remove_focus(remove).into_any_element(),
        }
    }
}

/// The focus of the × of the chips `ids` of the row `id`, in their order, each kept while its chip
/// is: as the row was last drawn, the focus on a × whose chip is gone goes to the previous chip
/// still there, else the next one, else to `field`: a chip removed from the keyboard. A click on a
/// × doesn't focus it, so the focus stays where it was.
pub(crate) fn remove_focus(
    id: &ElementId,
    ids: &[ElementId],
    field: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
) -> Vec<FocusHandle> {
    let kept = window.use_keyed_state((id.clone(), "remove-focus"), cx, |_, _| {
        Vec::<(ElementId, FocusHandle)>::new()
    });
    let before = kept.read(cx).clone();
    let handles: Vec<FocusHandle> = ids
        .iter()
        .map(|chip| {
            before
                .iter()
                .find(|(was, _)| was == chip)
                .map_or_else(|| cx.focus_handle(), |(_, focus)| focus.clone())
        })
        .collect();
    let still = |(was, _): &(ElementId, FocusHandle)| ids.iter().position(|chip| chip == was);
    if let Some(gone) = before
        .iter()
        .position(|entry| still(entry).is_none() && entry.1.is_focused(window))
    {
        let target = before[..gone]
            .iter()
            .rev()
            .find_map(still)
            .or_else(|| before[gone + 1..].iter().find_map(still))
            .map_or_else(|| field.clone(), |index| handles[index].clone());
        window.focus(&target, cx);
    }
    kept.update(cx, |kept, _| {
        *kept = ids.iter().cloned().zip(handles.iter().cloned()).collect();
    });
    handles
}

/// How many lines the chips take at most, folded.
const LINES: usize = 2;

/// Chips one after the other, wrapping, each line as tall as its tallest chip: on [`LINES`]
/// lines at most, the last of them ending with a "+N more" button that shows them all (and then
/// "Show fewer", which folds them back). The lines are measured as they are drawn. A chip is as
/// wide as it is, up to half the row (two a line; the whole row when half of it is narrower than
/// [`Width::RowBrief`]), so a long one is cut rather than take a line alone; the one before the
/// button gives way to the room left beside it (down to [`Width::RowBrief`]), so the last line
/// is not left to the button alone. A chip folded away is not drawn: its × is not a tab stop. Its button is
/// `{id}-more`, a tab stop named by what it does ("+25 more", the count in it) and saying whether
/// the row is unfolded.
#[derive(IntoElement)]
pub(crate) struct ChipFold {
    id: ElementId,
    chips: Vec<AnyElement>,
    labels: ChipFoldLabels,
    unfolded: bool,
}

impl ChipFold {
    /// The row `id` of `chips`, its button saying `labels`.
    pub(crate) fn new(id: impl Into<ElementId>, chips: Vec<AnyElement>, labels: ChipFoldLabels) -> Self {
        Self {
            id: id.into(),
            chips,
            labels,
            unfolded: false,
        }
    }

    /// Unfolded at first: all its chips show until its button folds them.
    pub(crate) fn unfolded(mut self, unfolded: bool) -> Self {
        self.unfolded = unfolded;
        self
    }
}

/// The fold's button, `label`, saying whether the row is `unfolded`.
fn button(id: &ElementId, label: SharedString, unfolded: bool) -> Button {
    Button::new(ElementId::Name(format!("{id}-more").into()), label)
        .variant(ButtonVariant::Ghost)
        .size(ControlSize::Sm)
        .aria_expanded(unfolded)
}

impl ChipFoldLabels {
    /// The label of the fold's button with `hidden` chips folded away, or to fold them back.
    fn label(&self, hidden: usize, unfolded: bool) -> SharedString {
        if unfolded {
            self.fewer.clone()
        } else {
            (self.more)(hidden)
        }
    }
}

impl RenderOnce for ChipFold {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let expanded = window.use_keyed_state((self.id.clone(), "expanded"), cx, |_, _| self.unfolded);
        let unfolded = *expanded.read(cx);
        // Its two labels' widths, measured again when one changes: "+N more" with all of them
        // hidden, never narrower than the one drawn.
        let count = self.chips.len();
        let mut width = |part, label: SharedString, unfolded| {
            let id = self.id.clone();
            let twin = label.clone();
            natural_width(
                &self.id,
                part,
                &label,
                move |_, _| button(&(id, "natural").into(), twin, unfolded).into_any_element(),
                window,
                cx,
            )
        };
        let more = width("more-width", self.labels.label(count, false), false);
        let fewer = width("fewer-width", self.labels.label(count, true), true);
        let id = self.id.clone();
        let toggle = expanded.clone();
        let labels = self.labels;
        let build = move |hidden: usize, unfolded: bool| {
            let expanded = toggle.clone();
            // In the middle of its line's height.
            div()
                .flex()
                .items_center()
                .h_full()
                .child(
                    button(&id, labels.label(hidden, unfolded), unfolded).on_click(move |_, _, cx| {
                        expanded.update(cx, |expanded, cx| {
                            *expanded = !*expanded;
                            cx.notify();
                        });
                    }),
                )
                .into_any_element()
        };
        Layout {
            expanded,
            unfolded,
            // Each in a box as tall as its line, which it fills, as a wrapping flex row's items do,
            // and as wide as it is given.
            chips: self
                .chips
                .into_iter()
                .map(|chip| div().flex().size_full().child(chip).into_any_element())
                .collect(),
            button: Rc::new(build),
            more,
            fewer,
            measured: Rc::default(),
        }
    }
}

/// Builds the fold's button: for `hidden` chips folded, or to fold them back (`unfolded`).
type ButtonBuilder = Rc<dyn Fn(usize, bool) -> AnyElement>;

/// The chips at their natural size, the button's widths, folded and not, and its height.
#[derive(Default, Clone)]
struct Measured {
    widths: Vec<Pixels>,
    heights: Vec<Pixels>,
    gap: Pixels,
    more: Pixels,
    fewer: Pixels,
    button: Pixels,
    /// The narrowest the chip before the button gives way to.
    narrowest: Pixels,
}

/// What shows on lines of a width: each shown chip's width, and the button's, if any.
#[derive(Debug, PartialEq)]
struct Fold {
    chips: Vec<Pixels>,
    button: Option<Pixels>,
}

/// Where the chips and the button go: their places and lines, and the lines' heights.
struct Flow {
    places: Vec<Point<Pixels>>,
    line_of: Vec<usize>,
    lines: Vec<Pixels>,
}

impl Measured {
    /// Where the chips of `fold` go (the first ones, at their widths), and its button after
    /// them, on lines `width` wide.
    fn flow(&self, width: Pixels, fold: &Fold) -> Flow {
        let items = fold
            .chips
            .iter()
            .copied()
            .zip(self.heights.iter().copied())
            .chain(fold.button.map(|button| (button, self.button)));
        let mut at = Vec::with_capacity(fold.chips.len() + 1);
        let mut lines: Vec<Pixels> = Vec::new();
        let mut x = Pixels::ZERO;
        for (item, height) in items {
            if lines.is_empty() || (x > Pixels::ZERO && x + item > width) {
                x = Pixels::ZERO;
                lines.push(Pixels::ZERO);
            }
            let line = lines.len() - 1;
            lines[line] = lines[line].max(height);
            at.push((x, line));
            x += item + self.gap;
        }
        // Each line below the ones before it.
        let tops: Vec<Pixels> = lines
            .iter()
            .scan(Pixels::ZERO, |top, height| {
                let this = *top;
                *top += *height + self.gap;
                Some(this)
            })
            .collect();
        Flow {
            places: at.iter().map(|&(x, line)| point(x, tops[line])).collect(),
            line_of: at.iter().map(|&(_, line)| line).collect(),
            lines,
        }
    }

    /// What shows on lines `width` wide, `unfolded` or not.
    fn fold(&self, width: Pixels, unfolded: bool) -> Fold {
        // Half the row each at most, two a line, unless that is too narrow: then the row.
        let half = (width - self.gap) / 2.;
        let share = if half >= self.narrowest { half } else { width };
        let widths: Vec<Pixels> = self.widths.iter().map(|natural| (*natural).min(share)).collect();
        let all = Fold {
            chips: widths.clone(),
            button: None,
        };
        if self.flow(width, &all).lines.len() <= LINES {
            return all;
        }
        if unfolded {
            return Fold {
                button: Some(self.fewer),
                ..all
            };
        }
        // The most chips that leave room for the button on the last line.
        let fits = |fold: &Fold| self.flow(width, fold).lines.len() <= LINES;
        let first = |shown: usize| Fold {
            chips: widths[..shown].to_vec(),
            button: Some(self.more),
        };
        let shown = (0..widths.len()).rev().find(|&shown| fits(&first(shown))).unwrap_or(0);
        let mut fold = first(shown);
        // The next one in the room left before the button, cut to it, if that is room enough.
        let flow = self.flow(width, &fold);
        let button = flow.places.last().map_or(Pixels::ZERO, |place| place.x);
        let room = width - button - self.gap - self.more;
        if room >= self.narrowest {
            fold.chips.push(widths[shown].min(room));
            if !fits(&fold) {
                fold.chips.pop();
            }
        }
        fold
    }

    /// The height the row takes on lines `width` wide.
    fn height(&self, width: Pixels, unfolded: bool) -> Pixels {
        let lines = self.flow(width, &self.fold(width, unfolded)).lines;
        let gaps = self.gap * f32::from(u16::try_from(lines.len().saturating_sub(1)).unwrap_or(u16::MAX));
        lines.iter().fold(Pixels::ZERO, |sum, line| sum + *line) + gaps
    }
}

/// The element that lays the chips out: see [`ChipFold`].
struct Layout {
    expanded: Entity<bool>,
    unfolded: bool,
    chips: Vec<AnyElement>,
    button: ButtonBuilder,
    more: Pixels,
    fewer: Pixels,
    measured: Rc<RefCell<Measured>>,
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
        // Each chip at its natural size.
        let sizes: Vec<_> = self.chips.iter_mut().map(|chip| natural(chip, window, cx)).collect();
        let rem = window.rem_size();
        let measured = Measured {
            widths: sizes.iter().map(|size| size.width).collect(),
            heights: sizes.iter().map(|size| size.height).collect(),
            gap: Space::Xs.rems().to_pixels(rem),
            more: self.more,
            fewer: self.fewer,
            button: ControlSize::Sm.height().to_pixels(rem),
            narrowest: Width::RowBrief.rems().to_pixels(rem),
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
        let fold = measured.fold(width, self.unfolded);
        if fold.button.is_none() && self.unfolded {
            // All of them fit: the next time they don't, they fold.
            self.expanded.update(cx, |expanded, _| *expanded = false);
        }
        let flow = measured.flow(width, &fold);
        let shown = fold.chips.len();
        let mut drawn: Vec<AnyElement> = std::mem::take(&mut self.chips).into_iter().take(shown).collect();
        if fold.button.is_some() {
            drawn.push((self.button)(measured.widths.len() - shown, self.unfolded));
        }
        let widths = fold.chips.iter().copied().chain(fold.button);
        for (((element, place), width), line) in drawn
            .iter_mut()
            .zip(flow.places.iter().copied())
            .zip(widths)
            .zip(flow.line_of.iter().map(|&line| flow.lines[line]))
        {
            element.layout_as_root(
                size(AvailableSpace::Definite(width), AvailableSpace::Definite(line)),
                window,
                cx,
            );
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

    fn px(width: f32) -> Pixels {
        Pixels::from(width)
    }

    fn measured(widths: &[f32]) -> Measured {
        Measured {
            widths: widths.iter().copied().map(px).collect(),
            heights: vec![px(20.); widths.len()],
            gap: px(4.),
            more: px(60.),
            fewer: px(80.),
            button: px(20.),
            narrowest: px(50.),
        }
    }

    #[test]
    fn chips_that_fit_on_two_lines_are_not_folded() {
        let row = measured(&[100., 100., 100.]);
        let fold = row.fold(px(210.), false);
        assert_eq!((fold.chips.len(), fold.button), (3, None));
        assert_eq!(row.height(px(210.), false), px(44.));
    }

    #[test]
    fn the_button_ends_the_second_line() {
        // Two chips a line: four on two lines, but the button takes the fourth's place, the
        // fourth cut to the room left beside it.
        let row = measured(&[100.; 10]);
        let fold = row.fold(px(210.), false);
        assert_eq!(fold.chips, [px(100.), px(100.), px(100.)]);
        assert_eq!(fold.button, Some(px(60.)));
        assert_eq!(row.flow(px(210.), &fold).lines.len(), 2);
        let row = measured(&[100.; 10]);
        let fold = row.fold(px(250.), false);
        assert_eq!(
            fold.chips,
            [px(100.), px(100.), px(100.), px(82.)],
            "the fourth cut to 250 - 104 - 4 - 60"
        );
    }

    #[test]
    fn unfolded_all_show_then_the_button() {
        let row = measured(&[100.; 10]);
        let fold = row.fold(px(210.), true);
        assert_eq!((fold.chips.len(), fold.button), (10, Some(px(80.))));
        assert_eq!(row.flow(px(210.), &fold).lines.len(), 6);
    }

    #[test]
    fn the_button_is_not_alone_on_its_line() {
        // A wide chip alone on the first line; the second one, too wide beside the button, is
        // cut to the room left.
        let mut row = measured(&[500., 300., 100.]);
        row.narrowest = px(120.);
        let fold = row.fold(px(210.), false);
        assert_eq!(fold.chips, [px(210.), px(146.)], "half the row is too narrow: the row");
        assert_eq!(row.flow(px(210.), &fold).places[2], point(px(150.), px(24.)));
    }

    #[test]
    fn a_long_chip_takes_half_the_row() {
        let row = measured(&[300., 300., 300., 300., 300.]);
        let fold = row.fold(px(404.), false);
        assert_eq!(
            fold.chips[..3],
            [px(200.), px(200.), px(200.)],
            "two a line, cut to half"
        );
        assert_eq!(fold.button, Some(px(60.)));
    }

    #[test]
    fn each_line_is_as_tall_as_its_tallest_chip() {
        let mut row = measured(&[100., 100., 100.]);
        row.heights = vec![px(60.), px(20.), px(20.)];
        let flow = row.flow(px(210.), &row.fold(px(210.), false));
        assert_eq!(flow.lines, [px(60.), px(20.)]);
        assert_eq!(flow.places[2], point(px(0.), px(64.)));
        assert_eq!(row.height(px(210.), false), px(84.));
    }
}
