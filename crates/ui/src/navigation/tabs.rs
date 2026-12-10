use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::assets::IconName;
use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Icon};
use gpui_kit::component::{StyledExt as _, ThemeStyled as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, KeyDownEvent, Role, ScrollHandle, SharedString,
    TestSupportExt as _, Window, div,
};

use crate::Label;
use crate::keyboard;
use crate::theme::ActiveSurfaces as _;
use crate::tokens::{ActiveDensity as _, ControlSize, Radius, Space, Typography, TypographyExt as _};

type SelectHandler = Rc<dyn Fn(&usize, &mut Window, &mut App)>;
type CloseHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type SuffixBuilder = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// What a [`TabBar`] looks like, by where it is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TabVariant {
    /// The open things of a window, like an editor's: each can be closed.
    #[default]
    Editor,
    /// Views of one thing, inside a panel: a line under the chosen one. A few views side by
    /// side, joined, are a [`ViewSwitch`](crate::ViewSwitch).
    Underline,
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
    style: StyleRefinement,
    id: ElementId,
    label: Option<SharedString>,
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
            style: StyleRefinement::default(),
            id: id.into(),
            label: None,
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

    /// What the tabs are, for assistive technology ("Open items").
    #[must_use]
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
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

/// The id of the `part` of tab `index` of the bar `bar`: unique when several bars are drawn.
fn tab_id(bar: &ElementId, part: &str, index: usize) -> ElementId {
    ElementId::Name(format!("{bar}-{part}-{index}").into())
}

impl RenderOnce for TabBar {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        drawn_tabs(self, &style, window, cx).into_any_element()
    }
}

