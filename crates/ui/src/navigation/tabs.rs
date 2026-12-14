use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::assets::IconName;
use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Icon};
use gpui_kit::component::{StyledExt as _, ThemeStyled as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, Entity, FocusHandle, KeyDownEvent, Role, ScrollHandle, SharedString,
    TestSupportExt as _, Window, div,
};

use crate::keyboard;
use crate::overlays::{MenuBuilder, menu_state, opens_menu};
use crate::theme::ActiveSurfaces as _;
use crate::tokens::{ActiveDensity as _, ControlSize, Radius, Space, Typography, TypographyExt as _};
use crate::{AgentState, Label, Menu};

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
    menu: Option<MenuBuilder>,
    key: Option<ElementId>,
    status: Option<(AgentState, SharedString)>,
    tip: Option<SharedString>,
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
            menu: None,
            key: None,
            status: None,
            tip: None,
        }
    }

    /// An icon before the label: what the tab holds.
    #[must_use]
    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// What its agent is doing, as a dot where its close button is: grey while it works, holding
    /// still; the attention colour when it needs you; any other state, its colour. Hovered or
    /// focused, the tab shows its close button instead, in the same box: nothing moves. `label`
    /// ("Working", "Waiting for you") is said after the tab's name; the dot says nothing more.
    #[must_use]
    pub fn status(mut self, state: AgentState, label: impl Into<SharedString>) -> Self {
        self.status = Some((state, label.into()));
        self
    }

    /// What it holds in words, in its tooltip ("Waiting for you: a question"), after its title
    /// when the tab cuts that.
    #[must_use]
    pub fn tooltip(mut self, tip: impl Into<SharedString>) -> Self {
        self.tip = Some(tip.into());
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

impl Tab {
    /// What it stays whatever its place, as its owner knows it (the id of what it holds): its
    /// focus follows it when tabs before it close. Without one, a tab is known by its place.
    #[must_use]
    pub fn key(mut self, key: impl Into<ElementId>) -> Self {
        self.key = Some(key.into());
        self
    }

    /// Its menu ("Close", "Close other tabs"): opened by a right click on the tab, at the
    /// pointer, or by Shift+F10 (and the Menu key) while it has the focus, under it. Escape
    /// closes it and gives the focus back to the tab; a right click does not choose the tab.
    #[must_use]
    pub fn context_menu(mut self, menu: impl Fn(&mut Window, &mut App) -> Menu + 'static) -> Self {
        self.menu = Some(Rc::new(menu));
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
    label: SharedString,
    tabs: Vec<Tab>,
    variant: TabVariant,
    selected: usize,
    trailing: Option<AnyElement>,
    on_select: Option<SelectHandler>,
}

impl TabBar {
    /// A bar without tabs, named `label` for assistive technology ("Open items"): every tab list
    /// has a name.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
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
#[expect(
    clippy::too_many_lines,
    reason = "a tab's element, built attribute by attribute, read top to bottom"
)]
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
    // Each tab's focus, kept with it (by its key, else its place); only the chosen one is a tab
    // stop.
    let stops: Vec<(FocusHandle, bool)> = bar
        .tabs
        .iter()
        .enumerate()
        .map(|(index, tab)| {
            let kept = match &tab.key {
                Some(key) => ElementId::Name(format!("{bar_id}-key-{key}").into()),
                None => tab_id(&bar_id, "place", index),
            };
            keyboard::tab_stop(&kept, window, cx)
        })
        .collect();
    let handles: Rc<Vec<FocusHandle>> = Rc::new(stops.iter().map(|(focus, _)| focus.clone()).collect());
    // A choice past the end (the tabs changed) counts as the last: a tab stays reachable.
    let chosen = bar.selected.min(count.saturating_sub(1));
    let focused = handles.get(chosen).is_some_and(|focus| focus.is_focused(window));
    let strip_state = Strip::follow(&bar_id, chosen, focused, window, cx);
    // The tab with the focus gone (closed by its menu, its close button or Delete), the chosen
    // tab takes it, after this frame: gpui draws the next one, its ring with it.
    if Strip::swap_handles(&strip_state, &handles, window, cx)
        && let Some(focus) = handles.get(chosen).cloned()
    {
        window.defer(cx, move |window, cx| window.focus(&focus, cx));
    }
    let scroll = strip_state.read(cx).scroll.clone();
    let widest = crate::tokens::Width::Sidebar.rems().to_pixels(window.rem_size());
    let open_fill = cx.theme().list_hover;
    let tabs: Vec<_> = bar
        .tabs
        .into_iter()
        .zip(stops)
        .enumerate()
        .map(|(index, (tab, (focus, ring)))| {
            let selected = index == chosen;
            let menu = tab.menu;
            let id = tab_id(&bar_id, "tab", index);
            let (open, opened) = menu_state(&id, menu.is_some(), window, cx);
            let delete = tab.on_close.as_ref().map(|(_, handler)| handler.clone());
            // The chosen tab shows its close button; the others while hovered or focused.
            let group: SharedString = format!("{bar_id}-tab-{index}").into();
            let group_name = group.clone();
            let focused = focus.is_focused(window);
            // A status shows in the close button's place until the tab is hovered or focused.
            let shown = (selected && tab.status.is_none()) || focused;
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
            let drawn = div()
                .id(id)
                .test_support()
                .role(Role::Tab)
                .group(group)
                .aria_label(tab.label.clone())
                .map(|drawn| title_tooltip(drawn, &scroll, index, widest, tab.label.clone(), tab.tip.clone()))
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
                .when_some(tab.status.as_ref(), |drawn, (_, label)| {
                    drawn.aria_description(label.clone())
                })
                .children(leading(tab.leading, tab.icon, if selected { fg } else { muted }))
                .child(tab_label(
                    variant,
                    tab.label,
                    tab_id(&bar_id, "label", index),
                    text,
                    if selected { fg } else { muted },
                ))
                .children(tab.suffix.map(SuffixSlot))
                .children(trailing(
                    close,
                    tab.status.map(|(state, _)| state),
                    (tab_id(&bar_id, "status", index), focused, group_name),
                    cx,
                ))
                // A tab with a menu says so, with the keys that open it, and when it is open.
                .when(menu.is_some(), |tab| {
                    tab.aria_keyshortcuts("Shift+F10").aria_expanded(opened)
                })
                .when(opened, |tab| tab.bg(open_fill));
            match menu.zip(open) {
                Some((menu, open)) => opens_menu(drawn, menu, &open).into_any_element(),
                None => drawn.into_any_element(),
            }
        })
        .collect();
    div()
        .id(bar.id)
        .test_support()
        .role(Role::TabList)
        .aria_label(bar.label)
        .flex_shrink_0()
        .min_w_0()
        .overflow_hidden()
        .flex()
        .items_center()
        .map(|list| list_look(list, variant, cx))
        .child(strip(&bar_id, tabs, &strip_state, variant, cx))
        .children(bar.trailing)
        .refine_style(style)
}

