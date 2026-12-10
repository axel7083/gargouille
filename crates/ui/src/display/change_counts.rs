use gpui_kit::component::{ActiveTheme as _, StyledExt as _};
use gpui_kit::prelude::*;
use std::rc::Rc;

use gpui_kit::{App, ClickEvent, ElementId, Role, SharedString, StyleRefinement, TestSupportExt as _, Window, div};

use crate::{Label, TextLink};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A part of [`ChangeCounts`]: its id, its text, and how it is coloured.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    Added(String),
    Removed(String),
    None,
}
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
#[derive(IntoElement)]
pub struct ChangeCounts {
    id: ElementId,
    added: u64,
    removed: u64,
    label: Option<SharedString>,
    files: Option<SharedString>,
    on_files: Option<ClickHandler>,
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
            on_files: None,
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

    /// Makes [`files`](Self::files) a link inside it, `{id}-files`, and what it does (open the
    /// change's files). Without `files`, nothing.
    #[must_use]
    pub fn on_files(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_files = Some(Rc::new(handler));
        self
    }

    /// Its step of the type scale: the body's unless given.
    #[must_use]
    pub fn typography(mut self, step: Typography) -> Self {
        self.step = step;
        self
    }

    /// The counts drawn, in order: each one not zero, or none at all.
    fn parts(&self) -> Vec<Part> {
        let mut parts = Vec::new();
        if self.added > 0 {
            parts.push(Part::Added(format!("+{}", self.added)));
        }
        if self.removed > 0 {
            parts.push(Part::Removed(format!("−{}", self.removed)));
        }
        if parts.is_empty() {
            parts.push(Part::None);
        }
        parts
    }

    /// What it shows, read as one: "+145 −26 in 5 files".
    fn shown(&self) -> String {
        let mut words: Vec<String> = self
            .parts()
            .into_iter()
            .map(|part| match part {
                Part::Added(text) | Part::Removed(text) => text,
                Part::None => "0".to_owned(),
            })
            .collect();
        words.extend(self.files.as_ref().map(ToString::to_string));
        words.join(" ")
    }
}

impl std::fmt::Debug for ChangeCounts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChangeCounts")
            .field("id", &self.id)
            .field("added", &self.added)
            .field("removed", &self.removed)
            .finish_non_exhaustive()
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
        let id = self.id.clone();
        let step = self.step;
        let count = |part: &'static str, text: String| Label::new(text).id((id.clone(), part)).typography(step);
        let parts = self.parts().into_iter().map(|part| match part {
            Part::Added(text) => count("added", text).text_color(success),
            Part::Removed(text) => count("removed", text).text_color(danger),
            Part::None => count("none", "0".to_owned()).muted(true),
        });
        let files = self.files.clone().map(|files| match self.on_files.clone() {
            Some(handler) => TextLink::new(ElementId::Name(format!("{}-files", self.id).into()), files)
                .on_click(move |event, window, cx| handler(event, window, cx))
                .into_any_element(),
            None => count("files", files.to_string()).muted(true).into_any_element(),
        });
        div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Group)
            .aria_label(label)
            .flex()
            .items_baseline()
            .gap(Space::Xs)
            .children(parts)
            .children(files)
            .refine_style(&self.style)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parts_drawn_leave_a_zero_out() {
        assert_eq!(ChangeCounts::new("c", 3, 0).parts(), [Part::Added("+3".into())]);
        assert_eq!(ChangeCounts::new("c", 0, 8).parts(), [Part::Removed("−8".into())]);
        assert_eq!(ChangeCounts::new("c", 0, 0).parts(), [Part::None]);
    }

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
