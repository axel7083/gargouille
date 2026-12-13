//! A field that finds, its results under it: what the command palette and the pickers are made
//! of.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::Focusable as _;
use gpui_kit::StyleRefinement;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::ThemeStyled as _;
use gpui_kit::component::input::{Enter, Escape, InputEvent, InputState, MoveDown, MoveUp};
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, ElementId, Entity, EventEmitter, FocusHandle, FontWeight, HighlightStyle, Keystroke,
    Pixels, Role, SharedString, StyledText, Subscription, TestSupportExt as _, WeakFocusHandle, Window, deferred, div,
};

use crate::tokens::{ActiveDensity as _, ControlSize, Row, Space, Typography, TypographyExt as _, Width};
use crate::{
    Button, ButtonVariant, Icon, IconName, Input, Item, ItemSize, Kbd, Label, ListBox, ListOption, ListScroll,
    Skeleton, Spinner,
};

/// Draws an element its owner gives: a row's mark, what shows when nothing matches.
type Draw = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// What a button does when pressed: try a section again.
type Press = Rc<dyn Fn(&mut Window, &mut App)>;

/// How many two-line rows show before the results scroll, unless told otherwise.
const MAX_ROWS: u16 = 10;

/// What happens in a [`SearchListState`], for its owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchListEvent {
    /// The text in the field changed: what to find.
    Query(SharedString),
    /// A result was chosen (Enter, a click): its place among the results, in order, from 0.
    Confirm(usize),
    /// The field was left with Escape: the results closed, the field emptied, the focus back
    /// where it was before.
    Dismiss,
}

/// The field of a [`SearchList`]: what is typed in it, whether its results are open, the result
/// the arrows are on, and where the focus was before it.
///
/// Its results open as the field takes the focus or its text changes, and close as the focus
/// leaves it (the focus stays where it went) or with Escape (the focus goes back where it was).
pub struct SearchListState {
    input: Entity<InputState>,
    open: bool,
    selected: Option<usize>,
    /// How many results there are, as they last drew.
    options: usize,
    back: Option<WeakFocusHandle>,
    scroll: ListScroll,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SearchListEvent> for SearchListState {}

impl std::fmt::Debug for SearchListState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SearchListState")
            .field("open", &self.open)
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}

impl SearchListState {
    /// An empty field, showing `placeholder`.
    pub fn new(placeholder: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let placeholder = placeholder.into();
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let subscription = cx.subscribe_in(&input, window, |this, input, event: &InputEvent, _, cx| match event {
            InputEvent::Change => {
                this.open = true;
                this.selected = Some(0);
                this.scroll.reveal(0);
                cx.emit(SearchListEvent::Query(input.read(cx).value().clone()));
                cx.notify();
            }
            InputEvent::Focus => {
                this.open = true;
                this.selected = this.selected.or(Some(0));
                cx.notify();
            }
            InputEvent::Blur | InputEvent::PressEnter { .. } => {}
        });
        // Its results close as the focus leaves the field; the focus stays where it went.
        let field = input.read(cx).focus_handle(cx);
        let left = cx.on_focus_out(&field, window, |this, _, window, cx| {
            // Told while the frame is drawn, when a change does not ask for another: closed
            // right after it, so the results go at once, unless the focus came back.
            let field = this.focus_handle(cx);
            cx.defer_in(window, move |this, window, cx| {
                if field.contains_focused(window, cx) {
                    return;
                }
                this.open = false;
                this.back = None;
                cx.notify();
            });
        });
        Self {
            input,
            open: false,
            selected: None,
            options: 0,
            back: None,
            scroll: ListScroll::new(),
            _subscriptions: vec![subscription, left],
        }
    }

