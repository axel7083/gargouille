use gpui_kit::component::{Icon, IconNamed};
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Hsla, Role, SharedString, TestSupportExt as _, Window, div};

use crate::theme::{ActiveSurfaces as _, Surfaces};
use crate::tokens::{ControlSize, Space};

/// Where items come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// GitHub: notifications, pull requests, issues, projects.
    GitHub,
    /// GitLab: to-dos, merge requests, issues.
    GitLab,
    /// Jira: tickets, boards, filters.
    Jira,
}

impl Source {
    /// Its name, as it writes it (a brand, not translated).
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::GitHub => "GitHub",
            Self::GitLab => "GitLab",
            Self::Jira => "Jira",
        }
    }

    fn color(self, surfaces: &Surfaces) -> Hsla {
        match self {
            Self::GitHub => surfaces.github,
            Self::GitLab => surfaces.gitlab,
            Self::Jira => surfaces.jira,
        }
    }
}

impl IconNamed for Source {
    fn path(self) -> SharedString {
        match self {
            Self::GitHub => "icons/sources/github.svg",
            Self::GitLab => "icons/sources/gitlab.svg",
            Self::Jira => "icons/sources/jira.svg",
        }
        .into()
    }
}

/// A source's mark, in its colour: where something comes from, at a glance.
#[derive(Debug, IntoElement)]
pub struct SourceMark {
    id: ElementId,
    source: Source,
    size: ControlSize,
}

impl SourceMark {
    /// The mark of `source`, small.
    pub fn new(id: impl Into<ElementId>, source: Source) -> Self {
        Self {
            id: id.into(),
            source,
            size: ControlSize::Sm,
        }
    }

    /// Its size: `Sm` beside text, `Md` and `Lg` as a heading's.
    #[must_use]
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }
}

impl RenderOnce for SourceMark {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = self.source.color(&cx.surfaces());
        let side = match self.size {
            ControlSize::Sm => Space::Md,
            ControlSize::Md => Space::Lg,
            ControlSize::Lg => Space::Xl,
        };
        div()
            .id(self.id)
            .test_support()
            .role(Role::Image)
            .aria_label(self.source.name())
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .child(Icon::new(self.source).size(side).text_color(color))
    }
}
