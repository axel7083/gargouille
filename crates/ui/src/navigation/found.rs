//! The part of a page a search found: marked, and brought into view in the page.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::{ActiveTheme as _, StyledExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, Element, ElementId, Entity, GlobalElementId, Hsla, InspectorElementId, LayoutId,
    Pixels, Role, ScrollHandle, SharedString, StyleRefinement, TestSupportExt as _, Window, div,
};

use crate::tokens::{Radius, Space};

/// Which part of a page a search found, by a key its owner gives: at most one. The owner keeps
/// it, says which ([`show`](Self::show)), and gives it to the page ([`FoundPage`]) and to the
/// parts that can be found ([`Item::found`](crate::Item::found), [`Found`]). Each page has its
/// own: another page in its place comes with another state, whatever keys both have.
///
/// The part found is tinted, and brought into view once: as its page next draws with it, its
/// first frame included. After that the page is the user's to scroll.
///
/// The tint says nothing to assistive technology: where the search says what is chosen (a
/// [`Tree`](crate::Tree)'s row, selected, said as the choice moves) is where it is heard.
#[derive(Debug, Default)]
pub struct FoundState {
    key: Option<SharedString>,
    /// Whether the part found is still to be brought into view.
    waits: Rc<Cell<bool>>,
    /// Where the part found is laid out, until the page holding it takes it.
    laid_out: Rc<Cell<Option<LayoutId>>>,
}

impl FoundState {
    /// Nothing found.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The part `key` is the one found: tinted, brought into view as its page draws. The one
    /// found already stays where the user scrolled it.
    pub fn show(&mut self, key: impl Into<SharedString>, cx: &mut Context<Self>) {
        let key = key.into();
        if self.key.as_ref() != Some(&key) {
            self.key = Some(key);
            self.waits.set(true);
            cx.notify();
        }
    }

    /// Nothing is found any more; the page stays where it is scrolled.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        if self.key.take().is_some() {
            self.waits.set(false);
            cx.notify();
        }
    }

    /// The key of the part found, if any.
    #[must_use]
    pub fn key(&self) -> Option<&SharedString> {
        self.key.as_ref()
    }
}

/// A part of a page: its key, and what says which part is found.
#[derive(Debug, Clone)]
pub(crate) struct Part {
    state: Entity<FoundState>,
    key: SharedString,
}

impl Part {
    pub(crate) fn new(state: &Entity<FoundState>, key: impl Into<SharedString>) -> Self {
        Self {
            state: state.clone(),
            key: key.into(),
        }
    }

    fn is_found(&self, cx: &App) -> bool {
        self.state.read(cx).key.as_ref() == Some(&self.key)
    }

    /// The colour behind it while it is the one found: lighter than a list's chosen row.
    pub(crate) fn tint(&self, cx: &App) -> Option<Hsla> {
        self.is_found(cx).then(|| cx.theme().list_active.opacity(0.5))
    }

    /// `element`, which draws `part`, telling its page where it is laid out while it is found; as it
    /// is when it is no such part.
    pub(crate) fn place(part: Option<&Self>, element: impl IntoElement, cx: &App) -> AnyElement {
        let element = element.into_any_element();
        let Some(part) = part.filter(|part| part.is_found(cx)) else {
            return element;
        };
        let laid_out = part.state.read(cx).laid_out.clone();
        Placed { element, laid_out }.into_any_element()
    }
}

/// The part found: `element` as it is, its place told to the [`FoundPage`] around it.
struct Placed {
    element: AnyElement,
    laid_out: Rc<Cell<Option<LayoutId>>>,
}

impl Element for Placed {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let layout = self.element.request_layout(window, cx);
        self.laid_out.set(Some(layout));
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.element.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.element.paint(window, cx);
    }
}

/// Something of a page a search can find, whatever it is: a group of cards, a field. While
/// `state` says its key is the one found, a tint shows behind it, a little past its edges, so it
/// moves nothing. An [`Item`](crate::Item) is tinted itself: [`Item::found`](crate::Item::found).
#[derive(IntoElement)]
pub struct Found {
    style: StyleRefinement,
    part: Part,
    children: Vec<AnyElement>,
}

impl Found {
    /// The part `key` of the page `state` is given to.
    pub fn new(state: &Entity<FoundState>, key: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            part: Part::new(state, key),
            children: Vec::new(),
        }
    }
}