    /// Puts the focus in the field, its results open; Escape brings it back where it is now.
    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.input.read(cx).focus_handle(cx);
        let now = window.focused(cx).filter(|focused| *focused != field);
        if let Some(now) = now {
            self.back = Some(now.downgrade());
        }
        self.input.update(cx, |input, cx| input.focus(window, cx));
        self.open = true;
        self.selected = self.selected.or(Some(0));
        cx.notify();
    }

    /// The focus handle of the field.
    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }

    /// What is typed.
    pub fn query(&self, cx: &App) -> SharedString {
        self.input.read(cx).value().clone()
    }

    /// Replaces what is typed (as a paste would): its owner hears of it.
    pub fn set_query(&mut self, text: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.into();
        self.input.update(cx, |input, cx| input.set_value(text, window, cx));
    }

    /// Whether its results are open: a [`SearchList::hanging`] draws them only then.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The result the arrows are on, by its place among the results.
    #[must_use]
    pub fn selected(&self) -> Option<usize> {
        self.selected
            .filter(|_| self.options > 0)
            .map(|at| at.min(self.options - 1))
    }

    /// Opens or closes its results, whatever the focus: for a story or a test.
    pub fn set_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.open == open {
            return;
        }
        self.open = open;
        if open {
            self.selected = self.selected.or(Some(0));
        }
        cx.notify();
    }

    /// Puts the arrows on the result at `at`.
    pub fn select(&mut self, at: usize, cx: &mut Context<Self>) {
        if self.selected == Some(at) {
            return;
        }
        self.selected = Some(at);
        self.scroll.reveal(at);
        cx.notify();
    }

    /// Moves the arrows by `by` results, opening the results if they were closed.
    fn step(&mut self, by: isize, cx: &mut Context<Self>) -> bool {
        if self.options == 0 {
            return false;
        }
        let to = match self.selected() {
            Some(at) if self.open => at.saturating_add_signed(by).min(self.options - 1),
            // Closed, the first press opens them where the arrows were.
            Some(at) => at,
            None => 0,
        };
        self.open = true;
        self.selected = Some(to);
        self.scroll.reveal(to);
        cx.notify();
        true
    }

    /// Chooses the result at `at`, or with none given the one the arrows are on while the
    /// results are open.
    fn confirm(&mut self, at: Option<usize>, cx: &mut Context<Self>) -> bool {
        let at = match at {
            Some(at) => Some(at),
            None if self.open => self.selected(),
            None => None,
        };
        let Some(at) = at.filter(|at| *at < self.options) else {
            return false;
        };
        cx.emit(SearchListEvent::Confirm(at));
        true
    }

    /// Closes its results, empties the field and brings the focus back where it was before it
    /// (Escape).
    pub fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let back = self.back.take().and_then(|back| back.upgrade());
        self.open = false;
        self.selected = None;
        self.input.update(cx, |input, cx| input.set_value("", window, cx));
        if let Some(back) = back {
            window.focus(&back, cx);
        }
        cx.emit(SearchListEvent::Dismiss);
        cx.notify();
    }
}

/// One result of a [`SearchList`]: what it is (a mark or an icon), a title, maybe a line under it
/// (where it is, what it says), and the text that matched, highlighted in both. An action ("Clone
/// containers/podman", "Search GitHub for …") is a result like any other.
pub struct SearchListRow {
    label: SharedString,
    title: SharedString,
    title_matches: Vec<Range<usize>>,
    detail: Option<SharedString>,
    detail_matches: Vec<Range<usize>>,
    detail_icon: Option<IconName>,
    media: Option<Draw>,
    shortcut: Option<Keystroke>,
    waiting: Option<SharedString>,
}

impl std::fmt::Debug for SearchListRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SearchListRow")
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}

impl SearchListRow {
    /// A result titled `title`, on one line.
    pub fn new(title: impl Into<SharedString>) -> Self {
        let title = title.into();
        Self {
            label: title.clone(),
            title,
            title_matches: Vec::new(),
            detail: None,
            detail_matches: Vec::new(),
            detail_icon: None,
            media: None,
            shortcut: None,
            waiting: None,
        }
    }

    /// The parts of its title that match what is typed, by byte range.
    #[must_use]
    pub fn title_matches(mut self, matches: impl IntoIterator<Item = Range<usize>>) -> Self {
        self.title_matches = matches.into_iter().collect();
        self
    }