impl Styled for TabBar {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// The tabs, drawn here in every look: a tab list named by the bar's label, each tab named by
/// its own. gpui-kit's tab bar takes no name, and its tabs are square.
///
/// - [`TabVariant::Editor`], as the Islands look draws them: rounded, the chosen one outlined on
///   a quiet fill, the others plain until hovered.
/// - [`TabVariant::Underline`]: a line under the bar, the chosen tab's in the accent colour.
///
/// From the keyboard, the WAI-ARIA [tabs](https://www.w3.org/WAI/ARIA/apg/patterns/tabs/) with
/// the choice following the focus: the chosen tab is the bar's one tab stop; Left, Right, Home
/// and End choose the previous, next, first or last tab and focus it; Delete closes the tab
/// focused, if it can be closed.
fn drawn_tabs(bar: TabBar, style: &StyleRefinement, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let size: ControlSize = cx.density().size();
    let variant = bar.variant;
    let theme = cx.theme();
    let (fg, muted) = (theme.foreground, theme.muted_foreground);
    // Views of one thing, inside a panel: a step smaller than the window's tabs, a step
    // taller for the line under them. Both follow the density.
    let (text, height) = match (variant, size) {
        (TabVariant::Editor, size) => (size.typography(), size.height()),
        (TabVariant::Underline, ControlSize::Sm) => (Typography::Xs, ControlSize::Md.height()),
        (TabVariant::Underline, ControlSize::Md | ControlSize::Lg) => (Typography::Sm, ControlSize::Lg.height()),
    };
    let on_select = bar.on_select;
    let bar_id = bar.id.clone();
    let count = bar.tabs.len();
    // Each tab's focus, kept with it; only the chosen one is a tab stop.
    let stops: Vec<(FocusHandle, bool)> = (0..count)
        .map(|index| keyboard::tab_stop(&tab_id(&bar_id, "tab", index), window, cx))
        .collect();
    let handles: Rc<Vec<FocusHandle>> = Rc::new(stops.iter().map(|(focus, _)| focus.clone()).collect());
    // A choice past the end (the tabs changed) counts as the last: a tab stays reachable.
    let chosen = bar.selected.min(count.saturating_sub(1));
    let tabs: Vec<_> = bar
        .tabs
        .into_iter()
        .zip(stops)
        .enumerate()
        .map(|(index, (tab, (focus, ring)))| {
            let selected = index == chosen;
            let delete = tab.on_close.as_ref().map(|(_, handler)| handler.clone());
            // The chosen tab shows its close button; the others while hovered or focused.
            let group: SharedString = format!("{bar_id}-tab-{index}").into();
            let shown = selected || focus.is_focused(window);
            let close = tab.on_close.map(|(label, handler)| {
                close_button(
                    tab_id(&bar_id, "close", index),
                    label,
                    handler,
                    shown,
                    group.clone(),
                    cx,
                )
            });
            let on_select = on_select.clone();
            let keys = (on_select.clone(), handles.clone());
            div()
                .id(tab_id(&bar_id, "tab", index))
                .test_support()
                .role(Role::Tab)
                .group(group)
                .aria_label(tab.label.clone())
                .tooltip({
                    let title = tab.label.clone();
                    move |window, cx| Tooltip::new(title.clone()).build(window, cx)
                })
                .aria_selected(selected)
                .aria_position_in_set(index + 1)
                .aria_size_of_set(count)
                .relative()
                .h(height)
                // A tab keeps its title's width, up to the widest a tab gets, its title then
                // truncated (and whole in its tooltip): past the bar's width the strip scrolls
                // instead of squeezing them into stubs.
                .flex_shrink_0()
                .max_w(crate::tokens::Width::Sidebar)
                .flex()
                .items_center()
                .gap(Space::Xs)
                .text_color(if selected { fg } else { muted })
                .map(|tab| tab_look(tab, variant, selected, close.is_some(), cx))
                .when_some(on_select, |tab, handler| {
                    tab.on_click(move |_, window, cx| handler(&index, window, cx))
                })
                .track_focus(&focus.tab_stop(selected))
                .on_key_down(tab_keys(index, keys, delete))
                .when(ring, |tab| tab.focus_ring_style(window, cx))
                // Its leading element, if any, instead of its icon, as the other variants.
                .map(|row| match (tab.leading, tab.icon) {
                    (Some(leading), _) => row.child(SuffixSlot(leading)),
                    (None, Some(icon)) => row.child(Icon::new(icon).text_color(if selected { fg } else { muted })),
                    (None, None) => row,
                })
                .child(tab_label(
                    variant,
                    tab.label,
                    tab_id(&bar_id, "label", index),
                    text,
                    if selected { fg } else { muted },
                ))
                .children(tab.suffix.map(SuffixSlot))
                .children(close)
        })
        .collect();
    div()
        .id(bar.id)
        .test_support()
        .role(Role::TabList)
        .when_some(bar.label, StatefulInteractiveElement::aria_label)
        .flex_shrink_0()
        .min_w_0()
        .overflow_hidden()
        .flex()
        .items_center()
        .map(|list| list_look(list, variant, cx))
        .child(strip(&bar_id, tabs, chosen, variant, window, cx))
        .children(bar.trailing)
        .refine_style(style)
}

/// The `tabs` of the bar `bar`, in a strip that scrolls past the bar's width, the `chosen` one
/// brought into view; a fade where the strip is cut says there is more past it.
fn strip(
    bar: &ElementId,
    tabs: Vec<impl IntoElement>,
    chosen: usize,
    variant: TabVariant,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let scroll = strip_scroll(bar, chosen, window, cx);
    let offset = scroll.offset().x;
    let (before, after) = (offset < gpui_kit::Pixels::ZERO, offset > -scroll.max_offset().x);
    div()
        .relative()
        .flex_1()
        .min_w_0()
        .h_full()
        .child(
            div()
                .id(ElementId::Name(format!("{bar}-tabs").into()))
                .test_support()
                .size_full()
                .flex()
                .items_center()
                .overflow_x_scroll()
                .track_scroll(&scroll)
                .map(|strip| strip_look(strip, variant))
                .children(tabs),
        )
        .when(before, |strip| strip.child(fade(Side::Start, cx)))
        .when(after, |strip| strip.child(fade(Side::End, cx)))
}

/// The scroll of the strip of the bar `bar`, kept between frames, brought to the `chosen` tab
/// when the choice changes (and when first drawn).
fn strip_scroll(bar: &ElementId, chosen: usize, window: &mut Window, cx: &mut App) -> ScrollHandle {
    let state = window.use_keyed_state((bar.clone(), "strip"), cx, |_, _| (ScrollHandle::new(), None));
    let (scroll, shown) = state.read(cx).clone();
    if shown != Some(chosen) {
        scroll.scroll_to_item(chosen);
        state.update(cx, |state, _| state.1 = Some(chosen));
    }
    scroll
}

/// An edge of the strip.
#[derive(Clone, Copy)]
enum Side {
    Start,
    End,
}

/// A fade over the strip's `side`, from the island it sits on to nothing.
fn fade(side: Side, cx: &App) -> impl IntoElement {
    let island = cx.surfaces().island;
    let (angle, edge) = match side {
        Side::Start => (90., div().left_0()),
        Side::End => (270., div().right_0()),
    };
    edge.absolute()
        .top_0()
        .bottom_0()
        .w(Space::Xl)
        .bg(gpui_kit::linear_gradient(
            angle,
            gpui_kit::linear_color_stop(island, 0.),
            gpui_kit::linear_color_stop(island.opacity(0.), 1.),
        ))
}

/// A tab's `label`, in `text` and `color`. An underlined tab's takes the tab's colour, which a
/// hover changes.
fn tab_label(
    variant: TabVariant,
    label: SharedString,
    id: ElementId,
    text: Typography,
    color: gpui_kit::Hsla,
) -> AnyElement {
    match variant {
        TabVariant::Editor => Label::new(label)
            .id(id)
            .min_w_0()
            .truncate()
            .typography(text)
            .text_color(color)
            .into_any_element(),
        TabVariant::Underline => div()
            .id(id)
            .min_w_0()
            .truncate()
            .typography(text)
            .child(label.clone())
            .test_text(label)
            .into_any_element(),
    }
}

/// What a tab looks like in the bar's `variant`: where it is, whether it is `selected`, whether
/// it has a `close` button.
fn tab_look<E: Styled + ParentElement + InteractiveElement + IntoElement>(
    tab: E,
    variant: TabVariant,
    selected: bool,
    close: bool,
    cx: &App,
) -> E {
    let theme = cx.theme();
    let edge = if selected {
        theme.input
    } else {
        gpui_kit::transparent_black()
    };
    match variant {
        TabVariant::Editor => {
            let (fill, hover) = (cx.surfaces().inline, theme.list_hover);
            tab.pl(Space::Sm)
                .pr(if close { Space::Xs } else { Space::Sm })
                .rounded(Radius::Lg.get(cx))
                .border_1()
                .border_color(edge)
                .when(selected, |tab| tab.bg(fill))
                .when(!selected, |tab| tab.hover(move |tab| tab.bg(hover)))
        }
        // The chosen one's line, over the bar's.
        TabVariant::Underline => {
            let (accent, fg) = (theme.primary, theme.foreground);
            tab.px(Space::Xs)
                .when(!selected, |tab| tab.hover(move |tab| tab.text_color(fg)))
                .when(selected, |tab| {
                    tab.child(div().absolute().left_0().right_0().bottom_0().h(Space::Xxs).bg(accent))
                })
        }
    }
}

/// What the bar looks like in its `variant`.
fn list_look<E: Styled + IntoElement>(list: E, variant: TabVariant, cx: &App) -> E {
    match variant {
        TabVariant::Editor => list.gap(Space::Xs).pr(Space::Sm),
        TabVariant::Underline => list.gap(Space::Sm).border_b_1().border_color(cx.theme().border),
    }
}

/// What the strip of tabs looks like in the bar's `variant`. The editor's padding is inside the
/// strip, so the scroll does not cut a focused tab's ring.
fn strip_look<E: Styled + IntoElement>(strip: E, variant: TabVariant) -> E {
    match variant {
        TabVariant::Editor => strip.gap(Space::Xs).px(Space::Sm).py(Space::Xs),
        TabVariant::Underline => strip.gap(Space::Sm),
    }
}

/// An editor tab's close button, named `label`: a small round mark, as an editor's. Not a tab
/// stop: Delete on the tab closes it. Unless `shown`, it shows only while its tab (the hover
/// `group`) is hovered.
fn close_button(
    id: ElementId,
    label: SharedString,
    handler: CloseHandler,
    shown: bool,
    group: SharedString,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    let (muted, hover) = (theme.muted_foreground, theme.secondary_active);
    let tooltip = label.clone();
    div()
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_label(label)
        .flex_shrink_0()
        .size(Space::Lg)
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .hover(move |close| close.bg(hover))
        .when(!shown, |close| {
            close.opacity(0.).group_hover(group, |close| close.opacity(1.))
        })
        .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
        .on_click(move |event, window, cx| {
            // Closing a tab does not also choose it.
            cx.stop_propagation();
            handler(event, window, cx);
        })
        .child(Icon::new(IconName::Close).size(Space::Md).text_color(muted))
}

/// The keys of the editor tab `index`: the arrows choose and focus another (`keys`: what choosing
/// does, the tabs' focus), Delete closes it (`delete`).
fn tab_keys(
    index: usize,
    keys: (Option<SelectHandler>, Rc<Vec<FocusHandle>>),
    delete: Option<CloseHandler>,
) -> impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static {
    move |event, window, cx| {
        let (on_select, handles) = &keys;
        if let Some(to) = keyboard::moves_across(event).map(|to| to.from(index, handles.len())) {
            cx.stop_propagation();
            if to == index {
                return;
            }
            if let Some(handler) = on_select {
                handler(&to, window, cx);
            }
            window.focus(&handles[to], cx);
        } else if let Some(handler) = delete.as_ref().filter(|_| keyboard::deletes(event)) {
            cx.stop_propagation();
            handler(&ClickEvent::default(), window, cx);
            // The tabs after it move up a place, the next one onto its focus; the last gone,
            // the focus goes to the one before it, still in the bar.
            if index > 0 && index + 1 == handles.len() {
                window.focus(&handles[index - 1], cx);
            }
        }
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
