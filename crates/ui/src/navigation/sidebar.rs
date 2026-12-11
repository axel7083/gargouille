use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::assets::IconName;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::{ActiveTheme as _, Icon};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, Role, SharedString, TestSupportExt as _, Window, div,
};

use crate::keyboard::{self, Roving};
use crate::overlays::{MenuBuilder, menu_state, opens_menu};
use crate::tokens::{ActiveDensity as _, Radius, Row, Space, Typography, TypographyExt as _, Width};
use crate::{Label, Menu};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// One entry of a [`SidebarGroup`]: where it leads, and how many things are there.
#[derive(IntoElement)]
pub struct SidebarItem {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    icon: Option<IconName>,
    leading: Option<AnyElement>,
    count: Option<usize>,
    active: bool,
    on_click: Option<ClickHandler>,
    menu: Option<MenuBuilder>,
    drawn_open: bool,
    roving: Option<Roving>,
    position: Option<(usize, usize)>,
}

impl SidebarItem {
    /// An entry showing `label`.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
            icon: None,
            leading: None,
            count: None,
            active: false,
            on_click: None,
            menu: None,
            drawn_open: false,
            roving: None,
            position: None,
        }
    }

    /// An icon before the label.
    #[must_use]
    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Something before the label instead of an icon: a source's mark, an avatar.
    #[must_use]
    pub fn leading(mut self, element: impl IntoElement) -> Self {
        self.leading = Some(element.into_any_element());
        self
    }

    /// How many things are there, at the end; none at zero.
    #[must_use]
    pub fn count(mut self, count: usize) -> Self {
        self.count = (count > 0).then_some(count);
        self
    }

    /// Whether it is where the user is.
    #[must_use]
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// What a click does.
    #[must_use]
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    /// Its menu (a view's Edit, Duplicate, Hide this view, Delete): opened by a right click on
    /// it, at the pointer, and by Shift+F10 or the Menu key while the keyboard is on it, under
    /// it; Escape gives the focus back. In a list that keeps the keyboard (a
    /// [`GroupedList`](crate::GroupedList)), the entry where the user is offers it to the list.
    #[must_use]
    pub fn context_menu(mut self, menu: impl Fn(&mut Window, &mut App) -> Menu + 'static) -> Self {
        self.menu = Some(Rc::new(menu));
        self
    }
}

#[cfg(feature = "stories")]
impl SidebarItem {
    /// Drawn as while its menu is open, for a story to show it beside a menu's preview.
    pub(crate) fn drawn_open(mut self) -> Self {
        self.drawn_open = true;
        self
    }
}

impl RenderOnce for SidebarItem {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        // In a sidebar or a group, the arrows go through it. Anywhere else (a row of a
        // `GroupedList`), the list it is in keeps the keyboard: no tab stop of its own.
        let roving = self.roving.take();

