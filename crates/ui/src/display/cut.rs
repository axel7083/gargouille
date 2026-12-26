//! Where a text too long for its place is cut, and the text that gives way to the controls after
//! it on its line.

use std::ops::Range;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, SharedString, TestSupportExt as _, Window, div};

use crate::measure;
use crate::overlays::{Escape, Tip};

/// Where a text on one line, too long for its place, is cut and an ellipsis put. It gives way to
/// the room left (`min_w_0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Cut {
    /// At its end: a title, a sentence, read from its start.
    #[default]
    End,
    /// In its middle, so both its ends show: a path ("~/go/src/…/extension-bootc"), a
    /// reference ("podman-desktop/ext…dashboard#1633"), told apart by their start and end.
    Middle,
}

impl Cut {
    /// `element` on one line, cut here when it is too long.
    #[must_use]
    pub fn apply<E: Styled>(self, element: E) -> E {
        let element = element.min_w_0().overflow_hidden().whitespace_nowrap();
        match self {
            Self::End => element.text_ellipsis(),
            Self::Middle => element.text_ellipsis_middle(),
        }
    }
}

/// The text of a line that gives way to what follows it there (#883): a name, a reference, a
/// place before a time, a menu, a component's actions. Those keep their room (`flex_shrink_0`),
/// and only this text shrinks once the line is too narrow for all of it: cut where its [`Cut`]
/// says, with an ellipsis, and said whole in a tooltip (`{id}-tip`) while it is cut, under the
/// pointer and, when its owner says so, while the keyboard is on what holds it.
///
/// Its owner names what holds it with the whole text (a tooltip only shows what is already
/// said), and lays the line out: the text, the controls after it kept whole.
pub(crate) struct CutText {
    id: ElementId,
    text: SharedString,
    matches: Vec<Range<usize>>,
    cut: Cut,
    keyboard: Option<(bool, Escape)>,
    clips_inside: bool,
}

impl CutText {
    /// The text `text`, cut at its end unless set ([`CutText::cut`]); its tooltip `{id}-tip`.
    pub(crate) fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            matches: Vec::new(),
            cut: Cut::End,
            keyboard: None,
            clips_inside: false,
        }
    }

    /// What it wraps cuts its text itself, inside the box that draws its focus ring: its box
    /// then only gives way, clipping nothing, so the ring drawn outside that box shows whole.
    pub(crate) fn clips_inside(mut self) -> Self {
        self.clips_inside = true;
        self
    }

    /// Where it is cut: [`Cut::Middle`] for a reference or a path.
    pub(crate) fn cut(mut self, cut: Cut) -> Self {
        self.cut = cut;
        self
    }

    /// The parts of it drawn bold ([`Label::matches`](crate::Label::matches)), by byte range: its
    /// width depends on them.
    pub(crate) fn matches(mut self, matches: Vec<Range<usize>>) -> Self {
        self.matches = matches;
        self
    }

    /// Whether the keyboard is on what holds it (focused from the keyboard), and the [`Escape`]
    /// of what holds the keys, which hides its tooltip. Without it, the tooltip shows under the
    /// pointer only.
    pub(crate) fn keyboard(mut self, on: bool, escape: Escape) -> Self {
        self.keyboard = Some((on, escape));
        self
    }

    /// The label `build` makes, given its id: shown as `{id}`, and measured, not cut, as
    /// `({id}, "natural")` only when its text, its
    /// matches or the rem size changes. See [`CutText::wrap`].
    pub(crate) fn label<E: IntoElement>(
        self,
        build: impl Fn(ElementId) -> E,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let id = self.id.clone();
        let shown = build(id.clone());
        self.wrap(
            shown,
            |_, _| build((id, "natural").into()).into_any_element(),
            window,
            cx,
        )
    }

    /// `element`, which draws the text on one line, in a box that gives way to the room left on
    /// its line: `{id}-cut`, its tooltip `{id}-tip`. `natural` draws the same text the same way
    /// (its font, size and weight), not cut, to measure: the text is cut while the box is
    /// narrower than that.
    pub(crate) fn wrap(
        self,
        element: impl IntoElement,
        natural: impl FnOnce(&mut Window, &mut App) -> AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let Self {
            id,
            text,
            matches,
            cut,
            keyboard,
            clips_inside,
        } = self;
        let said = (text.clone(), matches);
        let whole = measure::natural_width(&id, "cut-natural", &said, natural, window, cx);
        let (on, escape) = keyboard.unwrap_or_else(|| {
            let escape = window
                .use_keyed_state((id.clone(), "cut-escape"), cx, |_, _| Escape::default())
                .read(cx)
                .clone();
            (false, escape)
        });
        // A block: what it holds takes its width, and its text, one line, the cut it inherits.
        // What clips inside keeps its focus ring, drawn outside it: this box then clips nothing.
        let line = div().id((id.clone(), "cut")).test_support();
        let line = if clips_inside { line.min_w_0() } else { cut.apply(line) };
        let line = line.child(element);
        Tip::new(id, text, escape)
            .when_narrower_than(whole)
            .keyboard(on)
            .wrap(line, window, cx)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::Cut;

    #[test]
    fn a_text_is_cut_at_its_end_unless_told_otherwise() {
        assert_eq!(Cut::default(), Cut::End);
    }
}
