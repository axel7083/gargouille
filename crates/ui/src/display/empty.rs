use gpui_kit::StyleRefinement;
use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::empty::{
    Empty as KitEmpty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant, EmptyTitle,
};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Keystroke, Role, SharedString, TestSupportExt as _, Window, div};

use crate::tokens::Space;
use crate::{Kbd, Label};

/// A place with nothing in it: what it is for, and what to do about it; under it, the main
/// shortcuts, each a label and its keys.
///
/// Follows [shadcn-svelte's empty](https://www.shadcn-svelte.com/docs/components/empty).
#[derive(IntoElement)]
pub struct Empty {
    style: StyleRefinement,
    id: ElementId,
    icon: IconName,
    title: SharedString,
    description: Option<SharedString>,
    action: Option<AnyElement>,
    shortcuts: Vec<(SharedString, Keystroke)>,
}

impl Empty {
    /// An empty place showing `icon` and `title`; the title is its accessible name.
    pub fn new(id: impl Into<ElementId>, icon: IconName, title: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            icon,
            title: title.into(),
            description: None,
            action: None,
            shortcuts: Vec::new(),
        }
    }

    /// A sentence under the title.
    #[must_use]
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// What to do about it: a [`Button`](crate::Button).
    #[must_use]
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.action = Some(action.into_any_element());
        self
    }

    /// A shortcut under the text and the action: `label` ("Inbox"), then `keystroke` as a
    /// [`Kbd`], written for the platform. Repeat for several: they line up as one block, centred,
    /// a list whose rows are named "label, keys" ("Inbox, Ctrl+1"). Hints, not buttons: no tab
    /// stop.
    #[must_use]
    pub fn shortcut(mut self, label: impl Into<SharedString>, keystroke: Keystroke) -> Self {
        self.shortcuts.push((label.into(), keystroke));
        self
    }
}

impl RenderOnce for Empty {
    fn render(mut self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let mut header = EmptyHeader::new()
            .media(
                EmptyMedia::new()
                    .with_variant(EmptyMediaVariant::Icon)
                    .child(Icon::new(self.icon)),
            )
            .title(EmptyTitle::new().child(self.title.clone()));
        if let Some(description) = self.description {
            header = header.description(EmptyDescription::new().child(description));
        }
        let mut empty = KitEmpty::new().header(header);
        let shortcuts = shortcuts(&self.id, std::mem::take(&mut self.shortcuts));
        if self.action.is_some() || shortcuts.is_some() {
            empty = empty.content(EmptyContent::new().children(self.action).children(shortcuts));
        }
        (div()
            .id(self.id)
            .test_support()
            .role(Role::Status)
            .aria_label(self.title)
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(empty))
        .refine_style(&style)
    }
}

/// The list of `shortcuts` of the empty place `id`, if any: a row each, its label muted as the
/// description, its keys at the end of the block, the rows as wide as the widest.
fn shortcuts(id: &ElementId, shortcuts: Vec<(SharedString, Keystroke)>) -> Option<AnyElement> {
    (!shortcuts.is_empty()).then(|| {
        div()
            .id((id.clone(), "shortcuts"))
            .test_support()
            .role(Role::List)
            // No wider than the place: a long label wraps.
            .max_w_full()
            .mt(Space::Sm)
            .flex()
            .flex_col()
            .gap(Space::Xs)
            .children(shortcuts.into_iter().enumerate().map(|(at, (label, keystroke))| {
                let row = ElementId::Name(format!("{id}-shortcut-{at}").into());
                let name = format!("{label}, {}", Kbd::name(&keystroke));
                div()
                    .id(row.clone())
                    .test_support()
                    .role(Role::ListItem)
                    .aria_label(name)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(Space::Xl)
                    // Flush left when it wraps: the empty place centres its text.
                    .child(Label::secondary(label).min_w_0().text_left())
                    .child(div().flex_shrink_0().child(Kbd::new((row, "keys"), keystroke)))
            }))
            .into_any_element()
    })
}

impl Styled for Empty {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for Empty {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Empty")
            .field("id", &self.id)
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}