    /// The line under its title, which makes it two lines: where it is and who made it, or the
    /// text it was found in.
    #[must_use]
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// The parts of its line that match, by byte range: a match deep in a comment.
    #[must_use]
    pub fn detail_matches(mut self, matches: impl IntoIterator<Item = Range<usize>>) -> Self {
        self.detail_matches = matches.into_iter().collect();
        self
    }

    /// An icon before its line: where the match is (a comment).
    #[must_use]
    pub fn detail_icon(mut self, icon: IconName) -> Self {
        self.detail_icon = Some(icon);
        self
    }

    /// What it is, before it: an [`ItemMark`](crate::ItemMark), a source's mark.
    #[must_use]
    pub fn media<E: IntoElement>(mut self, media: impl Fn(&mut Window, &mut App) -> E + 'static) -> Self {
        self.media = Some(Rc::new(move |window, cx| media(window, cx).into_any_element()));
        self
    }

    /// An icon before it: a command's, an action's.
    #[must_use]
    pub fn icon(self, icon: IconName) -> Self {
        self.media(move |_, cx| Icon::new(icon).text_color(cx.theme().muted_foreground))
    }

    /// The keys that do it anywhere, at its end: a command's.
    #[must_use]
    pub fn shortcut(mut self, keystroke: Keystroke) -> Self {
        self.shortcut = Some(keystroke);
        self
    }

    /// What it waits for, at its end with a spinner: a pasted link being looked up.
    #[must_use]
    pub fn waiting(mut self, text: impl Into<SharedString>) -> Self {
        self.waiting = Some(text.into());
        self
    }

    /// Its name for assistive technology, when the title alone does not say it all
    /// ("podman-desktop#20517, draft, test(e2e): gate…").
    #[must_use]
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = label.into();
        self
    }

    /// Its height: two lines with a line under its title, one without.
    fn height(&self) -> Row {
        if self.detail.is_some() {
            Row::TwoLines
        } else {
            Row::OneLine
        }
    }
}

/// What a section could not get, in its place, and how to try again.
struct Problem {
    message: SharedString,
    retry: SharedString,
    on_retry: Press,
}

/// Results together, maybe under a heading (Commands, Items, a forge's answer): its results, or
/// while they come a spinner and their outline, or what went wrong. Untitled, its results follow
/// the ones before with nothing between: a flat list.
pub struct SearchListSection {
    id: ElementId,
    title: Option<SharedString>,
    count: Option<SharedString>,
    rows: Vec<SearchListRow>,
    waiting: Option<(SharedString, usize)>,
    problem: Option<Problem>,
}

impl std::fmt::Debug for SearchListSection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SearchListSection")
            .field("id", &self.id)
            .field("rows", &self.rows.len())
            .finish_non_exhaustive()
    }
}

impl SearchListSection {
    /// An empty section, with no heading: its results' names start with `id`.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            title: None,
            count: None,
            rows: Vec::new(),
            waiting: None,
            problem: None,
        }
    }

    /// Its heading: "Commands".
    #[must_use]
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// How many it found, after its heading ("133": maybe more than it shows).
    #[must_use]
    pub fn count(mut self, count: impl Into<SharedString>) -> Self {
        self.count = Some(count.into());
        self
    }

    /// Adds a result; repeat for several.
    #[must_use]
    pub fn row(mut self, row: SearchListRow) -> Self {
        self.rows.push(row);
        self
    }

    /// Its results are coming: `text` with a spinner at its heading's end ("Searching GitHub…"),
    /// and `rows` outlines of results under it.
    #[must_use]
    pub fn waiting(mut self, text: impl Into<SharedString>, rows: usize) -> Self {
        self.waiting = Some((text.into(), rows));
        self
    }

    /// Its results could not come: `message` in their place, and a button, `retry`, to try
    /// again.
    #[must_use]
    pub fn problem(
        mut self,
        message: impl Into<SharedString>,
        retry: impl Into<SharedString>,
        on_retry: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.problem = Some(Problem {
            message: message.into(),
            retry: retry.into(),
            on_retry: Rc::new(on_retry),
        });
        self
    }

    /// Whether it draws a heading: a title, a count, or what it waits for.
    fn has_heading(&self) -> bool {
        self.title.is_some() || self.count.is_some() || self.waiting.is_some()
    }
}

