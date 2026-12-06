use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::prelude::*;
use gpui_kit::{
    Action, AnyElement, App, ClickEvent, Context, ElementId, Entity, FocusHandle, Role, SharedString,
    TestSupportExt as _, Window, div,
};

use crate::Button;
use crate::tokens::ActiveDensity as _;

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type MenuBuilder = Rc<dyn Fn(&mut Window, &mut App) -> Menu>;

/// One entry of a [`Menu`].
#[derive(Clone)]
pub struct MenuItem {
    label: SharedString,
    icon: Option<IconName>,
    action: Option<Rc<dyn Action>>,
    checked: Option<bool>,
    disabled: bool,
    destructive: bool,
    on_click: Option<ClickHandler>,
}

impl MenuItem {
    /// An entry showing `label`.
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            icon: None,
            action: None,
            checked: None,
            disabled: false,
            destructive: false,
            on_click: None,
        }
    }

    /// An icon before the label.
    #[must_use]
    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// The action it dispatches; its key binding shows at the end of the entry.
    #[must_use]
    pub fn action(mut self, action: impl Action) -> Self {
        self.action = Some(Rc::new(action));
        self
    }

    /// A check mark: the entry is an option that is on or off.
    #[must_use]
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }

    /// Whether it can be chosen.
    #[must_use]
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Destroys or removes something: drawn in the danger colour.
    #[must_use]
    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }

    /// What choosing it does.
    #[must_use]
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    fn into_kit(self) -> PopupMenuItem {
        let mut item = PopupMenuItem::new(self.label).disabled(self.disabled);
        if let Some(icon) = self.icon {
            item = item.icon(Icon::new(icon));
        }
        if let Some(action) = self.action {
            item = item.action(action.boxed_clone());
        }
        if let Some(checked) = self.checked {
            item = item.checked(checked);
        }
        if self.destructive {
            item = item.danger();
        }
        if let Some(handler) = self.on_click {
            item = item.on_click(move |event, window, cx| handler(event, window, cx));
        }
        item
    }
}

#[derive(Clone)]
enum Entry {
    Item(MenuItem),
    Header(SharedString),
    Separator,
    Link(SharedString, SharedString),
    Submenu(SharedString, Option<IconName>, Menu),
}

/// The entries of a dropdown or context menu. Every menu of the app is built from this, so they
/// all look and behave the same.
///
/// Follows [shadcn-svelte's dropdown menu](https://www.shadcn-svelte.com/docs/components/dropdown-menu).
///
/// ```ignore
/// Menu::new()
///     .header(text("item.menu.open"))
///     .item(MenuItem::new(text("item.open_in_browser")).icon(IconName::ExternalLink).on_click(|_, _, _| {}))
///     .separator()
///     .item(MenuItem::new(text("item.dismiss")).destructive().on_click(|_, _, _| {}))
/// ```
#[derive(Clone, Default)]
pub struct Menu {
    entries: Vec<Entry>,
}

impl Menu {
    /// An empty menu.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds an entry.
    #[must_use]
    pub fn item(mut self, item: MenuItem) -> Self {
        self.entries.push(Entry::Item(item));
        self
    }

    /// Adds a title over the entries that follow.
    #[must_use]
    pub fn header(mut self, label: impl Into<SharedString>) -> Self {
        self.entries.push(Entry::Header(label.into()));
        self
    }

    /// Adds a line between groups of entries.
    #[must_use]
    pub fn separator(mut self) -> Self {
        self.entries.push(Entry::Separator);
        self
    }

    /// Adds an entry opening `href` in the browser.
    #[must_use]
    pub fn link(mut self, label: impl Into<SharedString>, href: impl Into<SharedString>) -> Self {
        self.entries.push(Entry::Link(label.into(), href.into()));
        self
    }

    /// Adds an entry opening `menu` beside it.
    #[must_use]
    pub fn submenu(mut self, label: impl Into<SharedString>, icon: Option<IconName>, menu: Menu) -> Self {
        self.entries.push(Entry::Submenu(label.into(), icon, menu));
        self
    }

