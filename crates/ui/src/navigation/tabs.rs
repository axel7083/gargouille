use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::tab::{Tab as KitTab, TabBar as KitTabBar, TabVariant as KitVariant};
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClickEvent, ElementId, SharedString, Window, div};

use crate::tokens::{ActiveDensity as _, ControlSize, Space, TypographyExt as _};
use crate::{Button, ButtonVariant};

type SelectHandler = Rc<dyn Fn(&usize, &mut Window, &mut App)>;
type CloseHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type SuffixBuilder = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// What a [`TabBar`] looks like, by where it is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TabVariant {
    /// The open things of a window, like an editor's: each can be closed.
    #[default]
    Editor,
    /// Views of one thing, inside a panel: a line under the chosen one.
    Underline,
    /// A few views side by side, joined: a segmented control.
    Segmented,
}

/// One tab of a [`TabBar`].
#[derive(Clone)]
pub struct Tab {
    label: SharedString,
    icon: Option<IconName>,
    leading: Option<SuffixBuilder>,
    suffix: Option<SuffixBuilder>,
    on_close: Option<(SharedString, CloseHandler)>,
}

impl Tab {
    /// A tab showing `label`, also its accessible name.
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            icon: None,
            leading: None,
            suffix: None,
            on_close: None,
        }
    }

    /// An icon before the label: what the tab holds.
    #[must_use]
    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Something before the label instead of an icon: what an item is and where it comes from
    /// (an [`ItemIcon`](crate::ItemIcon) with its [`SourceMark`](crate::SourceMark)).
    #[must_use]
    pub fn leading(mut self, leading: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Self {
        self.leading = Some(Rc::new(leading));
        self
    }

    /// Something after the label: a count, a state.
    #[must_use]
    pub fn suffix(mut self, suffix: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Self {
        self.suffix = Some(Rc::new(suffix));
        self
    }

    /// A close button named `label` (a translated "Close acme/widget#42": each tab's close button
    /// has a name of its own), and what it does.
    #[must_use]
    pub fn on_close(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_close = Some((label.into(), Rc::new(handler)));
        self
    }
}

impl std::fmt::Debug for Tab {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tab")
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}

/// Tabs: the open things of a window, or the views of a panel.
///
/// Follows [shadcn-svelte's tabs](https://www.shadcn-svelte.com/docs/components/tabs) and
/// gpui-kit's tab bar.
#[derive(IntoElement)]
pub struct TabBar {
    id: ElementId,
    tabs: Vec<Tab>,
    variant: TabVariant,
    selected: usize,
    trailing: Option<AnyElement>,
    on_select: Option<SelectHandler>,
}

impl TabBar {
    /// A bar without tabs.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            tabs: Vec::new(),
            variant: TabVariant::default(),
            selected: 0,
            trailing: None,
            on_select: None,
        }
    }

    /// Adds a tab; repeat for several.
    #[must_use]
    pub fn tab(mut self, tab: Tab) -> Self {
        self.tabs.push(tab);
        self
    }

    /// What it looks like.
    #[must_use]
    pub fn variant(mut self, variant: TabVariant) -> Self {
        self.variant = variant;
        self
    }

    /// The chosen tab, by its index.
    #[must_use]
    pub fn selected(mut self, index: usize) -> Self {
        self.selected = index;
        self
    }

    /// Something at the end of the bar: a button that opens a new tab, a menu.
    #[must_use]
    pub fn trailing(mut self, element: impl IntoElement) -> Self {
        self.trailing = Some(element.into_any_element());
        self
    }

    /// What choosing a tab does, given its index.
    #[must_use]
    pub fn on_select(mut self, handler: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for TabBar {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let size: ControlSize = cx.density().size();
        let variant = match self.variant {
            TabVariant::Editor => KitVariant::Tab,
            TabVariant::Underline => KitVariant::Underline,
            TabVariant::Segmented => KitVariant::Segmented,
        };
        let tabs = self.tabs.into_iter().enumerate().map(|(index, tab)| {
            let mut kit = KitTab::new()
                .label(tab.label.clone())
                .aria_label(tab.label.clone())
                .with_variant(variant)
                .typography(size.typography());
            // As a prefix: gpui-kit draws a tab given an icon as that icon alone.
            if let Some(icon) = tab.icon {
                kit = kit.prefix(div().pl(Space::Sm).flex().items_center().child(Icon::new(icon)));
            }
            if let Some(leading) = tab.leading {
                kit = kit.prefix(div().pl(Space::Sm).flex().items_center().child(SuffixSlot(leading)));
            }
            let close = tab.on_close.map(|(label, handler)| {
                Button::icon(("tab-close", index), IconName::Close, label)
                    .variant(ButtonVariant::Ghost)
                    .size(ControlSize::Sm)
                    .on_click(move |event, window, cx| {
                        // Closing a tab does not also choose it.
                        cx.stop_propagation();
                        handler(event, window, cx);
                    })
            });
            let suffix = tab.suffix;
            if close.is_some() || suffix.is_some() {
                kit = kit.suffix(
                    div()
                        .flex()
                        .items_center()
                        .gap(Space::Xs)
                        .pr(Space::Xs)
                        .children(suffix.map(SuffixSlot))
                        .children(close),
                );
            }
            kit
        });
        let mut bar = KitTabBar::new(self.id)
            .with_variant(variant)
            .with_size(size.content())
            .selected_index(self.selected)
            .children(tabs);
        if let Some(trailing) = self.trailing {
            bar = bar.suffix(trailing);
        }
        if let Some(handler) = self.on_select {
            bar = bar.on_click(move |index, window, cx| handler(index, window, cx));
        }
        bar
    }
}

/// A tab's suffix, built when drawn.
#[derive(IntoElement)]
struct SuffixSlot(SuffixBuilder);

impl RenderOnce for SuffixSlot {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        (self.0)(window, cx)
    }
}

impl std::fmt::Debug for TabBar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TabBar")
            .field("id", &self.id)
            .field("tabs", &self.tabs.len())
            .finish_non_exhaustive()
    }
}
