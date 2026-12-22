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
    AnyElement, App, AvailableSpace, Bounds, Context, Div, Element, ElementId, Entity, EventEmitter, FocusHandle,
    FontWeight, GlobalElementId, HighlightStyle, InspectorElementId, Keystroke, LayoutId, Pixels, Rems, Role,
    SharedString, Size, Stateful, Style, StyledText, Subscription, TestSupportExt as _, WeakFocusHandle, Window,
    deferred, div, relative,
};

use crate::tokens::{ActiveDensity as _, ControlSize, Radius, Row, Space, Typography, TypographyExt as _, Width};
use crate::{
    Button, ButtonVariant, Cut, Icon, IconName, IconSize, Input, Item, ItemSize, Kbd, Label, ListBox, ListOption,
    ListScroll, Skeleton, Spinner,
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
    /// The text in the field changed (typed, set, emptied): what to find.
    Query(SharedString),
    /// A result was chosen (Enter, a click): its place among the results, in order, from 0.
    Confirm(usize),
    /// The field was left with Escape (or [`SearchListState::dismiss`]): the results closed, the
    /// field empty, the focus back where it was before [`SearchListState::focus`]. Not told when
    /// its owner hands the focus elsewhere ([`SearchListState::dismiss_to`]).
    Dismiss,
}

/// What the arrows can be on: a result (its place among the results), or a section's Try
/// again. Each on its line of the list.
#[derive(Clone)]
enum Target {
    Result { line: usize, at: usize },
    Retry { line: usize, press: Press },
}

impl Target {
    fn line(&self) -> usize {
        match self {
            Self::Result { line, .. } | Self::Retry { line, .. } => *line,
        }
    }
}

/// The field of a [`SearchList`]: what is typed in it, whether its results are open, what the
/// arrows are on, and where the focus was before it.
///
/// Its results open as the field takes the focus or its text changes, and close as the focus
/// leaves the list (the focus stays where it went) or with Escape. The first Escape empties a
/// field that is not; the next leaves, the focus back where it was before it came in, by
/// [`focus`](Self::focus) (the keys) or a press on the field. A choice that opens something
/// closes it with the focus handed there ([`dismiss_to`](Self::dismiss_to)).
pub struct SearchListState {
    input: Entity<InputState>,
    /// The whole list's: its results and their buttons are within, the field too.
    root: FocusHandle,
    open: bool,
    /// What the arrows are on, among the targets.
    cursor: Option<usize>,
    /// What the arrows go through, as the list last drew.
    targets: Rc<[Target]>,
    /// Whether the result the arrows are on is said: once they moved, not while typing.
    announce: bool,
    /// The results just opened, nothing typed or chosen yet: the arrows go to the checked
    /// result (a picker's current choice) as the list draws, or stay on the first.
    land: bool,
    back: Option<WeakFocusHandle>,
    scroll: ListScroll,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SearchListEvent> for SearchListState {}

impl std::fmt::Debug for SearchListState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SearchListState")
            .field("open", &self.open)
            .field("cursor", &self.cursor)
            .finish_non_exhaustive()
    }
}

