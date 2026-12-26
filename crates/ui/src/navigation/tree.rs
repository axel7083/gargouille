//! A tree of rows its owner gives: which are open, which one is chosen.

use std::ops::Range;

use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::component::{ActiveTheme as _, StyledExt as _, ThemeStyled as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, ElementId, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, KeyDownEvent, Rems, Role,
    SharedString, StyleRefinement, TestSupportExt as _, Window, div,
};

use super::{ListBox, ListScroll};
use crate::display::CutText;
use crate::keyboard::{self, Move};
use crate::overlays::Escape;
use crate::tokens::{ActiveDensity as _, Radius, Row, ScrollbarWidth, Space};
use crate::{Icon, IconName, IconSize, IconTone, Label};

mod model;

use model::{Model, Node};

/// A row of a [`Tree`]: its id, unique in the tree, its label, and the rows under it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeRow {
    id: SharedString,
    label: SharedString,
    matches: Vec<Range<usize>>,
    quiet: Option<SharedString>,
    mark: Option<SharedString>,
    children: Vec<TreeRow>,
}

impl TreeRow {
    /// The row `id`, reading `label`.
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            matches: Vec::new(),
            quiet: None,
            mark: None,
            children: Vec::new(),
        }
    }

    /// The parts of its label a search matched, by byte range: marked in it.
    #[must_use]
    pub fn matches(mut self, matches: impl IntoIterator<Item = Range<usize>>) -> Self {
        self.matches = matches.into_iter().collect();
        self
    }

    /// Says less than the others, its label muted: what it stands for is not there. `why` is
    /// read after its label ("not installed").
    #[must_use]
    pub fn quiet(mut self, why: impl Into<SharedString>) -> Self {
        self.quiet = Some(why.into());
        self
    }

    /// Something is wrong with it: a mark at its end, `why` read after its label ("token
    /// missing"). Its parent shows it while closed.
    #[must_use]
    pub fn mark(mut self, why: impl Into<SharedString>) -> Self {
        self.mark = Some(why.into());
        self
    }

    /// A row under it, after those it has.
    #[must_use]
    pub fn child(mut self, row: TreeRow) -> Self {
        self.children.push(row);
        self
    }

    /// Rows under it, after those it has.
    #[must_use]
    pub fn children(mut self, rows: impl IntoIterator<Item = TreeRow>) -> Self {
        self.children.extend(rows);
        self
    }
}

/// What a [`Tree`] tells its owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreeEvent {
    /// Another row is chosen, by its id: a click, a key, [`TreeState::choose_next`] and
    /// [`TreeState::choose_previous`], or its parent, closed over the one that was. Once per
    /// change, and never for what the owner chose itself ([`TreeState::choose`]).
    Chosen(SharedString),
}

/// The state of a [`Tree`]: its rows, which are open, which one is chosen. Made by its owner,
/// which hears its [`TreeEvent`]s.
///
/// The row chosen always shows: choosing one opens its parents, and closing a parent over it
/// chooses the parent.
pub struct TreeState {
    model: Model,
    focus: FocusHandle,
    scroll: ListScroll,
    /// Hides the tooltip the keyboard sees.
    escape: Escape,
    /// The row chosen, said to assistive technology: once moved to with the focus elsewhere.
    said: SharedString,
}

impl EventEmitter<TreeEvent> for TreeState {}

impl std::fmt::Debug for TreeState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TreeState")
            .field("chosen", &self.model.chosen())
            .finish_non_exhaustive()
    }
}

impl Focusable for TreeState {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TreeState {
    /// The tree of `rows`, all open, none chosen.
    pub fn new(rows: impl IntoIterator<Item = TreeRow>, cx: &mut App) -> Self {
        Self {
            model: Model::new(rows.into_iter().collect()),
            focus: cx.focus_handle().tab_stop(true),
            scroll: ListScroll::new(),
            escape: Escape::default(),
            said: SharedString::default(),
        }
    }