        let item = self;
        let height = cx.density().row_height(Row::OneLine);
        let radius = Radius::Md.get(cx);
        let theme = cx.theme();
        let (fg, muted, active_bg, hover_bg) = (
            theme.foreground,
            theme.muted_foreground,
            theme.list_active,
            theme.list_hover,
        );
        let on_click = item.on_click;
        let menu = item.menu;
        let (open, opened) = menu_state(&item.id, menu.is_some(), window, cx);
        let opened = opened || item.drawn_open;
        // A row of a list that keeps the keyboard (only a list places it), where the user is:
        // Shift+F10 in the list reaches its menu through this handle.
        let keys = (menu.is_some() && item.position.is_some() && item.active)
            .then(|| crate::navigation::offered_menu_keys(&item.id, window, cx));
        let entry = div()
            .id(item.id.clone())
            .test_support()
            .role(Role::Link)
            .aria_label(item.label.clone())
            .aria_selected(item.active)
            .when_some(item.position, |row, (position, count)| {
                row.aria_position_in_set(position).aria_size_of_set(count)
            })
            .h(height)
            .w_full()
            .flex()
            .items_center()
            .gap(Space::Sm)
            .px(Space::Sm)
            .rounded(radius)
            .text_color(if item.active { fg } else { muted })
            .when(item.active, |row| row.bg(active_bg))
            .when(!item.active, |row| {
                row.hover(move |row| row.bg(hover_bg).text_color(fg))
            })
            .when_some(roving, |row, roving| roving.apply(row, window, cx))
            .when_some(on_click, |row, handler| {
                row.on_click(move |event, window, cx| {
                    // A link: Space is left to scroll.
                    if keyboard::clicks(Role::Link, event) {
                        handler(event, window, cx);
                    }
                })
            })
            // Its leading element, if any, instead of its icon.
            .map(|row| match (item.leading, item.icon) {
                (Some(leading), _) => row.child(leading),
                (None, Some(icon)) => row.child(Icon::new(icon)),
                (None, None) => row,
            })
            .child(
                Label::new(item.label)
                    .id((item.id.clone(), "label"))
                    .flex_1()
                    .text_color(if item.active { fg } else { muted })
                    .when(item.active, |label| label.font_weight(FontWeight::MEDIUM)),
            )
            .children(item.count.map(|count| {
                Label::new(count.to_string())
                    .id((item.id, "count"))
                    .typography(Typography::Sm)
                    .muted(true)
            }));
        let entry = entry
            .when_some(keys, |entry, keys| entry.track_focus(&keys))
            // An entry with a menu says so, with the keys that open it, and when it is open.
            .when(menu.is_some(), |entry| {
                entry.aria_keyshortcuts("Shift+F10").aria_expanded(opened)
            })
            .when(opened && !item.active, |entry| entry.bg(hover_bg))
            .refine_style(&style);
        match menu.zip(open) {
            Some((menu, open)) => opens_menu(entry, menu, &open).into_any_element(),
            None => entry.into_any_element(),
        }
    }
}

impl crate::ListOption for SidebarItem {
    fn position(mut self, position: usize, count: usize) -> Self {
        self.position = Some((position, count));
        self
    }
}

impl Styled for SidebarItem {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Entries under a title: in a [`Sidebar`], or on its own (a side panel's sections). The
/// keyboard goes through its entries with the arrows, one tab stop for them all, on the entry
/// where the user is; in a [`Sidebar`], through all its groups' entries.
#[derive(IntoElement)]
pub struct SidebarGroup {
    id: Option<ElementId>,
    label: Option<SharedString>,
    mark: Option<AnyElement>,
    items: Vec<SidebarItem>,
    trailing: Option<AnyElement>,
}

impl SidebarGroup {
    /// A group titled `label`.
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            id: None,
            label: Some(label.into()),
            mark: None,
            items: Vec::new(),
            trailing: None,
        }
    }

    /// A group without a title: the first one, under the header.
    #[must_use]
    pub fn untitled() -> Self {
        Self {
            id: None,
            label: None,
            mark: None,
            items: Vec::new(),
            trailing: None,
        }
    }

    /// Its id, on its own: its title's is derived from it.
    #[must_use]
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// Something before the title: a source's mark.
    #[must_use]
    pub fn mark(mut self, element: impl IntoElement) -> Self {
        self.mark = Some(element.into_any_element());
        self
    }

    /// Adds an entry; repeat for several.
    #[must_use]
    pub fn item(mut self, item: SidebarItem) -> Self {
        self.items.push(item);
        self
    }

    /// Something at the end of the title: a button that adds an entry.
    #[must_use]
    pub fn trailing(mut self, element: impl IntoElement) -> Self {
        self.trailing = Some(element.into_any_element());
        self
    }
}

/// The arrows' way through `items` that go somewhere, the tab stop on the one where the user
/// is; one per item, none for an item without a click.
fn rovings<'a>(items: impl Iterator<Item = &'a SidebarItem>, window: &mut Window, cx: &mut App) -> Vec<Option<Roving>> {
    let items: Vec<&SidebarItem> = items.collect();
    let (ids, active): (Vec<ElementId>, Vec<bool>) = items
        .iter()
        .filter(|item| item.on_click.is_some())
        .map(|item| (item.id.clone(), item.active))
        .unzip();
    let mut rovings = Roving::group(&ids, active.iter().position(|active| *active), window, cx).into_iter();
    items
        .iter()
        .map(|item| item.on_click.is_some().then(|| rovings.next()).flatten())
        .collect()
}

