use std::path::Path;
use std::sync::Arc;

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
/// name is its accessible name, unless it is [`Avatar::decorative`].
#[derive(Debug, IntoElement)]
pub struct Avatar {
    style: StyleRefinement,
    id: ElementId,
    name: SharedString,
    src: Option<Arc<Path>>,
    size: Option<ControlSize>,
    decorative: bool,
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
            decorative: false,
        }
    }

    /// The picture: a file on this computer, one the app keeps (it fetches pictures through its
    /// connections; the kit reads no URL). Its initials show until it is loaded, and if it
    /// cannot be.
    ///
    /// A file is read once and kept for the session, failures too: pass it once it is written
    /// in full, and a changed picture under a new path.
    #[must_use]
    pub fn src(mut self, file: impl Into<Arc<Path>>) -> Self {
        self.src = Some(file.into());
        self
    }

    /// Only for the eye, beside the person's name written out: no role and no name of its own,
    /// so a screen reader doesn't say the name twice.
    #[must_use]
    pub fn decorative(mut self) -> Self {
        self.decorative = true;
        self
    }

    /// Its size, instead of the density's.
    #[must_use]
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = Some(size);
        self
    }

    /// gpui-kit's avatar: its picture once loaded, its initials until then and if it cannot be.
    /// The kit draws a picture it is given instead of the initials from the start (an empty
    /// circle until it loads), so it is given one only once gpui's image cache, the one `img`
    /// reads from, has it; asking subscribes the view, drawn again when it is there. Until the
    /// kit shows the initials while loading itself: [#550](https://github.com/gargouille-dev/gargouille/issues/550).
    fn into_kit(self, size: ControlSize, window: &mut Window, cx: &mut App) -> KitAvatar {
        let avatar = KitAvatar::new().name(self.name).with_size(size.avatar());
        let Some(file) = self.src else {
            return avatar;
        };
        let resource = gpui_kit::Resource::Path(file);
        match window.use_asset::<gpui_kit::ImgResourceLoader>(&resource, cx) {
            Some(Ok(_)) => avatar.src(gpui_kit::ImageSource::Resource(resource)),
            _ => avatar,
        }
    }
}

impl RenderOnce for Avatar {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let size = self.size.unwrap_or_else(|| cx.density().size());
        let (id, name, decorative) = (self.id.clone(), self.name.clone(), self.decorative);
        (div()
            .id(id)
            .test_support()
            .when(!decorative, |avatar| avatar.role(Role::Image).aria_label(name))
            .flex()
            .child(self.into_kit(size, window, cx)))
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
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let size = self.size.unwrap_or_else(|| cx.density().size());
        let avatars: Vec<KitAvatar> = self
            .avatars
            .into_iter()
            .map(|avatar| avatar.into_kit(size, window, cx))
            .collect();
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
                    .children(avatars),
            ))
        .refine_style(&style)
    }
}

impl Styled for AvatarGroup {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}