    /// Replaces its rows. Those it had, by id, stay open or closed, and the one chosen stays
    /// chosen; new ones are open. If the one chosen is gone, none is, and no event says so: read
    /// [`chosen`](Self::chosen) after, and [`choose`](Self::choose) another.
    ///
    /// While other rows show ([`set_filtered`](Self::set_filtered)), they stay.
    pub fn set_rows(&mut self, rows: impl IntoIterator<Item = TreeRow>, cx: &mut Context<Self>) {
        self.model.set_rows(rows.into_iter().collect());
        cx.notify();
    }

    /// Shows `rows` for a while instead of its own, all open (what a search found), or its own
    /// again with `None`, open and closed as they were.
    ///
    /// The row chosen stays chosen when `rows` don't have it: it doesn't show until its own rows
    /// are back. One chosen among `rows` that its own don't have is no longer chosen then, as in
    /// [`set_rows`](Self::set_rows); one they have shows, its parents opened.
    pub fn set_filtered(&mut self, rows: Option<Vec<TreeRow>>, cx: &mut Context<Self>) {
        self.model.set_filtered(rows);
        self.said = SharedString::default();
        self.reveal();
        cx.notify();
    }

    /// The id of the row chosen, if any.
    #[must_use]
    pub fn chosen(&self) -> Option<&SharedString> {
        self.model.chosen()
    }

    /// Chooses the row `id`, opens its parents and scrolls to it; no event. An `id` it doesn't
    /// have changes nothing.
    pub fn choose(&mut self, id: &str, cx: &mut Context<Self>) {
        self.model.choose(id);
        self.said = SharedString::default();
        self.escape.reset();
        self.reveal();
        cx.notify();
    }

    /// Chooses the next row shown, as Down does, the focus staying where it is (a search
    /// field's Down): it is said to assistive technology, with the row it is under.
    pub fn choose_next(&mut self, cx: &mut Context<Self>) {
        self.step(Move::Next, cx);
    }

    /// Chooses the previous row shown, as Up does, the focus staying where it is; said as
    /// [`choose_next`](Self::choose_next)'s.
    pub fn choose_previous(&mut self, cx: &mut Context<Self>) {
        self.step(Move::Previous, cx);
    }

    /// Moves the choice with the focus elsewhere.
    fn step(&mut self, to: Move, cx: &mut Context<Self>) {
        self.act(cx, |model| model.go(to));
        self.announce(cx);
    }

    /// Says the row chosen to assistive technology, with the row it is under: for an owner that
    /// [`choose`](Self::choose)s it while the focus is elsewhere (what a search finds first, as it
    /// is typed), no focus being there to say it. Nothing when it doesn't show.
    pub fn announce(&mut self, cx: &mut Context<Self>) {
        self.said = self.model.said().unwrap_or_default();
        cx.notify();
    }

    /// What was said last to assistive technology ([`announce`](Self::announce)): nothing once
    /// another row is chosen without being said.
    #[must_use]
    pub fn announced(&self) -> &SharedString {
        &self.said
    }

    /// Whether the row chosen is among the rows shown: not when they are others for a while, and
    /// don't have it ([`set_filtered`](Self::set_filtered)).
    #[must_use]
    pub fn shows_chosen(&self) -> bool {
        self.model.chosen_line().is_some()
    }

    /// Whether the row `id` shows its children; `false` for one without any.
    #[must_use]
    pub fn is_open(&self, id: &str) -> bool {
        self.model.is_open(id)
    }

    /// Opens or closes the row `id`. Closed over the row chosen, it is chosen instead, and the
    /// owner hears it.
    pub fn set_open(&mut self, id: &str, open: bool, cx: &mut Context<Self>) {
        self.act(cx, |model| model.set_open(id, open));
    }

    /// Does `act`, and tells the owner if another row is chosen after it.
    fn act<R>(&mut self, cx: &mut Context<Self>, act: impl FnOnce(&mut Model) -> R) -> R {
        let before = self.model.chosen().cloned();
        let done = act(&mut self.model);
        self.said = SharedString::default();
        if let Some(chosen) = self.model.chosen().filter(|chosen| Some(*chosen) != before.as_ref()) {
            cx.emit(TreeEvent::Chosen(chosen.clone()));
            self.escape.reset();
            self.reveal();
        }
        cx.notify();
        done
    }