impl ParentElement for Found {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for Found {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for Found {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Found")
            .field("key", &self.part.key)
            .finish_non_exhaustive()
    }
}

impl RenderOnce for Found {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let radius = Radius::Md.get(cx);
        let tint = self
            .part
            .tint(cx)
            .map(|tint| div().absolute().inset(Space::Xs.negative()).rounded(radius).bg(tint));
        let element = div()
            .relative()
            .flex()
            .flex_col()
            .children(tint)
            .children(self.children)
            .refine_style(&self.style);
        Part::place(Some(&self.part), element, cx)
    }
}

/// A page that scrolls, one of its parts maybe found by a search: a column, as wide and tall as
/// its owner makes it, a region named `label`. Its children keep their height, however little room
/// there is. When `state` says another part is found, it scrolls
/// just enough to show it, with some room around, or its start when it is taller than the page.
#[derive(IntoElement)]
pub struct FoundPage {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    state: Entity<FoundState>,
    children: Vec<AnyElement>,
}

impl FoundPage {
    /// The empty page `id`, named `label`.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, state: &Entity<FoundState>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
            state: state.clone(),
            children: Vec::new(),
        }
    }
}

impl ParentElement for FoundPage {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for FoundPage {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for FoundPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FoundPage")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl RenderOnce for FoundPage {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // As high as its children: it scrolls, where shrinking would draw them over each other.
        let mut column = div().flex().flex_col().flex_shrink_0().w_full().children(self.children);
        column.style().padding = std::mem::take(&mut self.style.padding);
        column.style().gap = std::mem::take(&mut self.style.gap);
        let scroll = window.use_keyed_state((self.id.clone(), "scroll"), cx, |_, _| ScrollHandle::new());
        let scroll = scroll.read(cx).clone();
        let state = self.state.read(cx);
        let (waits, laid_out) = (state.waits.clone(), state.laid_out.clone());
        let page = div()
            .id(self.id)
            .test_support()
            .role(Role::Region)
            .aria_label(self.label)
            .flex()
            .flex_col()
            .min_h_0()
            .min_w_0()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .child(column)
            .refine_style(&self.style)
            .into_any_element();
        Scrolled {
            page,
            scroll,
            waits,
            laid_out,
        }
    }
}

/// The page, scrolled to the part found between its layout and its drawing: in the same frame,
/// so it is never drawn elsewhere first.
struct Scrolled {
    page: AnyElement,
    scroll: ScrollHandle,
    waits: Rc<Cell<bool>>,
    laid_out: Rc<Cell<Option<LayoutId>>>,
}

impl Element for Scrolled {
    /// Where the part found is laid out, if this page holds it.
    type RequestLayoutState = Option<LayoutId>;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        self.laid_out.take();
        let layout = self.page.request_layout(window, cx);
        (layout, self.laid_out.take())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        found: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(found) = found.take()
            && self.waits.take()
        {
            // Laid out as if the page were not scrolled.
            let part = window.layout_bounds(found);
            let (top, bottom) = (part.top() - bounds.top(), part.bottom() - bounds.top());
            let room = Space::Xl.rems().to_pixels(window.rem_size());
            let mut offset = self.scroll.offset();
            offset.y = -scrolled_to(-offset.y, bounds.size.height, top, bottom, room);
            self.scroll.set_offset(offset);
        }
        self.page.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.page.paint(window, cx);
    }
}

/// How far a page `height` tall, scrolled by `now`, scrolls to show what goes from `top` to
/// `bottom` in it, with `room` around: the least it can, or to its start when it is too tall. The
/// page itself keeps it within its ends.
fn scrolled_to(now: Pixels, height: Pixels, top: Pixels, bottom: Pixels, room: Pixels) -> Pixels {
    let (first, last) = (bottom + room - height, top - room);
    if first > last { last } else { now.max(first).min(last) }
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "places in a page, not sizes drawn")]
mod tests {
    use gpui_kit::px;

    use super::*;

    #[test]
    fn it_scrolls_the_least_it_can() {
        let to = |now, top, bottom| scrolled_to(px(now), px(100.), px(top), px(bottom), px(10.));
        assert_eq!(to(50., 70., 90.), px(50.), "in view");
        assert_eq!(to(0., 200., 220.), px(130.), "under it");
        assert_eq!(to(300., 200., 220.), px(190.), "over it");
        assert_eq!(to(0., 200., 400.), px(190.), "too tall: its start");
    }
}