/// What a [`SearchList`] says, translated.
#[derive(Clone)]
pub struct SearchListLabels {
    /// The field's name: "Search commands and items", "Repository".
    pub field: SharedString,
    /// The results' name: "Results".
    pub results: SharedString,
    /// Where a result is among them, given its place from 1 and their count: "3 of 10".
    pub position: Rc<dyn Fn(usize, usize) -> SharedString>,
}

impl std::fmt::Debug for SearchListLabels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SearchListLabels")
            .field("field", &self.field)
            .finish_non_exhaustive()
    }
}

/// A line of the results, the sections flattened.
#[derive(Clone, Copy)]
enum Line {
    Heading(usize),
    Row(usize, usize),
    Waiting,
    Problem(usize),
}

/// A field that finds, its results under it: in sections or flat, the arrows moving through them,
/// Enter choosing one, Escape leaving with the focus back where it was. A result has a title, and
/// maybe a line under it (where it is, the text it was found in); what matched is in bold.
///
/// It finds nothing itself: its owner hears what is typed ([`SearchListEvent::Query`]) and gives
/// the results, a section's coming later ([`SearchListSection::waiting`]), or not
/// ([`SearchListSection::problem`]), and hears which is chosen ([`SearchListEvent::Confirm`]).
/// How many there are is said under them and to assistive technology as it changes, and so is
/// the result the arrows are on. The field is a combo box; its results a list box drawn only as
/// far as they show.
///
/// Where it lives is its owner's: its results right under the field, inside a
/// [`Popover`](crate::Popover) (a picker), or [`hanging`](Self::hanging) from a field that stays
/// in sight (the title bar's command palette).
#[derive(IntoElement)]
pub struct SearchList {
    style: StyleRefinement,
    id: ElementId,
    state: Entity<SearchListState>,
    labels: SearchListLabels,
    sections: Vec<SearchListSection>,
    empty: Option<Draw>,
    status: SharedString,
    trailing: Option<AnyElement>,
    hanging: bool,
    max_rows: u16,
}

impl std::fmt::Debug for SearchList {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SearchList")
            .field("id", &self.id)
            .field("sections", &self.sections.len())
            .finish_non_exhaustive()
    }
}

impl SearchList {
    /// The list of `state`.
    pub fn new(id: impl Into<ElementId>, state: &Entity<SearchListState>, labels: SearchListLabels) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            state: state.clone(),
            labels,
            sections: Vec::new(),
            empty: None,
            status: SharedString::default(),
            trailing: None,
            hanging: false,
            max_rows: MAX_ROWS,
        }
    }

    /// Adds a section of results; repeat for several, in order.
    #[must_use]
    pub fn section(mut self, section: SearchListSection) -> Self {
        self.sections.push(section);
        self
    }

    /// Adds results with no heading, after the sections: a flat list.
    #[must_use]
    pub fn rows(mut self, rows: impl IntoIterator<Item = SearchListRow>) -> Self {
        let id = ElementId::Name(format!("{}-rows-{}", self.id, self.sections.len()).into());
        self.sections.push(
            rows.into_iter()
                .fold(SearchListSection::new(id), SearchListSection::row),
        );
        self
    }

    /// What shows above the results, its owner's to give when nothing matches: an
    /// [`Empty`](crate::Empty), the actions that are left under it.
    #[must_use]
    pub fn empty<E: IntoElement>(mut self, empty: impl Fn(&mut Window, &mut App) -> E + 'static) -> Self {
        self.empty = Some(Rc::new(move |window, cx| empty(window, cx).into_any_element()));
        self
    }

    /// How many results there are, in words, under them and said as it changes: "10 results".
    #[must_use]
    pub fn status(mut self, status: impl Into<SharedString>) -> Self {
        self.status = status.into();
        self
    }

    /// What sits at the field's end: the keys that reach it, a [`Kbd`].
    #[must_use]
    pub fn trailing(mut self, trailing: impl IntoElement) -> Self {
        self.trailing = Some(trailing.into_any_element());
        self
    }

    /// Its results hang under the field, over what is below, while they are open: for a field
    /// that stays in sight (the title bar's).
    #[must_use]
    pub fn hanging(mut self) -> Self {
        self.hanging = true;
        self
    }

    /// How many two-line rows show before the results scroll: 10 unless told.
    #[must_use]
    pub fn max_rows(mut self, rows: u16) -> Self {
        self.max_rows = rows;
        self
    }
}

