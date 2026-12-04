use gpui_kit::StyleRefinement;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::description_list::DescriptionList as KitDescriptionList;
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Role, SharedString, TestSupportExt as _, Window, div};

use crate::tokens::{ActiveDensity as _, ControlSize};

/// Facts as names and values: an item's repository, author, dates.
///
/// gpui-kit's description list; shadcn-svelte has none (its closest is a table of two columns).
#[derive(Debug, IntoElement)]
pub struct DescriptionList {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    items: Vec<(SharedString, SharedString)>,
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

    /// Adds a fact; repeat for several.
    #[must_use]
    pub fn item(mut self, name: impl Into<SharedString>, value: impl Into<SharedString>) -> Self {
        self.items.push((name.into(), value.into()));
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
        let list = self
            .items
            .into_iter()
            .fold(list, |list, (name, value)| list.item(name, value, 1))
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