impl SearchListState {
    /// An empty field, showing `placeholder`.
    pub fn new(placeholder: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let placeholder = placeholder.into();
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let root = cx.focus_handle();
        let subscription = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _, cx| match event {
            InputEvent::Change => {
                this.open = true;
                this.changed(cx);
            }
            InputEvent::Focus => {
                this.open = true;
                this.opening();
                cx.notify();
            }
            InputEvent::Blur | InputEvent::PressEnter { .. } => {}
        });
        // A press on the list itself, not on a result or a button: the field keeps the keys.
        let inside = cx.on_focus(&root, window, |this, window, cx| {
            this.input.update(cx, |input, cx| input.focus(window, cx));
        });
        // Its results close as the focus leaves the list (a Try again keeps them); the focus
        // stays where it went.
        let left = cx.on_focus_out(&root, window, |this, _, window, cx| {
            // Told while the frame is drawn, when a change does not ask for another: closed
            // right after it, so the results go at once, unless the focus came back.
            let root = this.root.clone();
            cx.defer_in(window, move |this, window, cx| {
                if root.contains_focused(window, cx) {
                    return;
                }
                this.open = false;
                this.back = None;
                cx.notify();
            });
        });
        Self {
            input,
            root,
            open: false,
            cursor: None,
            targets: Rc::from([]),
            announce: false,
            land: false,
            back: None,
            scroll: ListScroll::new(),
            _subscriptions: vec![subscription, inside, left],
        }
    }

    /// The results open: the arrows where they were, or, first, on the checked result.
    fn opening(&mut self) {
        if self.cursor.is_none() {
            self.cursor = Some(0);
            self.land = true;
        }
    }

    /// The text changed: the arrows back on the first result, its owner told.
    fn changed(&mut self, cx: &mut Context<Self>) {
        self.cursor = Some(0);
        self.land = false;
        self.announce = false;
        self.scroll.reveal(0);
        cx.emit(SearchListEvent::Query(self.query(cx)));
        cx.notify();
    }

    /// Puts the focus in the field, its results open; Escape brings it back where it is now.
    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.coming_in(window, cx);
        self.input.update(cx, |input, cx| input.focus(window, cx));
        self.open = true;
        self.opening();
        cx.notify();
    }

    /// The focus is about to come in (the keys, a press): where it is now is where Escape brings
    /// it back, unless it is already in.
    fn coming_in(&mut self, window: &Window, cx: &App) {
        if !self.root.contains_focused(window, cx) {
            self.back = window.focused(cx).map(|now| now.downgrade());
        }
    }

    /// The focus handle of the field.
    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }

    /// What is typed.
    pub fn query(&self, cx: &App) -> SharedString {
        self.input.read(cx).value().clone()
    }

    /// Replaces what is typed (a pasted link the app puts there): its owner hears of it.
    pub fn set_query(&mut self, text: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.into();
        self.input.update(cx, |input, cx| input.set_value(text, window, cx));
        self.changed(cx);
    }

    /// Whether its results are open: a [`SearchList::hanging`] draws them only then.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The target the arrows are on, kept among those drawn.
    fn current(&self) -> Option<(usize, &Target)> {
        let last = self.targets.len().checked_sub(1)?;
        let at = self.cursor?.min(last);
        Some((at, &self.targets[at]))
    }

    /// The result the arrows are on, by its place among the results; none when they are on a
    /// Try again.
    #[must_use]
    pub fn selected(&self) -> Option<usize> {
        match self.current()?.1 {
            Target::Result { at, .. } => Some(*at),
            Target::Retry { .. } => None,
        }
    }

    /// Opens or closes its results, whatever the focus.
    #[doc(hidden)]
    pub fn set_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.open == open {
            return;
        }
        self.open = open;
        if open {
            self.opening();
        }
        cx.notify();
    }

    /// Puts the arrows on the result at `at`, its place among the results.
    pub fn select(&mut self, at: usize, cx: &mut Context<Self>) {
        let found = self
            .targets
            .iter()
            .position(|target| matches!(target, Target::Result { at: result, .. } if *result == at));
        // Before the list drew: on the result's place, put right as it draws.
        let cursor = found.unwrap_or(at);
        self.land = false;
        if self.cursor == Some(cursor) {
            return;
        }
        self.cursor = Some(cursor);
        if let Some(target) = self.targets.get(cursor) {
            self.scroll.reveal(target.line());
        }
        cx.notify();
    }

    /// What the list drew: the arrows stay among its targets, on `checked` if the results just
    /// opened.
    fn drew(&mut self, targets: Rc<[Target]>, checked: Option<usize>) {
        self.targets = targets;
        if std::mem::take(&mut self.land)
            && let Some(at) = checked
        {
            self.cursor = Some(at);
            self.scroll.reveal(self.targets[at].line());
        }
    }

    /// Moves the arrows by `by`, opening the results if they were closed.
    fn step(&mut self, by: isize, cx: &mut Context<Self>) -> bool {
        let Some(last) = self.targets.len().checked_sub(1) else {
            return false;
        };
        let to = match self.current() {
            Some((at, _)) if self.open => at.saturating_add_signed(by).min(last),
            // Closed, the first press opens them where the arrows were.
            Some((at, _)) => at,
            None => 0,
        };
        self.open = true;
        self.cursor = Some(to);
        self.announce = true;
        self.scroll.reveal(self.targets[to].line());
        cx.notify();
        true
    }

    /// Chooses what the arrows are on while the results are open: a result, or a Try again.
    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.open {
            return false;
        }
        match self.current().map(|(_, target)| target.clone()) {
            Some(Target::Result { at, .. }) => cx.emit(SearchListEvent::Confirm(at)),
            Some(Target::Retry { press, .. }) => press(window, cx),
            None => return false,
        }
        true
    }

    /// Escape: empties the field first, then leaves; or leaves at once.
    fn escape(&mut self, leaves: bool, window: &mut Window, cx: &mut Context<Self>) {
        if leaves || self.query(cx).is_empty() {
            self.dismiss(window, cx);
        } else {
            self.input.update(cx, |input, cx| input.set_value("", window, cx));
            self.changed(cx);
        }
    }

    /// Closes its results, empties the field and brings the focus back where it was before
    /// [`focus`](Self::focus).
    pub fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let back = self.back.take().and_then(|back| back.upgrade());
        self.reset(window, cx);
        if let Some(back) = back {
            window.focus(&back, cx);
        }
        cx.emit(SearchListEvent::Dismiss);
        cx.notify();
    }

    /// Closes its results and empties the field, as [`dismiss`](Self::dismiss) does, but hands
    /// the focus to `focus` rather than back where it was: a choice that opens something (an
    /// item's composer, a tab) gives it the keys. Its owner, who closes it, is not told
    /// [`SearchListEvent::Dismiss`]; Escape and a click elsewhere still behave as before.
    ///
    /// For a list its owner closes itself, as the [`CommandPalette`](crate::CommandPalette)'s; a
    /// picker in a popover ([`SessionSetting::search`](crate::SessionSetting::search)) closes
    /// through its popover, which brings the focus back to its button.
    pub fn dismiss_to(&mut self, focus: &FocusHandle, window: &mut Window, cx: &mut Context<Self>) {
        self.back = None;
        self.reset(window, cx);
        window.focus(focus, cx);
    }

    /// Back as it was before it was used, whatever closed it (a choice, a click elsewhere): its
    /// results closed, the field empty (its owner told, to find everything again), the arrows
    /// to go to the checked result as it next opens. The focus stays where it is.
    pub fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = false;
        self.cursor = None;
        self.land = false;
        self.announce = false;
        if !self.query(cx).is_empty() {
            self.input.update(cx, |input, cx| input.set_value("", window, cx));
            cx.emit(SearchListEvent::Query(SharedString::default()));
        }
        cx.notify();
    }
}