/// `text` with `matches` in the primary colour and bold.
fn highlighted(text: SharedString, matches: &[Range<usize>], cx: &App) -> StyledText {
    let style = HighlightStyle {
        color: Some(cx.theme().primary),
        font_weight: Some(FontWeight::SEMIBOLD),
        ..HighlightStyle::default()
    };
    let matches = matches
        .iter()
        .filter(|range| {
            range.end <= text.len() && text.is_char_boundary(range.start) && text.is_char_boundary(range.end)
        })
        .map(|range| (range.clone(), style))
        .collect::<Vec<_>>();
    StyledText::new(text).with_highlights(matches)
}

/// The sections, flattened into lines.
fn lines(sections: &[SearchListSection]) -> Vec<Line> {
    let mut lines = Vec::new();
    for (at, section) in sections.iter().enumerate() {
        if section.has_heading() {
            lines.push(Line::Heading(at));
        }
        lines.extend((0..section.rows.len()).map(|row| Line::Row(at, row)));
        if let Some((_, waiting)) = section.waiting {
            lines.extend((0..waiting).map(|_| Line::Waiting));
        }
        if section.problem.is_some() {
            lines.push(Line::Problem(at));
        }
    }
    lines
}

/// A line's height: a heading or a result without a line under it on one line, the
/// rest on two.
fn height(line: Line, sections: &[SearchListSection], window: &Window, cx: &App) -> Pixels {
    let row = match line {
        Line::Heading(_) => Row::OneLine,
        Line::Row(section, row) => sections[section].rows[row].height(),
        Line::Waiting | Line::Problem(_) => Row::TwoLines,
    };
    cx.density().row_height(row).to_pixels(window.rem_size())
}

/// What is said of the result the arrows are on (`selected`, among `options`, the places of the
/// results among the `lines`): its name and place, "Go to the agents, 2 of 3".
fn current(
    sections: &[SearchListSection],
    lines: &[Line],
    options: &[usize],
    selected: Option<usize>,
    labels: &SearchListLabels,
) -> Option<SharedString> {
    let at = selected?;
    let Line::Row(section, row) = *lines.get(*options.get(at)?)? else {
        return None;
    };
    let row = sections.get(section)?.rows.get(row)?;
    Some(format!("{}, {}", row.label, (labels.position)(at + 1, options.len())).into())
}

/// A section's heading, its count, and what it waits for.
fn heading_line(section: &SearchListSection, cx: &App) -> AnyElement {
    let muted = cx.theme().muted_foreground;
    let id = &section.id;
    div()
        .id((id.clone(), "title"))
        .w_full()
        .h(cx.density().row_height(Row::OneLine))
        .flex()
        .items_end()
        .gap(Space::Xs)
        .px(Space::Sm)
        .pb(Space::Xxs)
        .children(section.title.clone().map(|title| {
            Label::new(title)
                .id((id.clone(), "name"))
                .typography(Typography::Xs)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(muted)
        }))
        .children(section.count.clone().map(|count| {
            Label::new(count)
                .id((id.clone(), "count"))
                .typography(Typography::Xs)
                .text_color(muted)
        }))
        .child(div().flex_1())
        .children(section.waiting.as_ref().map(|(text, _)| {
            div()
                .flex()
                .items_center()
                .gap(Space::Xs)
                .child(Spinner::new((id.clone(), "spinner"), text.clone()))
                .child(Label::secondary(text.clone()).id((id.clone(), "waiting")))
        }))
        .into_any_element()
}

