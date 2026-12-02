//! Every component state, rendered at a fixed size: the gallery shows them, and the visual tests
//! will compare them with reviewed images.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Rems, Size, Window, rems, size};

use crate::{Card, MetaLabel};

/// One state of one component.
#[derive(Debug, Clone, Copy)]
pub struct Story {
    /// Unique, kebab-case: it names the story's image in the visual tests.
    pub name: &'static str,
    /// The area the story is drawn in, padding included (`p_2` on each side).
    pub size: Size<Rems>,
    /// Draws the story.
    pub render: fn(&mut Window, &mut App) -> AnyElement,
}

/// All stories, in the order the gallery shows them.
#[must_use]
pub fn stories() -> Vec<Story> {
    vec![
        Story {
            name: "meta-label",
            size: size(rems(18.), rems(2.5)),
            render: |_, _| MetaLabel::new("Opened 3 days ago by acme-bot").into_any_element(),
        },
        Story {
            name: "card",
            size: size(rems(21.), rems(7.)),
            render: |_, _| {
                Card::new("card")
                    .label("Brief")
                    .child("The fix is merged upstream; the backport is not started.")
                    .into_any_element()
            },
        },
        Story {
            name: "card-with-meta-label",
            size: size(rems(21.), rems(9.)),
            render: |_, _| {
                Card::new("card-with-meta-label")
                    .label("Brief")
                    .child("The fix is merged upstream; the backport is not started.")
                    .child(MetaLabel::new("Written by the agent · 2 minutes ago"))
                    .into_any_element()
            },
        },
    ]
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn names_are_unique_and_kebab_case() {
        let stories = stories();
        let names: HashSet<_> = stories.iter().map(|story| story.name).collect();
        assert_eq!(names.len(), stories.len(), "a story name is used twice");
        for name in names {
            assert!(
                name.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                "{name} is not kebab-case"
            );
        }
    }
}
