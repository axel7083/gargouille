//! Where a text too long for its place is cut.

use gpui_kit::prelude::*;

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

#[cfg(test)]
mod tests {
    use super::Cut;

    #[test]
    fn a_text_is_cut_at_its_end_unless_told_otherwise() {
        assert_eq!(Cut::default(), Cut::End);
    }
}