/// One result, its place among them `position` of `count`.
#[expect(clippy::too_many_arguments, reason = "a row's place, look and click, read together")]
fn row_line(
    id: &ElementId,
    row: &SearchListRow,
    position: usize,
    count: usize,
    selected: bool,
    state: &Entity<SearchListState>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let muted = cx.theme().muted_foreground;
    let title = div().min_w_0().truncate().typography(Typography::Sm).child(highlighted(
        row.title.clone(),
        &row.title_matches,
        cx,
    ));
    let detail = row.detail.clone().map(|detail| {
        div()
            .min_w_0()
            .flex()
            .items_center()
            .gap(Space::Xs)
            .text_color(muted)
            .typography(Typography::Sm)
            .children(row.detail_icon.map(|icon| Icon::new(icon).flex_shrink_0()))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(highlighted(detail, &row.detail_matches, cx)),
            )
    });
    let trailing = match (&row.waiting, &row.shortcut) {
        (Some(text), _) => Some(
            div()
                .flex()
                .items_center()
                .gap(Space::Xs)
                .child(Spinner::new((id.clone(), "spinner"), text.clone()))
                .child(Label::secondary(text.clone()).id((id.clone(), "waiting")))
                .into_any_element(),
        ),
        (None, Some(keys)) => Some(Kbd::new((id.clone(), "keys"), keys.clone()).into_any_element()),
        (None, None) => None,
    };
    let state = state.clone();
    let item = Item::new(id.clone())
        .size(ItemSize::Xs)
        .option()
        .selected(selected)
        .label(row.label.clone())
        .title_element(title)
        .when_some(detail, Item::description_element)
        .when_some(row.media.as_ref(), |item, media| item.media(media(window, cx)))
        .when_some(trailing, Item::value_element)
        .on_click(move |_, _, cx| {
            state.update(cx, |state, cx| {
                state.confirm(Some(position - 1), cx);
            });
        });
    div()
        .w_full()
        .h(cx.density().row_height(row.height()))
        .flex()
        .items_center()
        .child(ListOption::position(item, position, count).flex_1())
        .into_any_element()
}

/// An outline of a result that is coming.
fn waiting_line(id: &ElementId, cx: &App) -> AnyElement {
    div()
        .w_full()
        .h(cx.density().row_height(Row::TwoLines))
        .flex()
        .items_center()
        .gap(Space::Sm)
        .px(Space::Sm)
        .child(
            Skeleton::block()
                .id((id.clone(), "mark"))
                .size(Typography::Md.line_height()),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(Space::Xs)
                .child(
                    Skeleton::text(Typography::Sm)
                        .id((id.clone(), "title"))
                        .w(Width::Dock.rems()),
                )
                .child(
                    Skeleton::text(Typography::Sm)
                        .id((id.clone(), "detail"))
                        .w(Width::RowSummary.rems()),
                ),
        )
        .into_any_element()
}

/// What a section could not get, and its button to try again.
fn problem_line(id: &ElementId, problem: &Problem, cx: &App) -> AnyElement {
    let on_retry = problem.on_retry.clone();
    div()
        .id(id.clone())
        .test_support()
        .role(Role::Alert)
        .aria_label(problem.message.clone())
        .w_full()
        .h(cx.density().row_height(Row::TwoLines))
        .flex()
        .items_center()
        .gap(Space::Sm)
        .px(Space::Sm)
        .child(
            Icon::new(IconName::CircleX)
                .text_color(cx.theme().danger)
                .flex_shrink_0(),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(cx.theme().danger)
                .typography(Typography::Sm)
                .line_clamp(2)
                .child(problem.message.clone()),
        )
        .child(
            Button::new((id.clone(), "retry"), problem.retry.clone())
                .leading_icon(IconName::RefreshCw)
                .variant(ButtonVariant::Outline)
                .size(ControlSize::Sm)
                .on_click(move |_, window, cx| on_retry(window, cx)),
        )
        .into_any_element()
}

