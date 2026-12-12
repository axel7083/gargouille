use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClickEvent, ElementId, SharedString, Window};

use crate::forms::NoteLine;
use crate::tokens::{ControlSize, Typography, TypographyExt as _};
use crate::{Button, ButtonVariant, DropdownMenu, IconName, Item, ItemSize, Label, Menu, SecretValue};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type MenuBuilder = Rc<dyn Fn(&mut Window, &mut App) -> Menu>;

/// One name and its value, read on a row of settings: an environment variable, a header. Its
/// name in the monospace font; under it what it does (`note`) and where it comes from (`origin`,
/// in the warning colour once `modified`); its value at its end (a [`SecretValue`] for a secret);
/// a reset in sight while it is modified; its menu, in a ⋯ button and on right click.
///
/// An [`Item`] of size `Sm` (it becomes one, for an [`ItemGroup`](crate::ItemGroup)), as the rows
/// of a settings surface are: the read side of [`KeyValueList`](crate::KeyValueList), whose rows'
/// second line it draws the same way.
/// Its parts: `{id}-name`, `{id}-note`, `{id}-origin`, `{id}-reset`, `{id}-more`.
#[derive(IntoElement)]
pub struct KeyValueItem {
    id: ElementId,
    name: SharedString,
    value: Option<Value>,
    note: Option<SharedString>,
    origin: Option<SharedString>,
    modified: bool,
    reset: Option<(SharedString, ClickHandler)>,
    menu: Option<(SharedString, MenuBuilder)>,
}

impl KeyValueItem {
    /// The row of `name`.
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            value: None,
            note: None,
            origin: None,
            modified: false,
            reset: None,
            menu: None,
        }
    }

    /// Its value, at its end ([`Item::value`]).
    #[must_use]
    pub fn value(mut self, value: impl Into<SharedString>) -> Self {
        self.value = Some(Value::Text(value.into()));
        self
    }

    /// Its value is a secret: `secret`, hidden until its owner gives the value.
    #[must_use]
    pub fn secret(mut self, secret: SecretValue) -> Self {
        self.value = Some(Value::Element(secret.into_any_element()));
        self
    }

    /// One line under its name, saying what it does.
    #[must_use]
    pub fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.note = Some(note.into());
        self
    }

    /// Where it comes from, a quiet word after its note ("Built in", "Added by you").
    #[must_use]
    pub fn origin(mut self, origin: impl Into<SharedString>) -> Self {
        self.origin = Some(origin.into());
        self
    }

    /// Whether it differs from what it was given: its origin in the warning colour, and its
    /// reset ([`KeyValueItem::on_reset`]) in sight.
    #[must_use]
    pub fn modified(mut self, modified: bool) -> Self {
        self.modified = modified;
        self
    }

    /// Its reset button while it is modified, saying `label` ("Reset"), and what it does.
    #[must_use]
    pub fn on_reset(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.reset = Some((label.into(), Rc::new(handler)));
        self
    }

    /// Its menu: a ⋯ button named `label` ("More") at its end, and on right click.
    #[must_use]
    pub fn menu(
        mut self,
        label: impl Into<SharedString>,
        menu: impl Fn(&mut Window, &mut App) -> Menu + 'static,
    ) -> Self {
        self.menu = Some((label.into(), Rc::new(menu)));
        self
    }
}

/// A row's value: a text, or an element (a secret).
enum Value {
    Text(SharedString),
    Element(AnyElement),
}

impl From<KeyValueItem> for Item {
    fn from(row: KeyValueItem) -> Self {
        let id = row.id;
        let part = |name: &str| ElementId::Name(format!("{id}-{name}").into());
        let mut item = Item::new(id.clone())
            .label(row.name.clone())
            .size(ItemSize::Sm)
            .title_element(Label::new(row.name).id(part("name")).typography(Typography::Mono));
        if let Some(line) = NoteLine::new(id.clone(), row.note, row.origin, row.modified) {
            item = item.description_element(line);
        }
        item = match row.value {
            Some(Value::Text(value)) => item.value(value),
            Some(Value::Element(value)) => item.value_element(value),
            None => item,
        };
        if let (Some((label, handler)), true) = (row.reset, row.modified) {
            item = item.action(
                Button::new(part("reset"), label)
                    .leading_icon(IconName::Undo2)
                    .variant(ButtonVariant::Ghost)
                    .size(ControlSize::Sm)
                    .on_click(move |event, window, cx| handler(event, window, cx)),
            );
        }
        if let Some((label, menu)) = row.menu {
            let button_menu = menu.clone();
            item = item
                .action(DropdownMenu::new(
                    Button::icon(part("more"), IconName::Ellipsis, label)
                        .variant(ButtonVariant::Ghost)
                        .size(ControlSize::Sm),
                    move |window, cx| button_menu(window, cx),
                ))
                .context_menu(move |window, cx| menu(window, cx));
        }
        item
    }
}

impl RenderOnce for KeyValueItem {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        Item::from(self)
    }
}

impl std::fmt::Debug for KeyValueItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyValueItem")
            .field("id", &self.id)
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}