/// One result of a [`SearchList`]: what it is (a mark or an icon), a title, maybe a line under it
/// (where it is, what it says), and the text that matched, highlighted in both. An action ("Clone
/// containers/podman", "Search GitHub for …") is a result like any other.
pub struct SearchListRow {
    label: SharedString,
    prefix: Option<SharedString>,
    title: SharedString,
    title_matches: Vec<Range<usize>>,
    detail: Option<SharedString>,
    detail_matches: Vec<Range<usize>>,
    detail_icon: Option<IconName>,
    detail_cut: Cut,
    inline: bool,
    media: Option<Draw>,
    shortcut: Option<Keystroke>,
    waiting: Option<SharedString>,
    checked: bool,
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
            prefix: None,
            title,
            title_matches: Vec::new(),
            detail: None,
            detail_matches: Vec::new(),
            detail_icon: None,
            detail_cut: Cut::End,
            inline: false,
            media: None,
            shortcut: None,
            waiting: None,
            checked: false,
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

    /// Where its detail is cut when too long: at its end, unless told otherwise; in its middle
    /// for a path, whose start and end tell it apart.
    #[must_use]
    pub fn detail_cut(mut self, cut: Cut) -> Self {
        self.detail_cut = cut;
        self
    }

    /// A word before its title, dimmed: what choosing it does ("Clone", before the `owner/name`
    /// it clones). Its name starts with it too, unless given one.
    #[must_use]
    pub fn prefix(mut self, prefix: impl Into<SharedString>) -> Self {
        let prefix = prefix.into();
        if self.label == self.title {
            self.label = format!("{prefix} {}", self.title).into();
        }
        self.prefix = Some(prefix);
        self
    }

    /// Its detail on its title's line, after it and dimmed, rather than under it: one line, so
    /// twice as many show (a picker's clones, each with its path). The title stays whole as long
    /// as it can; the detail gives way first.
    #[must_use]
    pub fn inline(mut self) -> Self {
        self.inline = true;
        self
    }

    /// What it is, before it: an [`ItemMark`](crate::ItemMark), a source's mark. It sits in the
    /// same room as an [`icon`](Self::icon), centred, so the titles of a list line up: the room
    /// holds an item's mark and the corner its source overhangs. Wider (a mark beside its
    /// item's icon, an avatar), the room grows with it and pushes its title, never under it.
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

    /// Whether it is the current one, a check at its end: a picker's choice. Its
    /// [`label`](Self::label) says so too.
    #[must_use]
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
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
        if self.detail.is_some() && !self.inline {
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
    /// at its start when it has no title or count, and `rows` outlines of results under it.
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
    escape_leaves: bool,
    within: Option<Pixels>,
    hint: Option<SharedString>,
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
            escape_leaves: false,
            within: None,
            hint: None,
        }
    }

    /// Adds a section of results; repeat for several, in order.
    #[must_use]
    pub fn section(mut self, section: SearchListSection) -> Self {
        self.sections.push(section);
        self
    }

    /// Adds results with no heading, after what was added before: a flat list.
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

    /// What the keys do and where it searches, at the end of the count's line: "Type to search
    /// GitHub too · ↑↓ to move · Enter to pick · Esc to close". Seen, not said as it changes.
    #[must_use]
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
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

    /// Escape leaves at once, the field emptied with it, rather than empty the field first: a
    /// picker in a popover, where what was typed goes with it, as every popup closes on Escape.
    #[must_use]
    pub fn escape_leaves(mut self) -> Self {
        self.escape_leaves = true;
        self
    }

    /// The most it may be tall, its field and count included: the room its popover has on the
    /// side it opens. Its results give up what does not fit, and scroll. Hanging, it measures its
    /// own room.
    #[must_use]
    pub fn within(mut self, room: Pixels) -> Self {
        self.within = Some(room);
        self
    }

    /// How many two-line rows show before the results scroll: 10 unless told.
    #[must_use]
    pub fn max_rows(mut self, rows: u16) -> Self {
        self.max_rows = rows;
        self
    }
}

