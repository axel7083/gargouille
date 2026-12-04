use gpui_kit::StyleRefinement;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::description_list::DescriptionList as KitDescriptionList;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Role, SharedString, TestSupportExt as _, Window, div};

use crate::tokens::{ActiveDensity as _, ControlSize, TypographyExt as _};

/// Facts as names and values: an item's repository, author, dates.
///
/// gpui-kit's description list; shadcn-svelte has none (its closest is a table of two columns).
#[derive(IntoElement)]
pub struct DescriptionList {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    items: Vec<(SharedString, AnyElement)>,
    vertical: bool,
    columns: usize,
    bordered: bool,
    size: Option<ControlSize>,
}

impl DescriptionList {
    /// An empty list; `label` says what it describes ("Details").
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
            items: Vec::new(),
            vertical: false,
            columns: 1,
            bordered: false,
            size: None,
        }
    }

    /// Adds a fact, its value in the names' step; repeat for several.
    #[must_use]
    pub fn item(mut self, name: impl Into<SharedString>, value: impl Into<SharedString>) -> Self {
        let value = crate::Label::new(value).typography(crate::tokens::Typography::Sm);
        self.items.push((name.into(), value.into_any_element()));
        self
    }

    /// Adds a fact whose value is more than a text: people, labels, a link, a reference;
    /// repeat for several.
    #[must_use]
    pub fn entry(mut self, name: impl Into<SharedString>, value: impl IntoElement) -> Self {
        self.items.push((name.into(), value.into_any_element()));
        self
    }

    /// Each name above its value, instead of beside it.
    #[must_use]
    pub fn vertical(mut self, vertical: bool) -> Self {
        self.vertical = vertical;
        self
    }

    /// How many facts on a line: 1 unless set.
    #[must_use]
    pub fn columns(mut self, columns: usize) -> Self {
        self.columns = columns;
        self
    }

    /// With borders between the facts.
    #[must_use]
    pub fn bordered(mut self, bordered: bool) -> Self {
        self.bordered = bordered;
        self
    }

    /// Its size, instead of the density's.
    #[must_use]
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = Some(size);
        self
    }
}

impl RenderOnce for DescriptionList {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let size = self.size.unwrap_or_else(|| cx.density().size());
        let list = if self.vertical {
            KitDescriptionList::vertical()
        } else {
            KitDescriptionList::horizontal()
        };
        // Beside each other, a name and its value share one height, whatever the value holds
        // (text, avatars, tags), so the facts line up.
        let vertical = self.vertical;
        let line = |element: AnyElement| -> AnyElement {
            if vertical {
                element
            } else {
                div()
                    .min_h(ControlSize::Sm.height())
                    .flex()
                    .items_center()
                    .min_w_0()
                    .child(element)
                    .into_any_element()
            }
        };
        let list = self
            .items
            .into_iter()
            .fold(list, |list, (name, value)| {
                list.item(line(name.into_any_element()), line(value), 1)
            })
            .columns(self.columns)
            .bordered(self.bordered)
            .with_size(size);
        (div()
            .id(self.id)
            .test_support()
            .role(Role::DescriptionList)
            .aria_label(self.label)
            .w_full()
            .child(list))
        .refine_style(&style)
    }
}

impl Styled for DescriptionList {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for DescriptionList {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DescriptionList")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("items", &self.items.len())
            .finish_non_exhaustive()
    }
}