impl SidebarGroup {
    /// Its title, then its entries; `title` the title's id.
    fn draw(self, title: ElementId, _cx: &App) -> gpui_kit::Div {
        let mark = self.mark;
        let trailing = self.trailing;
        let title = self.label.map(|label| {
            div()
                .flex()
                .items_center()
                .gap(Space::Xs)
                .px(Space::Sm)
                .pb(Space::Xs)
                .children(mark)
                .child(
                    Label::new(label)
                        .id(title)
                        .flex_1()
                        .typography(Typography::Sm)
                        .font_weight(FontWeight::MEDIUM)
                        .muted(true),
                )
                .children(trailing)
        });
        div()
            .flex()
            .flex_col()
            .gap(Space::Xxs)
            .children(title)
            .children(self.items)
    }
}

impl RenderOnce for SidebarGroup {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let rovings = rovings(self.items.iter(), window, cx);
        for (item, roving) in self.items.iter_mut().zip(rovings) {
            item.roving = roving;
        }
        let id = self.id.clone().unwrap_or_else(|| "sidebar-group".into());
        let title = ElementId::Name(format!("{id}-title").into());
        let label = self.label.clone();
        self.draw(title, cx)
            .id(id)
            .test_support()
            .role(Role::Group)
            .when_some(label, StatefulInteractiveElement::aria_label)
    }
}

/// The navigation of a window: a header, groups of entries, a footer.
///
/// Follows [shadcn-svelte's sidebar](https://www.shadcn-svelte.com/docs/components/sidebar), drawn
/// here: gpui-kit's is generic over its entries and draws them in its own sizes. Without a border:
/// in the window, it is an [`Island`](crate::Island) of its own.
#[derive(IntoElement)]
pub struct Sidebar {
    id: ElementId,
    label: SharedString,
    header: Option<AnyElement>,
    groups: Vec<SidebarGroup>,
    footer: Option<AnyElement>,
    width: Width,
}

impl Sidebar {
    /// An empty sidebar; `label` names it ("Navigation").
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            header: None,
            groups: Vec::new(),
            footer: None,
            width: Width::Sidebar,
        }
    }

    /// What comes first: the workspace switcher.
    #[must_use]
    pub fn header(mut self, header: impl IntoElement) -> Self {
        self.header = Some(header.into_any_element());
        self
    }

    /// Adds a group; repeat for several.
    #[must_use]
    pub fn group(mut self, group: SidebarGroup) -> Self {
        self.groups.push(group);
        self
    }

    /// What comes last: settings, the account.
    #[must_use]
    pub fn footer(mut self, footer: impl IntoElement) -> Self {
        self.footer = Some(footer.into_any_element());
        self
    }

    /// Its width, instead of [`Width::Sidebar`].
    #[must_use]
    pub fn width(mut self, width: Width) -> Self {
        self.width = width;
        self
    }
}

impl RenderOnce for Sidebar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let background = cx.theme().sidebar;
        let sidebar = self.id.clone();
        // One tab stop for all the entries of all the groups.
        let mut rovings = rovings(self.groups.iter().flat_map(|group| &group.items), window, cx).into_iter();
        let groups = self.groups.into_iter().enumerate().map(|(index, mut group)| {
            for item in &mut group.items {
                item.roving = rovings.next().flatten();
            }
            group.draw(ElementId::Name(format!("{sidebar}-group-{index}").into()), cx)
        });
        div()
            .id(self.id)
            .test_support()
            .role(Role::Navigation)
            .aria_label(self.label)
            .w(self.width)
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .bg(background)
            .children(self.header.map(|header| div().p(Space::Sm).child(header)))
            .child(
                div()
                    .id((sidebar.clone(), "groups"))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(Space::Lg)
                    .p(Space::Sm)
                    .children(groups),
            )
            .children(self.footer.map(|footer| div().p(Space::Sm).child(footer)))
    }
}

impl std::fmt::Debug for Sidebar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sidebar")
            .field("id", &self.id)
            .field("groups", &self.groups.len())
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for SidebarGroup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SidebarGroup")
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for SidebarItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SidebarItem")
            .field("id", &self.id)
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}