    fn reveal(&self) {
        if let Some(line) = self.model.chosen_line() {
            self.scroll.reveal(line);
        }
    }

    /// A key down in the tree; whether it took it.
    fn key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        if keyboard::cancels(event) && self.escape.hides() {
            cx.notify();
            return true;
        }
        self.act(cx, |model| model.key(event))
    }
}

/// A tree of rows, one of them chosen: the pages of a dialog, by section. It knows its rows by
/// the ids and labels its owner gives ([`TreeRow`]).
///
/// A click on a row chooses it and opens it; only its arrow, which chooses nothing, closes it.
/// One tab stop, the WAI-ARIA [tree view](https://www.w3.org/WAI/ARIA/apg/patterns/treeview/),
/// the choice following the keys: Up, Down, Home and End move, Right opens a row then goes into
/// it, Left closes it or goes to its parent, Enter and Space do what a click does. It draws only
/// the rows in view, and fills the room its owner gives it in a flex column. Its state is a
/// [`TreeState`], kept by its owner.
#[derive(IntoElement)]
pub struct Tree {
    id: ElementId,
    label: SharedString,
    state: Entity<TreeState>,
    style: StyleRefinement,
}

impl Tree {
    /// The tree `state` holds, named `label`.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, state: &Entity<TreeState>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            state: state.clone(),
            style: StyleRefinement::default(),
        }
    }
}

impl Styled for Tree {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for Tree {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tree").field("id", &self.id).finish_non_exhaustive()
    }
}

impl RenderOnce for Tree {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = self.state.read(cx);
        let (keys, chosen) = (state.model.keys(), state.model.chosen_line());
        let said = state.said.clone();
        let (focus, scroll) = (state.focus.clone(), state.scroll.clone());
        state.escape.frame();
        let focused = ListBox::shows_focus(&focus, window);
        let (id, rows, pressed) = (self.id.clone(), self.state.clone(), self.state);
        let said_id = (self.id.clone(), "said");
        let list = ListBox::new(self.id, self.label)
            .tree()
            .focus(&focus)
            .selected(chosen)
            .on_key(move |event, _, cx| pressed.update(cx, |state, cx| state.key(event, cx)))
            .rows(keys.len(), move |line, window, cx| {
                TreeLine::read(&id, &rows, line, focused, cx).map_or_else(
                    || div().into_any_element(),
                    |line| line.draw(window, cx).into_any_element(),
                )
            })
            .row_keys(keys)
            .track_scroll(&scroll)
            .row_height(cx.density().row_height(Row::OneLine).to_pixels(window.rem_size()))
            .flex_1()
            .min_h_0();
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(list)
            .child(LiveRegion::new(said_id, said).absolute().size_0().overflow_hidden())
            .refine_style(&self.style)
    }
}

/// How far a row at `depth` starts: each level by the room of an arrow, so that a row's arrow is
/// under its parent's label.
fn indent(depth: usize) -> Rems {
    #[expect(clippy::cast_precision_loss, reason = "a tree is not millions of rows deep")]
    Space::Lg.times(depth as f32)
}

/// A row, as it draws.
struct TreeLine {
    /// `(tree, row)`.
    id: ElementId,
    state: Entity<TreeState>,
    node: Node,
    /// Whether it is open, for one with children.
    open: Option<bool>,
    mark: Option<SharedString>,
    chosen: bool,
    /// Whether the keyboard is on it.
    focused: bool,
}

impl TreeLine {
    fn read(tree: &ElementId, state: &Entity<TreeState>, line: usize, focused: bool, cx: &App) -> Option<Self> {
        let model = &state.read(cx).model;
        let (node, open) = model.line(line)?;
        let chosen = model.chosen() == Some(&node.id);
        Some(Self {
            id: (tree.clone(), node.id.clone()).into(),
            state: state.clone(),
            node: node.clone(),
            open,
            mark: model.mark(line),
            chosen,
            focused: chosen && focused,
        })
    }

