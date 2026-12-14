use crate::tokens::Tone;
use gargouille_model::{ItemState, ItemType};
use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Icon};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Hsla, Role, SharedString, TestSupportExt as _, Window, div};

use gpui_kit::component::tag::Tag;
use gpui_kit::component::{ColorName, Sizable as _};

/// What an item is, in the colour of its state: the one place an item's kind and state become a
/// picture.
///
/// Given a label (its kind and state, translated), it is an image with that name; without one it
/// is decoration, beside text that says the same.
#[derive(Debug, Clone, IntoElement)]
pub struct ItemIcon {
    item_type: ItemType,
    state: ItemState,
    label: Option<(ElementId, SharedString)>,
}

impl ItemIcon {
    /// The icon of an item of `item_type` in `state`.
    #[must_use]
    pub fn new(item_type: ItemType, state: ItemState) -> Self {
        Self {
            item_type,
            state,
            label: None,
        }
    }

    /// Names it `label` ("Open pull request"), with the element id `id`: an image of that name,
    /// the name in a tooltip on hover.
    #[must_use]
    pub fn label(mut self, id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        self.label = Some((id.into(), label.into()));
        self
    }

    fn name(&self) -> IconName {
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
        let icon = Icon::new(self.name()).text_color(state_color(self.state, cx));
        match self.label {
            Some((id, label)) => named(id, label, icon),
            None => icon.into_any_element(),
        }
    }
}

/// An item's picture (its [`ItemIcon`], its [`ItemMark`](crate::ItemMark)) named `label`, its
/// kind and state: an image of that name, with the element id `id`, the name in a tooltip on
/// hover. The one place a named item picture is drawn.
pub(crate) fn named(id: ElementId, label: SharedString, picture: impl IntoElement) -> AnyElement {
    let tip = label.clone();
    div()
        .id(id)
        .test_support()
        .role(Role::Image)
        .aria_label(label)
        .flex_shrink_0()
        .flex()
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        .child(picture)
        .into_any_element()
}

/// The colour of an item's state, as GitHub and GitLab draw it.
fn state_color(state: ItemState, cx: &App) -> Hsla {
    let theme = cx.theme();
    match state {
        ItemState::Open => theme.success,
        ItemState::Merged | ItemState::Done => Tone::Done.color(cx),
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