/// Which of `targets` is checked, the first: a picker's current choice.
fn checked_target(sections: &[SearchListSection], lines: &[Line], targets: &[Target]) -> Option<usize> {
    targets
        .iter()
        .position(|target| match (target, lines.get(target.line())) {
            (Target::Result { .. }, Some(Line::Row(section, row))) => sections[*section].rows[*row].checked,
            _ => false,
        })
}

/// `text` on one line, as a row draws it, with `matches` where they are then: over several lines
/// (a description, a comment), each run of spaces and line breaks is one space.
fn one_line(text: SharedString, matches: Vec<Range<usize>>) -> (SharedString, Vec<Range<usize>>) {
    if !text.contains(['\n', '\r']) {
        return (text, matches);
    }
    let mut line = String::with_capacity(text.len());
    // Where each byte of `text` is in `line`, and its end.
    let mut places = Vec::with_capacity(text.len() + 1);
    for letter in text.chars() {
        places.extend(std::iter::repeat_n(line.len(), letter.len_utf8()));
        if !letter.is_whitespace() {
            line.push(letter);
        } else if !line.ends_with(' ') {
            line.push(' ');
        }
    }
    places.push(line.len());
    let matches = matches
        .into_iter()
        .map(|range| places[range.start]..places[range.end])
        .collect();
    (line.into(), matches)
}

/// `text` on one line, with `matches` in the primary colour and bold.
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
        .cloned()
        .collect();
    let (text, matches) = one_line(text, matches);
    StyledText::new(text).with_highlights(matches.into_iter().map(|range| (range, style)).collect::<Vec<_>>())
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

/// What the arrows go through, in order: the results, and the Try again of a section that
/// failed. Its press puts the focus back in `field`, the keys with it.
fn targets(sections: &[SearchListSection], lines: &[Line], field: Option<&FocusHandle>) -> Vec<Target> {
    let mut results = 0;
    lines
        .iter()
        .enumerate()
        .filter_map(|(line, kind)| match *kind {
            Line::Row(..) => {
                results += 1;
                Some(Target::Result { line, at: results - 1 })
            }
            Line::Problem(section) => {
                let on_retry = sections.get(section)?.problem.as_ref()?.on_retry.clone();
                let field = field.cloned();
                let press: Press = Rc::new(move |window, cx| {
                    on_retry(window, cx);
                    if let Some(field) = &field {
                        window.focus(field, cx);
                    }
                });
                Some(Target::Retry { line, press })
            }
            Line::Heading(_) | Line::Waiting => None,
        })
        .collect()
}

/// What is said of the target the arrows are on (`cursor`, among `targets`): its name and
/// place, "Go to the agents, 2 of 3", or a failed section's message and its Try again.
fn said(
    sections: &[SearchListSection],
    lines: &[Line],
    targets: &[Target],
    cursor: Option<usize>,
    labels: &SearchListLabels,
) -> Option<SharedString> {
    let at = cursor?;
    let name = match *lines.get(targets.get(at)?.line())? {
        Line::Row(section, row) => sections.get(section)?.rows.get(row)?.label.clone(),
        Line::Problem(section) => {
            let problem = sections.get(section)?.problem.as_ref()?;
            format!("{}, {}", problem.message, problem.retry).into()
        }
        Line::Heading(_) | Line::Waiting => return None,
    };
    Some(format!("{name}, {}", (labels.position)(at + 1, targets.len())).into())
}

/// A heading's line, `id` its name: what heads results, or a select's options while they come.
pub(crate) fn heading_row(id: ElementId, cx: &App) -> Stateful<Div> {
    div()
        .id(id)
        .w_full()
        .h(cx.density().row_height(Row::OneLine))
        .flex()
        .items_end()
        .gap(Space::Xs)
        .px(Space::Sm)
        .pb(Space::Xxs)
}

/// [`waiting_note`] as a row of its own, `id`, said to assistive technology as it shows: a status
/// named by `text`.
pub(crate) fn waiting_status(id: ElementId, text: &SharedString) -> impl IntoElement + Styled + use<> {
    waiting_note(&id, text)
        .id(id)
        .test_support()
        .role(Role::Status)
        .aria_label(text.clone())
}