impl SearchList {
    /// The results as a list box, drawn only as far as they show: as tall as they are, up to
    /// `max_rows` two-line rows.
    #[expect(
        clippy::too_many_arguments,
        reason = "what the results are and where the arrows are, read together"
    )]
    fn list(
        &self,
        sections: &Rc<Vec<SearchListSection>>,
        lines: &Rc<[Line]>,
        options: &Rc<[usize]>,
        selected: Option<usize>,
        scroll: &ListScroll,
        window: &Window,
        cx: &App,
    ) -> ListBox {
        let height: Pixels = lines.iter().map(|line| height(*line, sections, window, cx)).sum();
        let most = cx
            .density()
            .rows_height(Row::TwoLines, self.max_rows)
            .to_pixels(window.rem_size());
        let state = self.state.clone();
        let (sections, lines, all) = (sections.clone(), lines.clone(), options.clone());
        let list_id = self.id.clone();
        ListBox::new((self.id.clone(), "results"), self.labels.results.clone())
            .rows(lines.len(), move |at, window, cx| {
                let line_id = ElementId::Name(format!("{list_id}-line-{at}").into());
                match lines[at] {
                    Line::Heading(section) => heading_line(&sections[section], cx),
                    Line::Row(section, row) => {
                        let option = all.binary_search(&at).unwrap_or_default();
                        let section = &sections[section];
                        row_line(
                            // Named by its section and label: the same as results come and go.
                            &ElementId::Name(format!("{}-{}", section.id, section.rows[row].label).into()),
                            &section.rows[row],
                            option + 1,
                            all.len(),
                            selected == Some(option),
                            &state,
                            window,
                            cx,
                        )
                    }
                    Line::Waiting => waiting_line(&line_id, cx),
                    Line::Problem(section) => match &sections[section].problem {
                        Some(problem) => problem_line(&line_id, problem, cx),
                        None => div().into_any_element(),
                    },
                }
            })
            .options(options.clone())
            .selected(selected)
            .track_scroll(scroll)
            .h(height.min(most))
    }

    /// How many there are, said as it changes, and the result the arrows are on, said only.
    fn footer(&self, current: Option<SharedString>, cx: &App) -> impl IntoElement {
        div()
            .child(
                div()
                    .mt(Space::Xs)
                    .pt(Space::Xs)
                    .px(Space::Sm)
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(
                        LiveRegion::new((self.id.clone(), "status"), self.status.clone())
                            .text_color(cx.theme().muted_foreground)
                            .typography(Typography::Sm),
                    ),
            )
            .child(
                LiveRegion::new((self.id.clone(), "current"), current.unwrap_or_default())
                    .absolute()
                    .size_0()
                    .overflow_hidden(),
            )
    }
}

impl RenderOnce for SearchList {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        let id = self.id.clone();
        let sections = Rc::new(std::mem::take(&mut self.sections));
        let lines: Rc<[Line]> = lines(&sections).into();
        let options: Rc<[usize]> = lines
            .iter()
            .enumerate()
            .filter_map(|(at, line)| matches!(line, Line::Row(..)).then_some(at))
            .collect();
        let count = options.len();
        // The results as they draw: the arrows stay among them.
        self.state.update(cx, |state, _| state.options = count);
        let (open, selected, input, scroll) = {
            let state = self.state.read(cx);
            (state.open, state.selected(), state.input.clone(), state.scroll.clone())
        };
        // What the arrows are on, said as they move: its name and place.
        let current = current(&sections, &lines, &options, selected, &self.labels);

        let field = Input::new((id.clone(), "field"), &input, self.labels.field.clone())
            .role(Role::ComboBox)
            .leading_icon(IconName::Search)
            .size(ControlSize::Sm)
            .w_full()
            .when_some(self.trailing.take(), Input::trailing);

