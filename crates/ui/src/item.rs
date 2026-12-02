use gargouille_model::{ItemState, ItemType};
use gpui_kit::assets::IconName;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Hsla, Role, SharedString, TestSupportExt as _, Window, div};

/// The icon of an item: what it is (pull request, issue, ticket) in the colour of its state.
/// The one place an item's kind and state become a picture.
#[derive(Debug, Clone, Copy, IntoElement)]
pub struct ItemIcon {
    item_type: ItemType,
    state: ItemState,
}

impl ItemIcon {
    /// The icon of a `item_type` in `state`.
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
            (false, _, ItemState::Closed | ItemState::Done) => IconName::CircleCheckBig,
            (false, _, ItemState::Unknown) => IconName::CircleQuestionMark,
            (false, ..) => IconName::CircleDot,
        }
    }
}

impl RenderOnce for ItemIcon {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        Icon::new(self.name()).small().text_color(state_color(self.state, cx))
    }
}

/// The colour of an item state, from the theme.
fn state_color(state: ItemState, cx: &App) -> Hsla {
    let theme = cx.theme();
    match state {
        ItemState::Open => theme.success,
        ItemState::Merged => theme.magenta,
        ItemState::Closed => theme.danger,
        ItemState::Draft | ItemState::Done | ItemState::Unknown => theme.muted_foreground,
    }
}

/// An item's state as a small tag: Open, Draft, Merged, Closed…
#[derive(Debug, IntoElement)]
pub struct StateBadge {
    id: ElementId,
    state: ItemState,
    label: SharedString,
}

impl StateBadge {
    /// A badge for `state`, showing `label` (translated by the caller).
    pub fn new(id: impl Into<ElementId>, state: ItemState, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            state,
            label: label.into(),
        }
    }
}

impl RenderOnce for StateBadge {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let tag = match self.state {
            ItemState::Open => Tag::success(),
            ItemState::Merged => Tag::color(gpui_kit::component::ColorName::Purple),
            ItemState::Closed => Tag::danger(),
            ItemState::Draft | ItemState::Done | ItemState::Unknown => Tag::secondary(),
        };
        div()
            .id(self.id)
            .test_support()
            .role(Role::Status)
            .aria_label(self.label.clone())
            // Outlined: filled tags put coloured text on the same colour in the dark theme.
            .child(tag.outline().xsmall().child(self.label))
    }
}
