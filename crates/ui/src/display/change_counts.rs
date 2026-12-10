use gpui_kit::component::{ActiveTheme as _, StyledExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Role, SharedString, StyleRefinement, TestSupportExt as _, Window, div};

use crate::Label;
use crate::tokens::{Space, Typography, TypographyExt as _};

/// How much a change touches, counted: "+145 −26", lines added in the success colour and lines
/// removed in the danger colour, then what its owner adds ("in 5 files"). A count of zero is left
/// out; with none at all, it reads "0".
///
/// Where a change is one line of facts (an item's Details); [`DiffStat`](crate::DiffStat) is a
/// file's.
///
/// ```ignore
/// ChangeCounts::new("changes", 145, 26)
///     .label(text("item.changes_label"))  // "145 additions, 26 deletions, in 5 files"
///     .files(text("item.changes_files"))  // "in 5 files"
/// ```
#[derive(Debug, IntoElement)]
pub struct ChangeCounts {
    id: ElementId,
    added: u64,
    removed: u64,
    label: Option<SharedString>,
    files: Option<SharedString>,
    step: Typography,
    style: StyleRefinement,
}

impl ChangeCounts {
    /// `added` lines added and `removed` removed.
    pub fn new(id: impl Into<ElementId>, added: u64, removed: u64) -> Self {
        Self {
            id: id.into(),
            added,
            removed,
            label: None,
            files: None,
            step: Typography::Md,
            style: StyleRefinement::default(),
        }
    }

    /// What it is called, translated by its owner: "145 additions, 26 deletions, in 5 files".
    /// Without one, it is called what it shows.
    #[must_use]
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Where the lines are, after the counts in the muted colour, translated by its owner:
    /// "in 5 files".
    #[must_use]
    pub fn files(mut self, files: impl Into<SharedString>) -> Self {
        self.files = Some(files.into());
        self
    }

    /// Its step of the type scale: the body's unless given.
    #[must_use]
    pub fn typography(mut self, step: Typography) -> Self {
        self.step = step;
        self
    }

    /// The counts as shown: "+145 −26", "+3", "−8" or "0".
    fn shown(&self) -> String {
        let mut parts = Vec::new();
        if self.added > 0 {
            parts.push(format!("+{}", self.added));
        }
        if self.removed > 0 {
            parts.push(format!("−{}", self.removed));
        }
        if parts.is_empty() {
            parts.push("0".to_owned());
        }
        if let Some(files) = &self.files {
            parts.push(files.to_string());
        }
        parts.join(" ")
    }
}

impl Styled for ChangeCounts {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ChangeCounts {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let (success, danger) = (theme.success, theme.danger);
        let label = self.label.clone().unwrap_or_else(|| self.shown().into());
        let count = |part: &str, text: String| {
            Label::new(text)
                .id((self.id.clone(), SharedString::from(part.to_owned())))
                .typography(self.step)
        };
        div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Group)
            .aria_label(label)
            .flex()
            .items_baseline()
            .gap(Space::Xs)
            .when(self.added > 0, |row| {
                row.child(count("added", format!("+{}", self.added)).text_color(success))
            })
            .when(self.removed > 0, |row| {
                row.child(count("removed", format!("−{}", self.removed)).text_color(danger))
            })
            .when(self.added == 0 && self.removed == 0, |row| {
                row.child(count("none", "0".to_owned()).muted(true))
            })
            .when_some(self.files.clone(), |row, files| {
                row.child(count("files", files.to_string()).muted(true))
            })
            .refine_style(&self.style)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_count_of_zero_is_left_out() {
        assert_eq!(ChangeCounts::new("c", 145, 26).shown(), "+145 −26");
        assert_eq!(ChangeCounts::new("c", 3, 0).shown(), "+3");
        assert_eq!(ChangeCounts::new("c", 0, 8).shown(), "−8");
        assert_eq!(ChangeCounts::new("c", 0, 0).shown(), "0");
        assert_eq!(
            ChangeCounts::new("c", 145, 26).files("in 5 files").shown(),
            "+145 −26 in 5 files"
        );
    }
}
