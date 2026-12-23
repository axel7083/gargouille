use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::switch::Switch as KitSwitch;
use gpui_kit::component::{ActiveTheme as _, Icon, Side, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    Action, Anchor, AnyElement, AnyWindowHandle, App, ClickEvent, Context, ElementId, Entity, FocusHandle, Role,
    SharedString, TestSupportExt as _, Window, div,
};

use super::placement;
use crate::tokens::{ActiveDensity as _, ControlSize, Space, Typography, TypographyExt as _, Width};
use crate::{Button, Label};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type SwitchHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;
/// What builds a menu, each time it opens.
pub(crate) type MenuBuilder = Rc<dyn Fn(&mut Window, &mut App) -> Menu>;

/// One entry of a [`Menu`].
#[derive(Clone)]
pub struct MenuItem {
    label: SharedString,
    description: Option<SharedString>,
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
            description: None,
            icon: None,
            action: None,
            checked: None,
            disabled: false,
            destructive: false,
            on_click: None,
        }
    }

    /// What it does, or why it can't be used, on a second line under the label, quieter: "A
    /// detached copy, your clone untouched", "You can't write to acme/infra". Its label stays
    /// its name. The line is drawn only: it isn't the entry's accessible description yet, and the
    /// arrow keys skip a disabled entry, so keep a reason in the label too until
    /// [#706](https://github.com/gargouille-dev/gargouille/issues/706).
    #[must_use]
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// An icon before the label.
    #[must_use]
    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// The action it dispatches; its key binding shows at the end of the entry, except on an
    /// entry with a [`description`](Self::description), where it runs but isn't drawn yet
    /// ([#717](https://github.com/gargouille-dev/gargouille/issues/717)).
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

    fn into_kit(self, cx: &App) -> PopupMenuItem {
        let described = self.description.is_some();
        let mut item = match self.description {
            Some(description) => described_item(self.label, description, self.destructive, self.disabled),
            None => PopupMenuItem::new(self.label),
        }
        .disabled(self.disabled);
        if let Some(icon) = self.icon {
            let icon = Icon::new(icon);
            // gpui-kit colours a plain destructive entry's icon itself; this one is drawn here.
            item = item.icon(if described && self.destructive && !self.disabled {
                icon.text_color(cx.theme().danger)
            } else {
                icon
            });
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
    Switch(SharedString, bool, SwitchHandler),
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

    /// Whether it has no entry yet.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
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

    /// Adds a setting that is on or off: `label`, then a switch showing whether it is `on`.
    /// Choosing it (a click, Enter) switches it: `handler` gets the new state.
    #[must_use]
    pub fn switch(
        mut self,
        label: impl Into<SharedString>,
        on: bool,
        handler: impl Fn(&bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.entries.push(Entry::Switch(label.into(), on, Rc::new(handler)));
        self
    }

    /// Adds an entry opening `menu` beside it.
    #[must_use]
    pub fn submenu(mut self, label: impl Into<SharedString>, icon: Option<IconName>, menu: Menu) -> Self {
        self.entries.push(Entry::Submenu(label.into(), icon, menu));
        self
    }

    /// Where its entries' check marks go: in the icon's place, unless an option of it has an
    /// icon, which gpui-kit would draw instead of its check; then at the end of every entry, so
    /// the checks of one menu line up.
    fn check_side(&self) -> Side {
        let iconed_option = self.entries.iter().any(|entry| {
            matches!(
                entry,
                Entry::Item(MenuItem {
                    icon: Some(_),
                    checked: Some(_),
                    ..
                })
            )
        });
        if iconed_option { Side::Right } else { Side::Left }
    }

    /// Fills gpui-kit's menu with the entries.
    pub(crate) fn fill(self, menu: PopupMenu, window: &mut Window, cx: &mut Context<PopupMenu>) -> PopupMenu {
        let menu = menu.check_side(self.check_side());
        self.entries
            .into_iter()
            .enumerate()
            .fold(menu, |menu, (index, entry)| match entry {
                Entry::Item(item) => menu.item(item.into_kit(cx)),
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
                Entry::Switch(label, on, handler) => menu.item(switch_item(index, label, on, handler)),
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

/// An entry of two lines: its label, then what it does, quieter. gpui-kit draws a plain entry's
/// label alone, so this one draws both, at the size of a plain entry's label, and keeps the label
/// as its name. At rest, a destructive one has its label and icon in the danger colour and a
/// disabled one its label dimmed, as a plain one. Not yet the same: the highlight of a
/// destructive one, and its key binding ([#717](https://github.com/gargouille-dev/gargouille/issues/717)).
fn described_item(label: SharedString, description: SharedString, destructive: bool, disabled: bool) -> PopupMenuItem {
    let name = label.clone();
    let id = ElementId::Name(format!("menu-described-{label}").into());
    PopupMenuItem::element(move |_, cx| {
        let danger = cx.theme().danger;
        // It fills its entry, as a plain entry's label does: a check at the end comes after it, at
        // the entry's end.
        div()
            .id(id.clone())
            .test_support()
            .flex_1()
            .flex()
            .flex_col()
            .py(Space::Xxs)
            .min_w_0()
            .child(
                Label::new(name.clone())
                    .typography(Typography::Sm)
                    // Dimmed while disabled, as gpui-kit dims a plain entry.
                    .muted(disabled)
                    .when(destructive && !disabled, |label| label.text_color(danger)),
            )
            // gpui-kit keeps an entry on one line, and a text is as wide as its line until its
            // width is known: the description wraps at the side panel's default width
            // (`Width::Side`; a tooltip's text, shorter, wraps at `Width::Sidebar`), so the menu
            // widens up to it and no further.
            .child(
                div()
                    .max_w(Width::Side)
                    .whitespace_normal()
                    .child(Label::secondary(description.clone()).typography(Typography::Xs)),
            )
    })
    .accessibility_label(label)
}

/// A switch entry: its label, then the switch, at the far end of the row. The switch only shows
/// the state (to assistive technology too); the row takes the click, as any entry does, and the
/// keyboard stays on the menu: the switch is no tab stop of its own. Keyed by the entry's place, so
/// two switches of the same label keep their own state.
fn switch_item(index: usize, label: SharedString, on: bool, handler: SwitchHandler) -> PopupMenuItem {
    let id = ElementId::NamedInteger("menu-switch".into(), index as u64);
    let name = label.clone();
    PopupMenuItem::element(move |_, _| {
        div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap(Space::Lg)
            // The size gpui-kit draws its entries at.
            .child(
                Label::new(name.clone())
                    .id((id.clone(), "label"))
                    .typography(Typography::Sm),
            )
            .child(
                KitSwitch::new(id.clone())
                    .accessibility_label(name.clone())
                    .checked(on)
                    .tab_stop(false)
                    .with_size(ControlSize::Sm.content()),
            )
    })
    .accessibility_label(label)
    .on_click(move |_, window, cx| handler(&!on, window, cx))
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

impl DropdownMenu {
    /// Whether Tab stops on its button ([`Button::tab_stop`]).
    pub(crate) fn tab_stop(mut self, tab_stop: bool) -> Self {
        self.trigger = self.trigger.tab_stop(tab_stop);
        self
    }
}

impl RenderOnce for DropdownMenu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let size = self.trigger.size_or(cx.density().size());
        let menu = self.menu;
        let caret = !self.trigger.is_icon_only();
        // Under its button, or over it where it doesn't fit under it (#802): measured as it opens,
        // built once for that as gpui-kit builds its own (an entity, dropped once measured).
        let opening = placement::opening(self.trigger.id(), false, window, cx);
        let measured = menu.clone();
        let placed = placement::placed(
            &opening,
            false,
            placement::room(window),
            move |window, cx| measured(window, cx).build(window, cx).into_any_element(),
            None,
            window,
            cx,
        );
        let changed = opening.clone();
        placement::Tracked::new(self.trigger.into_kit(size).dropdown_caret(caret), opening)
            .dropdown_menu_with_anchor(
                if placed.flipped {
                    Anchor::BottomLeft
                } else {
                    Anchor::TopLeft
                },
                move |popup, window, cx| {
                    let popup = menu(window, cx).fill(popup, window, cx);
                    counts_open(window, cx);
                    // No taller than the room on its side: its entries scroll.
                    match placed.room {
                        Some(room) => popup.max_h(room).scrollable(true),
                        None => popup,
                    }
                },
            )
            .on_open_change(move |open, _, cx| placement::set_open(&changed, *open, cx))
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
    open: Option<Entity<bool>>,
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
            open: None,
        }
    }

    /// A handle Shift+F10 reaches its menu through while the focus is elsewhere: on the list
    /// holding it ([`ListBox`](crate::ListBox)).
    pub(crate) fn keys(mut self, focus: FocusHandle) -> Self {
        self.keys = Some(focus);
        self
    }

    /// Keeps whether its menu is open in `open` ([`menu_state`]), for what it wraps to show it.
    pub(crate) fn tracks(mut self, open: Entity<bool>) -> Self {
        self.open = Some(open);
        self
    }
}

impl RenderOnce for ContextMenu {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let (menu, open) = (self.menu, self.open);
        div()
            .id(self.id)
            .test_support()
            .role(Role::Group)
            .aria_label(self.label)
            .when_some(self.keys, |trigger, focus| trigger.track_focus(&focus))
            .child(self.child)
            .context_menu(move |popup, window, cx| context_popup(&menu, open.as_ref(), popup, window, cx))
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

/// `trigger`, an element with a role of its own (a tab), opening the menu `menu` builds on a
/// right click at the pointer, and on Shift+F10 under it while the focus is on it: without the
/// named group [`ContextMenu`] puts around what it wraps, which a tab list may not hold. `open`
/// says whether the menu is open, for the trigger to show it.
pub(crate) fn opens_menu<E>(trigger: E, menu: MenuBuilder, open: &Entity<bool>) -> impl IntoElement
where
    E: ParentElement + Styled + InteractiveElement + IntoElement + 'static,
{
    let open = open.clone();
    trigger.context_menu(move |popup, window, cx| context_popup(&menu, Some(&open), popup, window, cx))
}

/// The popup of a context menu, `menu` building its entries; open in `open` until it is
/// dismissed (Escape, a click outside, an item chosen) or gone.
fn context_popup(
    menu: &MenuBuilder,
    open: Option<&Entity<bool>>,
    popup: PopupMenu,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let popup = menu(window, cx).fill(popup, window, cx);
    // gpui-kit drops an empty menu unseen: it never opens.
    if popup.is_empty() {
        return popup;
    }
    counts_open(window, cx);
    if let Some(open) = open {
        set_open(open, true, cx);
        let closed = open.clone();
        cx.subscribe_self(move |_, _: &gpui_kit::DismissEvent, cx| set_open(&closed, false, cx))
            .detach();
        let closed = open.clone();
        cx.on_release(move |_, cx| set_open(&closed, false, cx)).detach();
    }
    popup
}

/// Whether the menu of the element `id` is open, kept with it, if it `has` one: while it is,
/// the element it acts on shows it.
pub(crate) fn menu_state(id: &ElementId, has: bool, window: &mut Window, cx: &mut App) -> (Option<Entity<bool>>, bool) {
    let open = has.then(|| window.use_keyed_state((id.clone(), "menu-open"), cx, |_, _| false));
    let opened = open.as_ref().is_some_and(|open| *open.read(cx));
    (open, opened)
}

/// How many menus are open in each window: while one is, no [`HoverCard`](crate::HoverCard) of
/// that window shows, so the two never cover each other. Observed by the cards.
#[derive(Default)]
pub(crate) struct OpenMenus(HashMap<AnyWindowHandle, usize>);

impl gpui_kit::Global for OpenMenus {}

/// Whether a menu is open in `window`.
pub(crate) fn a_menu_is_open(window: &Window, cx: &App) -> bool {
    cx.try_global::<OpenMenus>()
        .is_some_and(|open| open.0.contains_key(&window.window_handle()))
}

/// Counts the menu `cx` is open in `window` until it is dismissed (Escape, a click outside, an
/// item chosen, another menu in its place) or gone, whichever comes first: once.
fn counts_open(window: &Window, cx: &mut Context<PopupMenu>) {
    let window = window.window_handle();
    *cx.default_global::<OpenMenus>().0.entry(window).or_default() += 1;
    let counted = Rc::new(Cell::new(true));
    let closed = counted.clone();
    cx.subscribe_self(move |_, _: &gpui_kit::DismissEvent, cx| closes(window, &closed, cx))
        .detach();
    cx.on_release(move |_, cx| closes(window, &counted, cx)).detach();
}

/// A menu of `window` closed, if it still `counted`.
fn closes(window: AnyWindowHandle, counted: &Cell<bool>, cx: &mut App) {
    if !counted.replace(false) {
        return;
    }
    let open = &mut cx.default_global::<OpenMenus>().0;
    if let Some(count) = open.get_mut(&window) {
        *count -= 1;
        if *count == 0 {
            open.remove(&window);
        }
    }
}

fn set_open(open: &Entity<bool>, value: bool, cx: &mut App) {
    open.update(cx, |open, cx| {
        if *open != value {
            *open = value;
            cx.notify();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_beside_an_icon_goes_to_the_end_of_every_entry_of_its_menu() {
        let plain = Menu::new()
            .item(MenuItem::new("Light").checked(true))
            .item(MenuItem::new("Dark").checked(false));
        assert_eq!(plain.check_side(), Side::Left, "no icon: the check in the icon's place");
        let iconed = Menu::new()
            .item(MenuItem::new("Scratch folder").icon(IconName::Folder).checked(true))
            .item(MenuItem::new("Local").checked(false));
        assert_eq!(iconed.check_side(), Side::Right, "an icon would hide it: at the end");
        let unchecked_icons = Menu::new()
            .item(MenuItem::new("Open").icon(IconName::ExternalLink))
            .item(MenuItem::new("Light").checked(true));
        assert_eq!(
            unchecked_icons.check_side(),
            Side::Left,
            "an icon on an entry that is no option hides no check"
        );
    }
}