/// What is waited for, `text` with a spinner before it, muted: its parts' names start with `id`.
/// Narrower than its text, the text is cut with an ellipsis, as a list's options are, the
/// spinner whole.
pub(crate) fn waiting_note(id: &ElementId, text: &SharedString) -> Div {
    div()
        .flex()
        .items_center()
        .gap(Space::Xs)
        .min_w_0()
        .child(
            div()
                .flex_shrink_0()
                .child(Spinner::new((id.clone(), "spinner"), text.clone())),
        )
        .child(
            Label::secondary(text.clone())
                .id((id.clone(), "waiting"))
                .min_w_0()
                .truncate(),
        )
}

/// A section's heading, its count, and what it waits for.
fn heading_line(section: &SearchListSection, cx: &App) -> AnyElement {
    let muted = cx.theme().muted_foreground;
    let id = &section.id;
    heading_row((id.clone(), "title").into(), cx)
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
        .when(section.title.is_some() || section.count.is_some(), |heading| {
            heading.child(div().flex_1())
        })
        .children(section.waiting.as_ref().map(|(text, _)| waiting_note(id, text)))
        .into_any_element()
}

/// Where an option is among what the arrows go through, and whether they are on it.
#[derive(Clone, Copy)]
struct Place {
    position: usize,
    count: usize,
    selected: bool,
}

/// The room before every title: an icon wide, and the corner an [`ItemMark`](crate::ItemMark)'s
/// source overhangs, so an icon, a source's mark and an item's mark all fit it, centred.
fn leading_room() -> Rems {
    let mut room = IconSize::Md.space().rems();
    room += Space::Xxs.rems();
    room
}

/// One result, the `result`-th, at `place`.
fn row_line(
    id: &ElementId,
    row: &SearchListRow,
    place: Place,
    result: usize,
    state: &Entity<SearchListState>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let muted = cx.theme().muted_foreground;
    let title = Cut::End
        .apply(div().id("title").test_support())
        .typography(Typography::Sm)
        .children(
            row.prefix
                .clone()
                .map(|prefix| div().flex_none().mr(Space::Xs).text_color(muted).child(prefix)),
        )
        .when(row.prefix.is_some(), |title| title.flex().items_center())
        .child(highlighted(row.title.clone(), &row.title_matches, cx));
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
                row.detail_cut
                    .apply(div())
                    .child(highlighted(detail, &row.detail_matches, cx)),
            )
    });
    // Inline, the detail follows the title on its line: the title whole as long as it can be.
    let (title, detail) = if row.inline {
        let title = div()
            .min_w_0()
            .flex()
            .items_center()
            .gap(Space::Sm)
            .child(title.flex_shrink_0().max_w(relative(0.7)))
            .children(detail.map(|detail| detail.flex_1()))
            .into_any_element();
        (title, None)
    } else {
        (title.into_any_element(), detail.map(IntoElement::into_any_element))
    };
    let trailing = match (&row.waiting, row.checked, &row.shortcut) {
        (Some(text), _, _) => Some(waiting_note(id, text).into_any_element()),
        (None, true, _) => Some(
            Icon::new(IconName::Check)
                .text_color(cx.theme().primary)
                .into_any_element(),
        ),
        (None, false, Some(keys)) => Some(Kbd::new((id.clone(), "keys"), keys.clone()).into_any_element()),
        (None, false, None) => None,
    };
    let state = state.clone();
    let item = Item::new(id.clone())
        .size(ItemSize::Xs)
        .option()
        .selected(place.selected)
        .label(row.label.clone())
        .title_element(title)
        .when_some(detail, Item::description_element)
        .when_some(row.media.as_ref(), |item, media| {
            item.media(
                div()
                    .id("leading")
                    .test_support()
                    .flex_shrink_0()
                    .min_w(leading_room())
                    .flex()
                    .justify_center()
                    .child(media(window, cx)),
            )
        })
        .when_some(trailing, Item::value_element)
        .on_click(move |_, _, cx| {
            state.update(cx, |_, cx| cx.emit(SearchListEvent::Confirm(result)));
        });
    div()
        .w_full()
        .h(cx.density().row_height(row.height()))
        .flex()
        .items_center()
        // No wider than its row: a long title truncates.
        .child(
            ListOption::position(item, place.position, place.count)
                .flex_1()
                .min_w_0(),
        )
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