/// What ends a tab: its `close` button, its agent's `state` as a dot in the same box, and the
/// dot (`dot`: its id, whether the tab is `focused`, the tab's hover `group`) in place of the
/// button until the tab is hovered or focused.
fn trailing(
    close: Option<impl IntoElement>,
    state: Option<AgentState>,
    (id, focused, group): (ElementId, bool, SharedString),
    cx: &App,
) -> Option<AnyElement> {
    let Some(state) = state else {
        return close.map(IntoElement::into_any_element);
    };
    // Grey while it works, so that it does not draw the eye; else its colour.
    let color = match state {
        AgentState::Working => cx.theme().muted_foreground,
        state => state.color(cx),
    };
    let dot = div()
        .id(id)
        .test_support()
        .flex_shrink_0()
        .size(Space::Lg)
        .flex()
        .items_center()
        .justify_center()
        .child(div().size(Space::Sm).rounded_full().bg(color));
    let Some(close) = close else {
        return Some(dot.into_any_element());
    };
    Some(
        div()
            .relative()
            .flex_shrink_0()
            .child(keyboard::gives_way_on_hover(dot, group, focused))
            // Over the dot, so that it takes the clicks while hidden as well.
            .child(div().absolute().top_0().left_0().child(close))
            .into_any_element(),
    )
}

/// What goes before a tab's label: its `leading` element, if any, instead of its `icon`, in
/// `color`.
fn leading(leading: Option<SuffixBuilder>, icon: Option<IconName>, color: gpui_kit::Hsla) -> Option<AnyElement> {
    match (leading, icon) {
        (Some(leading), _) => Some(SuffixSlot(leading).into_any_element()),
        (None, Some(icon)) => Some(Icon::new(icon).text_color(color).into_any_element()),
        (None, None) => None,
    }
}

/// The tab `index` of the strip `scroll`, `tab`, with its whole `title` in a tooltip when it
/// cuts it (when it was as wide as a tab gets, `widest`, last frame), followed by its `tip`, if
/// any, which shows whether it cuts it or not.
fn title_tooltip<E: StatefulInteractiveElement>(
    tab: E,
    scroll: &ScrollHandle,
    index: usize,
    widest: gpui_kit::Pixels,
    title: SharedString,
    tip: Option<SharedString>,
) -> E {
    let cut = scroll
        .bounds_for_item(index)
        .is_some_and(|bounds| bounds.size.width >= widest * 0.99);
    let shown: Option<SharedString> = match (cut, tip) {
        (true, Some(tip)) => Some(format!("{title} · {tip}").into()),
        (true, None) => Some(title),
        (false, tip) => tip,
    };
    match shown {
        Some(shown) => tab.tooltip(move |window, cx| Tooltip::new(shown.clone()).build(window, cx)),
        None => tab,
    }
}

