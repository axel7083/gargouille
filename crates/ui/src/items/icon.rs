use gargouille_model::{ItemState, ItemType};
use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme as _, Icon};
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Hsla, Role, SharedString, TestSupportExt as _, Window, div};

use gpui_kit::component::tag::Tag;
use gpui_kit::component::{ColorName, Sizable as _};

/// What an item is, in the colour of its state: the one place an item's kind and state become a
/// picture.
#[derive(Debug, Clone, Copy, IntoElement)]
pub struct ItemIcon {
    item_type: ItemType,
    state: ItemState,
}

impl ItemIcon {
    /// The icon of an item of `item_type` in `state`.
    #[must_use]
    pub fn new(item_type: ItemType, state: ItemState) -> Self {
        Self { item_type, state }
    }

    fn name(self) -> IconName {
        let change = matches!(self.item_type, ItemType::PullRequest | ItemType::MergeRequest);
        match (change, self.item_type, self.state) {
            (true, _, ItemState::Merged) => IconName::GitMerge,
            (true, _, ItemState::Closed) => IconName::GitPullRequestClosed,
            (true, _, ItemState::Draft) => IconName::GitPullRequestDraft,
            (true, ..) => IconName::GitPullRequest,
            (false, ItemType::Ticket, ItemState::Closed | ItemState::Done) => IconName::TicketCheck,
            (false, ItemType::Ticket, _) => IconName::Ticket,
            (false, _, ItemState::Closed) => IconName::CircleSlash,
            (false, _, ItemState::Done) => IconName::CircleCheckBig,
            (false, _, ItemState::Unknown) => IconName::CircleQuestionMark,
            (false, ..) => IconName::CircleDot,
        }
    }
}

impl RenderOnce for ItemIcon {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        Icon::new(self.name()).text_color(state_color(self.state, cx))
    }
}

/// The colour of an item's state, as GitHub and GitLab draw it.
fn state_color(state: ItemState, cx: &App) -> Hsla {
    let theme = cx.theme();
    match state {
        ItemState::Open => theme.success,
        ItemState::Merged | ItemState::Done => theme.magenta,
        ItemState::Closed => theme.danger,
        ItemState::Draft | ItemState::Unknown => theme.muted_foreground,
    }
}

/// An item's state as a word: the one place an item's state becomes a word.
#[derive(Debug, IntoElement)]
pub struct StateTag {
    id: ElementId,
    state: ItemState,
    label: SharedString,
}

impl StateTag {
    /// `state`, saying `label` (its translation).
    pub fn new(id: impl Into<ElementId>, state: ItemState, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            state,
            label: label.into(),
        }
    }
}

impl RenderOnce for StateTag {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        // Outlined, in the colours of the forges: quiet enough to sit on a busy row.
        let tag = match self.state {
            ItemState::Open => Tag::success(),
            ItemState::Merged | ItemState::Done => Tag::color(ColorName::Purple),
            ItemState::Closed => Tag::danger(),
            ItemState::Draft | ItemState::Unknown => Tag::secondary(),
        };
        div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Status)
            .aria_label(self.label.clone())
            .flex()
            .child(tag.outline().small().child(self.label))
    }
}