        let results = (open || !self.hanging).then(|| {
            let list = self.list(&sections, &lines, &options, selected, &scroll, window, cx);
            let empty = self.empty.as_ref().map(|empty| empty(window, cx));
            let results = div()
                .id((id.clone(), "popup"))
                .flex()
                .flex_col()
                .children(empty)
                .when(!lines.is_empty(), |popup| popup.child(list))
                .child(self.footer(current, cx));
            if self.hanging {
                deferred(
                    results
                        .occlude()
                        .absolute()
                        .top_full()
                        .left_0()
                        .right_0()
                        .mt(Space::Xs)
                        .p(Space::Xs)
                        .popover_style(cx),
                )
                .with_priority(1)
                .into_any_element()
            } else {
                results.mt(Space::Xs).into_any_element()
            }
        });

        let (up, down, enter, escape) = (
            self.state.clone(),
            self.state.clone(),
            self.state.clone(),
            self.state.clone(),
        );
        div()
            .id(id.clone())
            .test_support()
            .relative()
            .flex()
            .flex_col()
            // The results take the arrows, Enter and Escape before the field.
            .capture_action(move |_: &MoveUp, _, cx| {
                if up.update(cx, |state, cx| state.step(-1, cx)) {
                    cx.stop_propagation();
                }
            })
            .capture_action(move |_: &MoveDown, _, cx| {
                if down.update(cx, |state, cx| state.step(1, cx)) {
                    cx.stop_propagation();
                }
            })
            .capture_action(move |_: &Enter, _, cx| {
                if enter.update(cx, |state, cx| state.confirm(None, cx)) {
                    cx.stop_propagation();
                }
            })
            .capture_action(move |_: &Escape, window, cx| {
                escape.update(cx, |state, cx| state.dismiss(window, cx));
                cx.stop_propagation();
            })
            .child(field)
            .children(results)
            .refine_style(&style)
    }
}

impl Styled for SearchList {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels() -> SearchListLabels {
        SearchListLabels {
            field: "Search".into(),
            results: "Results".into(),
            position: Rc::new(|at, count| format!("{at} of {count}").into()),
        }
    }

    fn sections() -> Vec<SearchListSection> {
        vec![
            SearchListSection::new("commands")
                .title("Commands")
                .row(SearchListRow::new("Go to the inbox"))
                .row(SearchListRow::new("Go to the agents")),
            SearchListSection::new("github")
                .title("GitHub")
                .waiting("Searching GitHub…", 2),
            SearchListSection::new("flat").row(SearchListRow::new("Fix").label("podman#30495, Fix")),
        ]
    }

    fn options(lines: &[Line]) -> Vec<usize> {
        lines
            .iter()
            .enumerate()
            .filter_map(|(at, line)| matches!(line, Line::Row(..)).then_some(at))
            .collect()
    }

    #[test]
    fn headings_and_outlines_are_lines_but_not_results() {
        let sections = sections();
        let lines = lines(&sections);
        // Commands and its two; GitHub and its two outlines; the untitled one's one, no heading.
        assert_eq!(lines.len(), 7);
        assert_eq!(options(&lines).len(), 3);
        assert!(
            matches!(lines[6], Line::Row(2, 0)),
            "an untitled section has no heading"
        );
    }

    #[test]
    fn the_result_the_arrows_are_on_is_said_by_name_and_place() {
        let sections = sections();
        let lines = lines(&sections);
        let options = options(&lines);
        let said = |at| current(&sections, &lines, &options, at, &labels());
        assert_eq!(said(Some(1)).as_deref(), Some("Go to the agents, 2 of 3"));
        assert_eq!(
            said(Some(2)).as_deref(),
            Some("podman#30495, Fix, 3 of 3"),
            "its label when it has one"
        );
        assert_eq!(said(None), None);
        assert_eq!(said(Some(7)), None, "past the end: nothing");
    }
}