    /// Fills gpui-kit's menu with the entries.
    pub(crate) fn fill(self, menu: PopupMenu, window: &mut Window, cx: &mut Context<PopupMenu>) -> PopupMenu {
        self.entries.into_iter().fold(menu, |menu, entry| match entry {
            Entry::Item(item) => menu.item(item.into_kit()),
            Entry::Header(label) => menu.label(label),
            Entry::Separator => menu.separator(),
            Entry::Link(label, href) => menu.link(label, href.to_string()),
            Entry::Submenu(label, icon, submenu) => {
                let built = submenu.build(window, cx);
                let item = PopupMenuItem::submenu(label, built);
                menu.item(match icon {
                    Some(icon) => item.icon(Icon::new(icon)),
                    None => item,
                })
            }
        })
    }

    /// Drawn open in place: for the stories.
    #[cfg(feature = "stories")]
    pub(crate) fn preview(self, window: &mut Window, cx: &mut App) -> AnyElement {
        self.build(window, cx).into_any_element()
    }

    /// gpui-kit's menu, drawn open: for submenus.
    pub(crate) fn build(self, window: &mut Window, cx: &mut App) -> Entity<PopupMenu> {
        PopupMenu::build(window, cx, |menu, window, cx| self.fill(menu, window, cx))
    }
}

impl std::fmt::Debug for Menu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Menu").field("entries", &self.entries.len()).finish()
    }
}

impl std::fmt::Debug for MenuItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MenuItem")
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}

/// A [`Button`] that opens a [`Menu`] under it.
///
/// Follows [shadcn-svelte's dropdown menu](https://www.shadcn-svelte.com/docs/components/dropdown-menu).
#[derive(IntoElement)]
pub struct DropdownMenu {
    trigger: Button,
    menu: MenuBuilder,
}

impl DropdownMenu {
    /// `trigger` opens the menu `menu` builds, each time it opens.
    pub fn new(trigger: Button, menu: impl Fn(&mut Window, &mut App) -> Menu + 'static) -> Self {
        Self {
            trigger,
            menu: Rc::new(menu),
        }
    }
}

impl RenderOnce for DropdownMenu {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let size = self.trigger.size_or(cx.density().size());
        let menu = self.menu;
        let caret = !self.trigger.is_icon_only();
        self.trigger
            .into_kit(size)
            .dropdown_caret(caret)
            .dropdown_menu(move |popup, window, cx| menu(window, cx).fill(popup, window, cx))
    }
}

impl std::fmt::Debug for DropdownMenu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DropdownMenu")
            .field("trigger", &self.trigger)
            .finish_non_exhaustive()
    }
}

/// Something with a [`Menu`] on right click (and Shift+F10): every link and card of the app has
/// one.
///
/// Follows [shadcn-svelte's context menu](https://www.shadcn-svelte.com/docs/components/context-menu).
#[derive(IntoElement)]
pub struct ContextMenu {
    id: ElementId,
    label: SharedString,
    child: AnyElement,
    menu: MenuBuilder,
    keys: Option<FocusHandle>,
}

impl ContextMenu {
    /// `child`, opening the menu `menu` builds on right click; `label` names what it is about.
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        child: impl IntoElement,
        menu: impl Fn(&mut Window, &mut App) -> Menu + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            child: child.into_any_element(),
            menu: Rc::new(menu),
            keys: None,
        }
    }

    /// A handle Shift+F10 reaches its menu through while the focus is elsewhere: on the list
    /// holding it ([`ListBox`](crate::ListBox)).
    pub(crate) fn keys(mut self, focus: FocusHandle) -> Self {
        self.keys = Some(focus);
        self
    }
}

impl RenderOnce for ContextMenu {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let menu = self.menu;
        div()
            .id(self.id)
            .test_support()
            .role(Role::Group)
            .aria_label(self.label)
            .when_some(self.keys, |trigger, focus| trigger.track_focus(&focus))
            .child(self.child)
            .context_menu(move |popup, window, cx| menu(window, cx).fill(popup, window, cx))
    }
}

impl std::fmt::Debug for ContextMenu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ContextMenu")
            .field("id", &self.id)
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}