/// What a section could not get, and its button to try again: an option the arrows reach,
/// Enter pressing it.
fn problem_line(id: &ElementId, problem: &Problem, press: &Press, place: Place, cx: &App) -> AnyElement {
    let press = press.clone();
    let theme = cx.theme();
    div()
        .id(id.clone())
        .test_support()
        .role(Role::ListBoxOption)
        .aria_label(SharedString::from(format!("{}, {}", problem.message, problem.retry)))
        .aria_selected(place.selected)
        .aria_position_in_set(place.position)
        .aria_size_of_set(place.count)
        .w_full()
        .h(cx.density().row_height(Row::TwoLines))
        .flex()
        .items_center()
        .gap(Space::Sm)
        .px(Space::Sm)
        .rounded(Radius::Md.get(cx))
        .when(place.selected, |line| line.bg(theme.list_active))
        .child(Icon::new(IconName::CircleX).text_color(theme.danger).flex_shrink_0())
        .child(
            div()
                .id((id.clone(), "message"))
                .role(Role::Alert)
                .aria_label(problem.message.clone())
                .flex_1()
                .min_w_0()
                .text_color(theme.danger)
                .typography(Typography::Sm)
                .line_clamp(2)
                .child(problem.message.clone()),
        )
        .child(
            Button::new((id.clone(), "retry"), problem.retry.clone())
                .leading_icon(IconName::RefreshCw)
                .variant(ButtonVariant::Outline)
                .size(ControlSize::Sm)
                .on_click(move |_, window, cx| press(window, cx)),
        )
        .into_any_element()
}

impl SearchList {
    /// The results as a list box `height` tall, drawn only as far as they show.
    fn list(
        &self,
        sections: &Rc<Vec<SearchListSection>>,
        lines: &Rc<[Line]>,
        targets: &Rc<[Target]>,
        cursor: Option<usize>,
        height: Pixels,
        cx: &App,
    ) -> ListBox {
        let state = self.state.clone();
        let scroll = self.state.read(cx).scroll.clone();
        let options: Rc<[usize]> = targets.iter().map(Target::line).collect();
        let (sections, lines, targets) = (sections.clone(), lines.clone(), targets.clone());
        let list_id = self.id.clone();
        ListBox::new((self.id.clone(), "results"), self.labels.results.clone())
            .rows(lines.len(), move |at, window, cx| {
                let line_id = ElementId::Name(format!("{list_id}-line-{at}").into());
                // Its place among what the arrows go through.
                let place = targets.iter().position(|target| target.line() == at);
                let option = |place: usize| Place {
                    position: place + 1,
                    count: targets.len(),
                    selected: cursor == Some(place),
                };
                let line = match (lines[at], place) {
                    (Line::Heading(section), _) => heading_line(&sections[section], cx),
                    (Line::Row(section, row), Some(place)) => {
                        let Target::Result { at: result, .. } = targets[place] else {
                            return div().into_any_element();
                        };
                        let section = &sections[section];
                        // Named by its section and place: two results may have the same title.
                        let id = ElementId::Name(format!("{}-{row}", section.id).into());
                        row_line(&id, &section.rows[row], option(place), result, &state, window, cx)
                    }
                    (Line::Problem(section), Some(place)) => match (&sections[section].problem, &targets[place]) {
                        (Some(problem), Target::Retry { press, .. }) => {
                            problem_line(&line_id, problem, press, option(place), cx)
                        }
                        _ => div().into_any_element(),
                    },
                    (Line::Waiting, _) => waiting_line(&line_id, cx),
                    _ => div().into_any_element(),
                };
                // Its sides: the room where the list's scrollbar is caught
                // ([`ScrollbarWidth::Reach`](crate::tokens::ScrollbarWidth)) with an item's own,
                // and the same at its start.
                div().px(Space::Xs).child(line).into_any_element()
            })
            .options(options)
            .selected(cursor)
            .track_scroll(&scroll)
            .h(height)
    }

    /// How tall the results are: as tall as their lines, up to `max_rows` two-line rows and to
    /// `room`. Cut short, half a row of the next shows, so there is plainly more under it.
    fn list_height(
        &self,
        sections: &[SearchListSection],
        lines: &[Line],
        room: Pixels,
        window: &Window,
        cx: &App,
    ) -> Pixels {
        let rem = window.rem_size();
        let all: Pixels = lines.iter().map(|line| height(*line, sections, window, cx)).sum();
        let rows = cx.density().rows_height(Row::TwoLines, self.max_rows).to_pixels(rem);
        let most = rows.min(room);
        if all <= most {
            return all;
        }
        let half = cx.density().row_height(Row::TwoLines).to_pixels(rem) / 2.;
        // On a line's edge the cut hides what follows: half a row lower, or higher.
        let mut at = Pixels::ZERO;
        for line in lines {
            let next = at + height(*line, sections, window, cx);
            if next > most {
                break;
            }
            at = next;
        }
        if most - at >= half {
            at + half
        } else if at >= half {
            at - half
        } else {
            most
        }
    }