/// The `tabs` of the bar `bar`, in a strip that scrolls past the bar's width (`state`); a fade
/// where the strip is cut says there is more past it.
fn strip(
    bar: &ElementId,
    tabs: Vec<impl IntoElement>,
    state: &Entity<Strip>,
    variant: TabVariant,
    cx: &App,
) -> impl IntoElement {
    let (scroll, (before, after)) = {
        let strip = state.read(cx);
        (strip.scroll.clone(), strip.fades)
    };
    let state = state.clone();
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
        // Once the strip is laid out and scrolled: where it is, for its scroll and fades.
        .child(
            gpui_kit::canvas(move |_, window, cx| Strip::settle(&state, window, cx), |_, (), _, _| {})
                .absolute()
                .size_full(),
        )
        .when(before, |strip| strip.child(fade(bar, Side::Start, cx)))
        .when(after, |strip| strip.child(fade(bar, Side::End, cx)))
}

/// The strip of a bar, kept between frames: its scroll, the tab it brings into view, the fades
/// it shows, and its tabs' focus (to see when the one with the focus is gone).
#[derive(Default)]
struct Strip {
    scroll: ScrollHandle,
    /// The chosen tab, as last drawn.
    chosen: Option<usize>,
    /// Whether the chosen tab had the focus, as last drawn.
    focused: bool,
    /// The tab to bring into view, once the strip is laid out.
    pending: Option<usize>,
    /// Whether the strip is cut at its start and at its end, as last laid out.
    fades: (bool, bool),
    /// The tabs' focus, as last drawn.
    handles: Rc<Vec<FocusHandle>>,
}

impl Strip {
    /// The strip of the bar `bar`, asked to bring the `chosen` tab into view when the choice
    /// changes, when first drawn, and when it gets the focus (`focused`): the keyboard sees the
    /// tab it is on.
    fn follow(bar: &ElementId, chosen: usize, focused: bool, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let state = window.use_keyed_state((bar.clone(), "strip"), cx, |_, _| Self::default());
        state.update(cx, |strip, _| {
            if strip.chosen != Some(chosen) || (focused && !strip.focused) {
                strip.pending = Some(chosen);
            }
            strip.chosen = Some(chosen);
            strip.focused = focused;
        });
        state
    }

    /// Keeps `handles`, the tabs' focus as drawn now, in place of those drawn last time, and
    /// says whether the focus is on one of those and on none drawn now: its tab is gone.
    fn swap_handles(state: &Entity<Self>, handles: &Rc<Vec<FocusHandle>>, window: &Window, cx: &mut App) -> bool {
        state.update(cx, |strip, _| {
            let last = std::mem::replace(&mut strip.handles, handles.clone());
            last.iter()
                .any(|focus| focus.is_focused(window) && !handles.contains(focus))
        })
    }

    /// After the strip's layout: scrolls the tab asked for clear of the fades, and keeps which
    /// edges are cut. Either changing, the bar draws again (a frame later) to show it.
    fn settle(state: &Entity<Self>, window: &mut Window, cx: &mut App) {
        let margin = Space::Xl.rems().to_pixels(window.rem_size());
        let changed = state.update(cx, |strip, _| {
            let scroll = &strip.scroll;
            let mut moved = false;
            if let Some(item) = strip.pending.and_then(|index| scroll.bounds_for_item(index)) {
                let (view, mut offset) = (scroll.bounds(), scroll.offset());
                let (start, end) = (view.left() + margin, view.right() - margin);
                let x = if item.size.width > end - start || item.left() + offset.x < start {
                    start - item.left()
                } else if item.right() + offset.x > end {
                    end - item.right()
                } else {
                    offset.x
                };
                let x = x.clamp(-scroll.max_offset().x, gpui_kit::Pixels::ZERO);
                moved = x != offset.x;
                offset.x = x;
                scroll.set_offset(offset);
                strip.pending = None;
            }
            // Laid out, the offset is clamped and the scroll's extent known.
            let (x, max) = (scroll.offset().x, scroll.max_offset().x);
            let fades = (x < gpui_kit::Pixels::ZERO, max > gpui_kit::Pixels::ZERO && x > -max);
            let cut = fades != strip.fades;
            strip.fades = fades;
            moved || cut
        });
        if changed {
            window.request_animation_frame();
        }
    }
}

/// An edge of the strip.
#[derive(Clone, Copy)]
enum Side {
    Start,
    End,
}

/// A fade over the `side` of the strip of the bar `bar`, from the island it sits on to nothing.
fn fade(bar: &ElementId, side: Side, cx: &App) -> impl IntoElement {
    let island = cx.surfaces().island;
    let (angle, edge, name) = match side {
        Side::Start => (90., div().left_0(), "start"),
        Side::End => (270., div().right_0(), "end"),
    };
    edge.id(ElementId::Name(format!("{bar}-fade-{name}").into()))
        .test_support()
        .absolute()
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
            // Its focus gone with it, the bar gives it to the chosen tab.
            handler(&ClickEvent::default(), window, cx);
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
