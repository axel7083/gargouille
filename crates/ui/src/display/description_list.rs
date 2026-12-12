use gpui_kit::StyleRefinement;
use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::description_list::DescriptionList as KitDescriptionList;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Role, SharedString, TestSupportExt as _, Window, div};

use crate::Label;
use crate::tokens::{ActiveDensity as _, ControlSize, TypographyExt as _};

/// Facts as names and values: an item's repository, author, dates.
///
/// gpui-kit's description list; shadcn-svelte has none (its closest is a table of two columns).
/// For assistive technology and tests, fact `index` is a term `{id}-name-{index}` and a
/// definition `{id}-value-{index}`, named by its text when the value is one. A text value
/// longer than its column wraps inside it, whole, breaking inside a word where it must.
#[derive(IntoElement)]
pub struct DescriptionList {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    items: Vec<(SharedString, Value)>,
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
        self.items.push((name.into(), Value::Text(value.into())));
        self
    }

    /// Adds a fact whose value is more than a text: people, labels, a link, a reference;
    /// repeat for several. An element that wraps places its own lines: beside the name, only a
    /// text value ([`item`](Self::item)) puts its first line on the name's.
    #[must_use]
    pub fn entry(mut self, name: impl Into<SharedString>, value: impl IntoElement) -> Self {
        self.items.push((name.into(), Value::Element(value.into_any_element())));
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

/// The value of a fact: a text, or elements that say themselves.
enum Value {
    Text(SharedString),
    Element(AnyElement),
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
        // The line a name and a one-line value sit on, and the step of a text value on it.
        let step = ControlSize::Sm;
        let line = |element: AnyElement| -> AnyElement {
            if vertical {
                element
            } else {
                div()
                    .min_h(step.height())
                    .flex()
                    .items_center()
                    .min_w_0()
                    .child(element)
                    .into_any_element()
            }
        };
        let id = self.id.clone();
        let list = self
            .items
            .into_iter()
            .enumerate()
            .fold(list, |list, (index, (name, value))| {
                // Each fact found by its id: its name a term, its value a definition, both
                // painted text when they are text.
                let name_id = ElementId::Name(format!("{id}-name-{index}").into());
                let name = div()
                    .id(name_id)
                    .test_support()
                    .role(Role::Term)
                    .aria_label(name.clone())
                    // gpui-kit's own name: its size and colour.
                    .child(name.clone())
                    .test_text(name);
                let value_id = ElementId::Name(format!("{id}-value-{index}").into());
                let value = match value {
                    // As wide as its column at most: a long text wraps inside it, breaking
                    // inside a word (a branch, an address) where it must. A text's narrowest is
                    // otherwise its longest word, which no column could hold. Beside its name,
                    // its first line sits where a one-line value does.
                    Value::Text(text) => div()
                        .id(value_id.clone())
                        .test_support()
                        .role(Role::Definition)
                        .aria_label(text.clone())
                        .min_w_0()
                        .when(!vertical, |value| value.py(step.text_inset()))
                        .child(Label::new(text).id((value_id, "text")).typography(step.typography())),
                    Value::Element(element) => div()
                        .id(value_id)
                        .test_support()
                        .role(Role::Definition)
                        .min_w_0()
                        .child(element),
                };
                list.item(line(name.into_any_element()), line(value.into_any_element()), 1)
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