    /// The results, the empty element over them and the count under them, the list no taller
    /// than `room`.
    #[expect(clippy::too_many_arguments, reason = "what the results are, read together")]
    fn results(
        &self,
        sections: &Rc<Vec<SearchListSection>>,
        lines: &Rc<[Line]>,
        targets: &Rc<[Target]>,
        cursor: Option<usize>,
        current: Option<SharedString>,
        room: Pixels,
        window: &mut Window,
        cx: &mut App,
    ) -> Div {
        let height = self.list_height(sections, lines, room, window, cx);
        let list = self.list(sections, lines, targets, cursor, height, cx);
        let empty = self.empty.as_ref().map(|empty| empty(window, cx));
        // Its lines keep their sides themselves (the room where the list's scrollbar is caught);
        // what is around them, the same.
        div()
            .flex()
            .flex_col()
            .children(empty.map(|empty| div().px(Space::Xs).child(empty)))
            .when(!lines.is_empty(), |popup| popup.child(list))
            .child(div().px(Space::Xs).child(self.footer(current, cx)))
    }

    /// How tall its results may be: all its room but what is not the results, which keeps its
    /// height, and a row at least.
    fn list_room(&self, window: &Window, cx: &App) -> Pixels {
        self.within.map_or(Pixels::MAX, |within| {
            let row = cx.density().row_height(Row::OneLine).to_pixels(window.rem_size());
            (within - chrome(window)).max(row)
        })
    }
}

/// How tall what is not a flat list's results is: the field, the gap under it, the count and its
/// rule.
fn chrome(window: &Window) -> Pixels {
    let rem = window.rem_size();
    let mut tall = ControlSize::Sm.height();
    for part in [
        Space::Xs.rems(),
        Space::Xs.rems(),
        Space::Xs.rems(),
        Typography::Sm.line_height(),
    ] {
        tall += part;
    }
    tall.to_pixels(rem) + Pixels::from(1.)
}

impl SearchList {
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
                    .flex()
                    .justify_between()
                    .gap(Space::Md)
                    .text_color(cx.theme().muted_foreground)
                    .typography(Typography::Sm)
                    .child(LiveRegion::new((self.id.clone(), "status"), self.status.clone()))
                    .children(self.hint.clone().map(|hint| Cut::End.apply(div()).child(hint))),
            )
            .child(
                LiveRegion::new((self.id.clone(), "current"), current.unwrap_or_default())
                    .absolute()
                    .size_0()
                    .overflow_hidden(),
            )
    }
}

/// What builds the hanging results, given the room the list has.
type Build = Box<dyn Fn(Pixels, &mut Window, &mut App) -> AnyElement>;

/// The results hanging under the field, laid out where they hang: the list no taller than the
/// room left down to the window's edge, so the count under it stays in sight in a low window, at
/// a large text size.
struct Hanging {
    build: Build,
    content: Option<AnyElement>,
}

impl Element for Hanging {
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
    ) -> (LayoutId, Self::RequestLayoutState) {
        // As wide as the field, right under it; the results are laid out in prepaint.
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        &mut (): &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let edge = Space::Sm.rems().to_pixels(window.rem_size());
        let room = (window.viewport_size().height - bounds.top() - edge).max(Pixels::ZERO);
        let width = bounds.size.width;
        let space = Size {
            width: AvailableSpace::Definite(width),
            height: AvailableSpace::MinContent,
        };
        // As wide as the field: laid out on its own, it would be as narrow as its content.
        let build = |room: Pixels, window: &mut Window, cx: &mut App| {
            div().w(width).child((self.build)(room, window, cx)).into_any_element()
        };
        let mut content = build(Pixels::MAX, window, cx);
        let tall = content.layout_as_root(space, window, cx).height;
        if tall > room {
            // What is not the list (the field's gap, the count, the empty element) keeps its
            // height; the list gives up the rest.
            let natural = build(Pixels::ZERO, window, cx).layout_as_root(space, window, cx).height;
            content = build((room - natural).max(Pixels::ZERO), window, cx);
            content.layout_as_root(space, window, cx);
        }
        content.prepaint_at(bounds.origin, window, cx);
        self.content = Some(content);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        &mut (): &mut Self::RequestLayoutState,
        &mut (): &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(content) = self.content.as_mut() {
            content.paint(window, cx);
        }
    }
}

impl RenderOnce for SearchList {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        let id = self.id.clone();
        let sections = Rc::new(std::mem::take(&mut self.sections));
        let lines: Rc<[Line]> = lines(&sections).into();
        let field_focus = self.state.read(cx).focus_handle(cx);
        let targets: Rc<[Target]> = targets(&sections, &lines, Some(&field_focus)).into();
        // What the list draws: the arrows stay among it, on the checked result as it opens.
        let checked = checked_target(&sections, &lines, &targets);
        self.state.update(cx, |state, _| state.drew(targets.clone(), checked));
        let (open, cursor, announce, input, root) = {
            let state = self.state.read(cx);
            let cursor = state.current().map(|(at, _)| at);
            (
                state.open,
                cursor,
                state.announce,
                state.input.clone(),
                state.root.clone(),
            )
        };
        // What the arrows are on, said as they move (not as the text changes): its name and
        // place.
        let current = announce
            .then(|| said(&sections, &lines, &targets, cursor, &self.labels))
            .flatten();

