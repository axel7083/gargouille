use gpui_kit::StyleRefinement;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::avatar::{Avatar as KitAvatar, AvatarGroup as KitAvatarGroup};
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Role, SharedString, TestSupportExt as _, Window, div};

use crate::tokens::{ActiveDensity as _, ControlSize};

/// A person: their picture, or their initials on a colour derived from their name.
///
/// Follows [shadcn-svelte's avatar](https://www.shadcn-svelte.com/docs/components/avatar). The
/// name is its accessible name.
#[derive(Debug, IntoElement)]
pub struct Avatar {
    style: StyleRefinement,
    id: ElementId,
    name: SharedString,
    src: Option<SharedString>,
    size: Option<ControlSize>,
}

impl Avatar {
    /// The avatar of `name`, with initials until given a picture.
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            name: name.into(),
            src: None,
            size: None,
        }
    }

    /// The picture's URL.
    #[must_use]
    pub fn src(mut self, src: impl Into<SharedString>) -> Self {
        self.src = Some(src.into());
        self
    }

    /// Its size, instead of the density's.
    #[must_use]
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = Some(size);
        self
    }

    fn into_kit(self, size: ControlSize) -> KitAvatar {
        let avatar = KitAvatar::new().name(self.name).with_size(size.avatar());
        match self.src {
            Some(src) => avatar.src(src.to_string()),
            None => avatar,
        }
    }
}

impl RenderOnce for Avatar {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let size = self.size.unwrap_or_else(|| cx.density().size());
        (div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Image)
            .aria_label(self.name.clone())
            .flex()
            .child(self.into_kit(size)))
        .refine_style(&style)
    }
}

impl Styled for Avatar {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Several people, overlapping: reviewers, participants.
///
/// Follows [shadcn-svelte's avatar group](https://www.shadcn-svelte.com/docs/components/avatar).
#[derive(Debug, IntoElement)]
pub struct AvatarGroup {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    avatars: Vec<Avatar>,
    limit: usize,
    size: Option<ControlSize>,
}

impl AvatarGroup {
    /// An empty group; `label` says who they are ("Reviewers").
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
            avatars: Vec::new(),
            limit: 3,
            size: None,
        }
    }

    /// Adds an avatar; repeat for several.
    #[must_use]
    pub fn child(mut self, avatar: Avatar) -> Self {
        self.avatars.push(avatar);
        self
    }

    /// How many are drawn before an ellipsis: 3 unless set.
    #[must_use]
    pub fn limit(mut self, limit: usize) -> Self {
        self.limit = limit;
        self
    }

    /// Their size, instead of the density's.
    #[must_use]
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = Some(size);
        self
    }
}

impl RenderOnce for AvatarGroup {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let size = self.size.unwrap_or_else(|| cx.density().size());
        (div()
            .id(self.id)
            .test_support()
            .role(Role::Group)
            .aria_label(self.label)
            .flex()
            .child(
                KitAvatarGroup::new()
                    .with_size(size.avatar())
                    .limit(self.limit)
                    .ellipsis()
                    .children(self.avatars.into_iter().map(|avatar| avatar.into_kit(size))),
            ))
        .refine_style(&style)
    }
}

impl Styled for AvatarGroup {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}