    /// The room of its arrow, which opens and closes it; empty for a row without children.
    fn arrow(&self, cx: &App) -> impl IntoElement + use<> {
        let (state, row) = (self.state.clone(), self.node.id.clone());
        div()
            .id((self.id.clone(), "arrow"))
            .test_support()
            .flex_shrink_0()
            .w(Space::Lg)
            .h(cx.density().row_height(Row::OneLine))
            .flex()
            .items_center()
            .justify_center()
            .when_some(self.open, |arrow, open| {
                let icon = if open {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                };
                arrow
                    .child(Icon::new(icon).size(IconSize::Sm).tone(IconTone::Muted))
                    .on_click(move |_, _, cx| {
                        // Its own click: the row's, which chooses and opens, does not follow.
                        cx.stop_propagation();
                        state.update(cx, |state, cx| state.set_open(&row, !open, cx));
                    })
            })
    }

    /// Its label, cut when it is too long, whole in a tooltip.
    fn label(&self, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
        let matches = self.node.matches.clone();
        let (text, quiet, top) = (self.node.label.clone(), self.node.quiet.is_some(), self.node.depth == 0);
        let label = CutText::new((self.id.clone(), "label"), text.clone()).matches(matches.clone());
        // The keys are on one row: the others' tooltips are the pointer's only.
        let label = if self.chosen {
            label.keyboard(self.focused, self.state.read(cx).escape.clone())
        } else {
            label
        };
        let label = label.label(
            move |id| {
                Label::new(text.clone())
                    .id(id)
                    .muted(quiet)
                    .matches(matches.clone())
                    .when(top, |label| label.font_weight(FontWeight::MEDIUM))
            },
            window,
            cx,
        );
        div().flex_1().min_w_0().flex().child(label)
    }

    fn draw(self, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
        let arrow = self.arrow(cx);
        let label = self.label(window, cx);
        let theme = cx.theme();
        let active = theme.list_active;
        // The row chosen keeps its colour under the pointer.
        let hover = if self.chosen { active } else { theme.list_hover };
        let said: Vec<&str> = [&self.node.quiet, &self.mark]
            .into_iter()
            .filter_map(Option::as_deref)
            .collect();
        let said = said.join(", ");
        let mark = self.mark.is_some().then(|| {
            div()
                .id((self.id.clone(), "mark"))
                .test_support()
                .flex_shrink_0()
                .child(
                    Icon::new(IconName::CircleAlert)
                        .size(IconSize::Sm)
                        .tone(IconTone::Danger),
                )
        });
        let (state, row) = (self.state, self.node.id);
        div()
            .id(self.id)
            .test_support()
            .role(Role::TreeItem)
            .aria_label(self.node.label)
            .when(!said.is_empty(), |line| line.aria_description(said))
            .aria_level(self.node.depth + 1)
            .aria_position_in_set(self.node.position)
            .aria_size_of_set(self.node.siblings)
            .aria_selected(self.chosen)
            .when_some(self.open, |line, open| line.aria_expanded(open))
            .h(cx.density().row_height(Row::OneLine))
            .w_full()
            .overflow_hidden()
            .flex()
            .items_center()
            .gap(Space::Xs)
            .pl(Rems(Space::Xs.rems().0 + indent(self.node.depth).0))
            // Clear of the scrollbar, with some room before it.
            .pr(Rems(ScrollbarWidth::Reach.rems().0 + Space::Xs.rems().0))
            .rounded(Radius::Md.get(cx))
            .cursor_pointer()
            .hover(move |line| line.bg(hover))
            .when(self.chosen, |line| line.bg(active))
            .when(self.focused, |line| line.focus_ring_style(window, cx))
            .on_click(move |_, _, cx| {
                state.update(cx, |state, cx| state.act(cx, |model| model.press(&row)));
            })
            .child(arrow)
            .child(label)
            .children(mark)
    }
}