        let field = Input::new((id.clone(), "field"), &input, self.labels.field.clone())
            .role(Role::ComboBox)
            .leading_icon(IconName::Search)
            .size(ControlSize::Sm)
            .w_full()
            .when_some(self.trailing.take(), Input::trailing);

        let state = self.state.clone();
        let escape_leaves = self.escape_leaves;
        let results = if !self.hanging {
            let list_room = self.list_room(window, cx);
            let results = self.results(&sections, &lines, &targets, cursor, current, list_room, window, cx);
            Some(
                results
                    .id((id.clone(), "popup"))
                    .test_support()
                    .mt(Space::Xs)
                    .into_any_element(),
            )
        } else if open {
            // Over what is below, no lower than the window: laid out once it is known where.
            let this = Rc::new(self);
            let build = {
                let this = this.clone();
                move |room: Pixels, window: &mut Window, cx: &mut App| {
                    this.results(&sections, &lines, &targets, cursor, current.clone(), room, window, cx)
                        .id((this.id.clone(), "popup"))
                        .test_support()
                        .occlude()
                        .mt(Space::Xs)
                        .py(Space::Xs)
                        .popover_style(cx)
                        .into_any_element()
                }
            };
            let hanging = div().absolute().top_full().left_0().right_0().child(Hanging {
                build: Box::new(build),
                content: None,
            });
            Some(deferred(hanging).with_priority(1).into_any_element())
        } else {
            None
        };

        let (up, down, enter, escape, press) = (state.clone(), state.clone(), state.clone(), state.clone(), state);
        div()
            .id(id.clone())
            .test_support()
            .track_focus(&root)
            // Before the press moves the focus in: where it was is where Escape goes back.
            .capture_any_mouse_down(move |_, window, cx| {
                press.update(cx, |state, cx| state.coming_in(window, cx));
            })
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
            .capture_action(move |_: &Enter, window, cx| {
                if enter.update(cx, |state, cx| state.confirm(window, cx)) {
                    cx.stop_propagation();
                }
            })
            .capture_action(move |_: &Escape, window, cx| {
                escape.update(cx, |state, cx| state.escape(escape_leaves, window, cx));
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
            SearchListSection::new("gitlab")
                .title("GitLab")
                .problem("GitLab is unreachable.", "Try again", |_, _| {}),
            SearchListSection::new("flat").row(SearchListRow::new("Fix").label("podman#30495, Fix")),
        ]
    }

    #[test]
    fn headings_and_outlines_are_lines_but_not_targets() {
        let sections = sections();
        let lines = lines(&sections);
        // Commands and its two; GitHub and its two outlines; GitLab and its problem; the
        // untitled one's one, no heading.
        assert_eq!(lines.len(), 9);
        let targets = targets(&sections, &lines, None);
        let kinds: Vec<_> = targets
            .iter()
            .map(|target| match target {
                Target::Result { line, at } => format!("result {at} at {line}"),
                Target::Retry { line, .. } => format!("retry at {line}"),
            })
            .collect();
        assert_eq!(
            kinds,
            ["result 0 at 1", "result 1 at 2", "retry at 7", "result 2 at 8"],
            "the results numbered apart from the Try again, each on its line"
        );
    }

    #[test]
    fn a_text_over_several_lines_is_on_one_its_matches_with_it() {
        let text = "…préfixe:\r\n\n  - `v1.0`\n---";
        let at = text.find("1.0").expect("in it");
        let (line, matches) = one_line(text.into(), vec![at..at + 3, 0..text.len()]);
        assert_eq!(line.as_ref(), "…préfixe: - `v1.0` ---");
        assert_eq!(&line[matches[0].clone()], "1.0");
        assert_eq!(matches[1], 0..line.len(), "to its end");
        // On one line already, it is as given.
        let one = ("a  b".into(), vec![0..1, 3..4]);
        assert_eq!(one_line("a  b".into(), vec![0..1, 3..4]), one);
    }

    #[test]
    fn what_the_arrows_are_on_is_said_by_name_and_place() {
        let sections = sections();
        let lines = lines(&sections);
        let targets = targets(&sections, &lines, None);
        let said = |at| said(&sections, &lines, &targets, at, &labels());
        assert_eq!(said(Some(1)).as_deref(), Some("Go to the agents, 2 of 4"));
        assert_eq!(
            said(Some(2)).as_deref(),
            Some("GitLab is unreachable., Try again, 3 of 4"),
            "a failed section: its message and its button"
        );
        assert_eq!(
            said(Some(3)).as_deref(),
            Some("podman#30495, Fix, 4 of 4"),
            "its label when it has one"
        );
        assert_eq!(said(None), None);
        assert_eq!(said(Some(7)), None, "past the end: nothing");
    }
}
