use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use gargouille_model::{ItemState, ItemType};
use gpui_kit::StyleRefinement;
use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClickEvent, ElementId, FontWeight, SharedString, TestSupportExt as _, Window, div};

use gargouille_model::SourceIdentity;

use gpui_kit::component::tooltip::Tooltip;

use super::{ChecksStatus, CommentCount, ItemIcon, ItemMark, RelativeTime};
use crate::tokens::{ActiveDensity as _, ControlSize, Row, Space, Tone, Typography, TypographyExt as _, Width};
use crate::{
    Avatar, Choice, Icon, IconName, IconSize, Item, ItemSize, ItemVariant, Label, ListOption, Menu, OptionFocus,
};

/// Whether a row is selected, and the keys of its list on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Selection {
    None,
    Selected,
    Highlighted,
    /// The keys are on it, but it is not selected: in a list where several can be chosen.
    Focused,
}

impl Selection {
    /// Whether it is selected: tinted.
    pub(super) fn is_selected(self) -> bool {
        matches!(self, Self::Selected | Self::Highlighted)
    }

    /// Whether the keys are on it: its focus ring.
    pub(super) fn is_highlighted(self) -> bool {
        matches!(self, Self::Highlighted | Self::Focused)
    }

    /// As a list where several can be chosen says ([`ListOption::choice`]).
    pub(super) fn chosen(chosen: bool, focused: bool) -> Self {
        match (chosen, focused) {
            (true, true) => Self::Highlighted,
            (true, false) => Self::Selected,
            (false, true) => Self::Focused,
            (false, false) => Self::None,
        }
    }

    /// Selected or not; a highlighted row stays highlighted while selected.
    pub(super) fn selected(self, selected: bool) -> Self {
        match (selected, self) {
            (false, _) => Self::None,
            (true, Self::None) => Self::Selected,
            (true, Self::Focused) => Self::Highlighted,
            (true, selection) => selection,
        }
    }

    /// Highlighted or not: the keys are on the selected row, so highlighted it is selected.
    pub(super) fn highlighted(self, highlighted: bool) -> Self {
        match (highlighted, self) {
            (true, _) => Self::Highlighted,
            (false, Self::Highlighted) => Self::Selected,
            (false, Self::Focused) => Self::None,
            (false, selection) => selection,
        }
    }
}

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type MenuBuilder = Rc<dyn Fn(&mut Window, &mut App) -> Menu>;

/// One item in a list: what it is and where it is from (its mark), its title, then its checks
/// and comments; under them its author, where it is, why it is there and what the agent made of
/// it, its labels, and when it changed. Always the density's [`Row::TwoLines`] height, so virtual
/// lists can draw only what is visible.
///
/// Narrow, its facts give way, the least needed first: its comment count once its title and checks
/// would get narrower than [`Width::RowTitle`], then its author's avatar once its second line would get
/// narrower than [`Width::RowSummary`], then what the agent made of it, whole, once narrower than
/// [`Width::RowBrief`]. Where it is, its checks and time stay. Its accessible name says them all.
///
/// An [`Item`] of size `Xs`, an [`option`](Item::option) of its list: follows
/// [shadcn-svelte's item](https://www.shadcn-svelte.com/docs/components/item).
#[derive(IntoElement)]
pub struct ItemRow {
    style: StyleRefinement,
    id: ElementId,
    item_type: ItemType,
    state: ItemState,
    title: SharedString,
    state_label: Option<SharedString>,
    source: Option<SourceIdentity>,
    reference: Option<SharedString>,
    reference_label: Option<SharedString>,
    meta: Option<SharedString>,
    brief: Option<SharedString>,
    author: Option<(SharedString, Option<Arc<Path>>)>,
    reason: Option<(SharedString, Tone)>,
    checks: Option<ChecksStatus>,
    comments: Option<(u32, SharedString)>,
    time: Option<RelativeTime>,
    trailing: Vec<AnyElement>,
    unread: bool,
    selection: Selection,
    /// What a list where several are chosen said of it.
    choice: Option<Choice>,
    muted: bool,
    on_click: Option<ClickHandler>,
    menu: Option<MenuBuilder>,
    position: Option<(usize, usize)>,
    work: Option<Work>,
}

/// Work on a row's item, quietly at the end of its second line: a brief being written, or one
/// that could not be.
enum Work {
    /// Running, named ("Writing the brief").
    Running(SharedString),
    /// Failed, named ("The brief failed").
    Failed(SharedString),
}

impl Work {
    fn label(&self) -> &SharedString {
        match self {
            Self::Running(label) | Self::Failed(label) => label,
        }
    }
}

impl ItemRow {
    /// The row of an item of `item_type` in `state`, titled `title`.
    pub fn new(
        id: impl Into<ElementId>,
        item_type: ItemType,
        state: ItemState,
        title: impl Into<SharedString>,
    ) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            item_type,
            state,
            title: title.into(),
            state_label: None,
            source: None,
            reference: None,
            reference_label: None,
            meta: None,
            brief: None,
            author: None,
            reason: None,
            checks: None,
            comments: None,
            time: None,
            trailing: Vec::new(),
            unread: false,
            selection: Selection::None,
            choice: None,
            muted: false,
            on_click: None,
            menu: None,
            position: None,
            work: None,
        }
    }

    /// Its kind and state in words ("Open pull request"), added to its accessible name.
    #[must_use]
    pub fn state_label(mut self, label: impl Into<SharedString>) -> Self {
        self.state_label = Some(label.into());
        self
    }

    /// Where it comes from: its source's mark sits at its icon's corner.
    #[must_use]
    pub fn source(mut self, source: SourceIdentity) -> Self {
        self.source = Some(source);
        self
    }

    /// What the agent made of it, in a line: after where it is and why on the second line.
    #[must_use]
    pub fn brief(mut self, headline: impl Into<SharedString>) -> Self {
        self.brief = Some(headline.into());
        self
    }

    /// Where it is, in full: `acme/widget#42`, `KEY-7`: in its accessible name and the title's
    /// tooltip, and leading its second line, muted, unless a shorter
    /// [`reference_label`](Self::reference_label) is drawn there instead. It stays whole while it
    /// fits beside the time; narrower, it is cut with an ellipsis.
    #[must_use]
    pub fn reference(mut self, reference: impl Into<SharedString>) -> Self {
        self.reference = Some(reference.into());
        self
    }

    /// Where it is, as its second line draws it: a shorter form of its
    /// [`reference`](Self::reference) that is still unique in its list, written by its source
    /// (`widget#42`, `KEY-7`); the row draws it as given. Its accessible name and tooltip keep the
    /// full reference.
    #[must_use]
    pub fn reference_label(mut self, label: impl Into<SharedString>) -> Self {
        self.reference_label = Some(label.into());
        self
    }

    /// Why it is there, as plain secondary text where there is neither a brief nor a
    /// [`reason`](Self::reason).
    #[must_use]
    pub fn meta(mut self, meta: impl Into<SharedString>) -> Self {
        self.meta = Some(meta.into());
        self
    }

    /// Who wrote it, `name`, and their `picture` (a file on this computer, see
    /// [`Avatar::src`]): a small avatar leading the second line, their initials until the
    /// picture is loaded; their name in its accessible name.
    #[must_use]
    pub fn author(mut self, name: impl Into<SharedString>, picture: Option<Arc<Path>>) -> Self {
        self.author = Some((name.into(), picture));
        self
    }

    /// Why it is there, one word in `tone` before what the agent made of it: "review requested",
    /// "CI failed".
    #[must_use]
    pub fn reason(mut self, reason: impl Into<SharedString>, tone: Tone) -> Self {
        self.reason = Some((reason.into(), tone));
        self
    }

    /// How its checks stand, at the end of the first line. Without checks, none.
    #[must_use]
    pub fn checks(mut self, checks: ChecksStatus) -> Self {
        self.checks = Some(checks);
        self
    }

    /// How many comments it has, said `label` ("5 comments"), after its checks; nothing at zero.
    /// The first fact to give way when the row is narrow.
    #[must_use]
    pub fn comments(mut self, count: u32, label: impl Into<SharedString>) -> Self {
        self.comments = Some((count, label.into()));
        self
    }

    /// When it changed, at the end of the second line, under its checks.
    #[must_use]
    pub fn time(mut self, time: RelativeTime) -> Self {
        self.time = Some(time);
        self
    }

    /// Something at the end of the second line: labels, checks; repeat for several.
    #[must_use]
    pub fn trailing(mut self, element: impl IntoElement) -> Self {
        self.trailing.push(element.into_any_element());
        self
    }

    /// A quiet marker at the end of its second line that work on it is running (a brief being
    /// written): a small spinner, still with reduced motion. `label` names it ("Writing the
    /// brief") and joins the row's accessible name.
    #[must_use]
    pub fn pending(mut self, label: impl Into<SharedString>) -> Self {
        self.work = Some(Work::Running(label.into()));
        self
    }

    /// A quiet marker where [`pending`](Self::pending)'s shows that the work on it failed (its
    /// brief could not be written): a small warning icon, `label` ("The brief failed") its name
    /// and its tooltip, joining the row's accessible name. Retrying is its owner's: on the
    /// item's page ([`Brief::failed`](crate::Brief::failed)), in the status bar. Instead of
    /// `pending`: the last one given wins.
    #[must_use]
    pub fn failed(mut self, label: impl Into<SharedString>) -> Self {
        self.work = Some(Work::Failed(label.into()));
        self
    }

    /// Changed since the user last looked: its title in bold.
    #[must_use]
    pub fn unread(mut self, unread: bool) -> Self {
        self.unread = unread;
        self
    }

    /// Whether it is the selected row.
    #[must_use]
    pub fn selected(mut self, selected: bool) -> Self {
        self.selection = self.selection.selected(selected);
        self
    }

    /// Already handled (done): its title dimmed.
    #[must_use]
    pub fn muted(mut self, muted: bool) -> Self {
        self.muted = muted;
        self
    }

    /// Whether the keys of its list are on it while the list has the keyboard's focus: the focus
    /// ring (see [`ListBox::shows_focus`](crate::ListBox::shows_focus)). The keys are on the
    /// selected row: this selects it.
    #[must_use]
    pub fn highlighted(mut self, highlighted: bool) -> Self {
        self.selection = self.selection.highlighted(highlighted);
        self
    }

    /// What a click does.
    #[must_use]
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    /// The menu of a right click.
    #[must_use]
    pub fn context_menu(mut self, menu: impl Fn(&mut Window, &mut App) -> Menu + 'static) -> Self {
        self.menu = Some(Rc::new(menu));
        self
    }
}

impl ItemRow {
    /// What it is called: its title, kind and state, the work running on it, why it is there,
    /// who wrote it, where it is, its checks and comments, when it changed.
    fn name(&self, comments: Option<&(u32, SharedString)>) -> SharedString {
        [
            Some(self.title.clone()),
            self.state_label.clone(),
            self.work.as_ref().map(|work| work.label().clone()),
            self.reason.as_ref().map(|(reason, _)| reason.clone()),
            self.author.as_ref().map(|(name, _)| name.clone()),
            self.reference.clone().or_else(|| self.reference_label.clone()),
            self.checks.as_ref().map(ChecksStatus::label),
            comments.map(|(_, label)| label.clone()),
            self.time.as_ref().map(RelativeTime::full),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ")
        .into()
    }

    /// What leads the second line: where it is, muted, then why it is there, in its tone. A row
    /// not told why (no [`reason`](Self::reason)) says the plain reason after where it is where
    /// the agent said nothing, as rows did before they had facts.
    fn lead(&mut self, cx: &App) -> Option<gpui_kit::Div> {
        let id = self.id.clone();
        let reference = self.reference_label.clone().or_else(|| self.reference.clone());
        let muted = |text: SharedString, at: &'static str| {
            Label::new(text)
                .id((id.clone(), at))
                .typography(Typography::Sm)
                .muted(true)
        };
        match (self.reason.take(), self.meta.take()) {
            (Some((reason, tone)), _) => {
                let has_reference = reference.is_some();
                Some(
                    div()
                        .flex()
                        .items_center()
                        .min_w_0()
                        // Where it is stays whole while it fits, so why it is here gives way
                        // first; narrower than itself, it is cut, never past the row.
                        .children(
                            reference
                                .map(|reference| muted(reference, "reference").flex_shrink_0().max_w_full().truncate()),
                        )
                        // Why it is here, after its dot, as one text cut as one: no dot is left
                        // alone, and nothing is laid out past the line, once where it is fills it.
                        .child(reason_text(
                            (id.clone(), "reason").into(),
                            &reason,
                            tone,
                            has_reference,
                            cx,
                        )),
                )
            }
            (None, meta) => {
                let meta = meta.filter(|_| self.brief.is_none());
                let said = [reference, meta].into_iter().flatten().collect::<Vec<_>>().join(" · ");
                // Cut at its end: where it is, first, stays whole the longest.
                (!said.is_empty()).then(|| {
                    div()
                        .flex()
                        .min_w_0()
                        .child(muted(said.into(), "meta").min_w_0().truncate())
                })
            }
        }
    }

    /// Its title, truncated, its reference in a tooltip.
    fn title(&mut self, cx: &App) -> gpui_kit::Stateful<gpui_kit::Div> {
        let theme = cx.theme();
        let color = if self.muted {
            theme.muted_foreground
        } else {
            theme.foreground
        };
        let id = self.id.clone();
        div()
            .id((id.clone(), "title"))
            .flex_1()
            .min_w_0()
            .when_some(
                self.reference.clone().or_else(|| self.reference_label.clone()),
                |title, reference| title.tooltip(move |window, cx| Tooltip::new(reference.clone()).build(window, cx)),
            )
            .child(
                Label::new(self.title.clone())
                    .id((id, "title-text"))
                    .truncate()
                    .text_color(color)
                    // Unread is bold; nothing else marks it.
                    .when(self.unread, |title| title.font_weight(FontWeight::SEMIBOLD)),
            )
    }
}

/// A line of a row exactly `height` high (it neither grows nor shrinks in the row's column)
/// whose facts give way when narrow: what no longer fits beside its [`kept`] part wraps under
/// it, out of sight. `from_end`, it is laid out from its end, so that what leads it gives way.
fn line(id: ElementId, height: gpui_kit::Rems, from_end: bool) -> impl IntoElement + ParentElement {
    div()
        .id(id)
        .test_support()
        .flex_none()
        .w_full()
        .min_w_0()
        .h(height)
        .overflow_hidden()
        .flex()
        .when(from_end, |line| line.flex_row_reverse())
        .flex_wrap()
        .content_start()
        .items_center()
}

/// The marker of work that failed on the row `id`: a small warning icon named `label`, with
/// `label` as its tooltip.
fn failed_marker(id: &ElementId, label: SharedString) -> AnyElement {
    let tooltip = label.clone();
    div()
        .id((id.clone(), "failed-tip"))
        .flex_shrink_0()
        .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
        .child(
            Icon::new(IconName::CircleAlert)
                .size(IconSize::Sm)
                .tone(Tone::Warning)
                .label((id.clone(), "failed"), label),
        )
        .into_any_element()
}

/// The part of a line that stays: as wide as it can, no narrower than `narrowest` before the
/// rest gives way.
fn kept(narrowest: Width) -> gpui_kit::Div {
    div()
        .flex()
        .items_center()
        .gap(Space::Sm)
        .flex_grow_1()
        .flex_shrink(1.)
        .flex_basis(narrowest)
        .min_w_0()
}

impl RenderOnce for ItemRow {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let height = cx.density().row_height(Row::TwoLines);
        let id = self.id.clone();
        let comments = self.comments.take().filter(|(count, _)| *count > 0);
        let name = self.name(comments.as_ref());
        // Work on it, quietly at the end of what the agent says: running, or failed.
        let work = self.work.take().map(|work| match work {
            Work::Running(label) => crate::Spinner::new((id.clone(), "pending"), label)
                .size(ControlSize::Sm)
                .into_any_element(),
            Work::Failed(label) => failed_marker(&id, label),
        });
        let lead = self.lead(cx);
        let has_lead = lead.is_some();
        // What it is and where it comes from in one mark, as on its tab: the second line is left
        // to what it says.
        let mark = match self.source.take() {
            Some(source) => ItemMark::new(self.item_type, self.state, source)
                .when(self.selection.is_selected(), |mark| mark.on(cx.theme().list_active))
                .into_any_element(),
            None => ItemIcon::new(self.item_type, self.state).into_any_element(),
        };
        // The first line: the title and its checks, then its comments, which give way first.
        let first = line((id.clone(), "first").into(), Typography::Md.line_height(), false)
            .child(kept(Width::RowTitle).child(self.title(cx)).children(self.checks))
            .children(
                comments.map(|(count, label)| CommentCount::new((id.clone(), "comments"), count, label).ml(Space::Sm)),
            );
        // What it says takes what is left, so its labels and the work running on it close the
        // line, beside the time, with or without a brief. After where it is and why, the brief
        // gives way whole once narrower than its minimum: it wraps under them, out of sight.
        let said = div()
            .flex()
            .flex_wrap()
            .content_start()
            .items_center()
            .gap(Space::Xs)
            .flex_1()
            .min_w_0()
            .h(Typography::Sm.line_height())
            .overflow_hidden()
            .children(lead)
            .children(
                self.brief
                    .map(|brief| brief_line((id.clone(), "brief").into(), &brief, has_lead)),
            );
        let summary = div()
            .flex()
            .items_center()
            .gap(Space::Xs)
            .flex_1()
            .min_w_0()
            .child(said)
            .children(self.trailing)
            .children(work);
        // The second line: the author's avatar, which gives way, then why it is there and what
        // the agent says, its labels, and when it changed.
        let second = line((id.clone(), "second").into(), Typography::Sm.line_height(), true)
            .child(kept(Width::RowSummary).child(summary).children(self.time))
            .children(self.author.map(|(name, picture)| {
                Avatar::new((id.clone(), "author"), name)
                    .size(ControlSize::Sm)
                    .when_some(picture, Avatar::src)
                    .mr(Space::Xs)
            }));
        // An `Item` of a list (an Islands list: no lines between rows, the chosen one a rounded
        // pill, inset), always the same height so virtual lists draw only what shows.
        let mut row = Item::new(id)
            .size(ItemSize::Xs)
            .option()
            .label(name)
            .selected(self.selection.is_selected())
            .highlighted(self.selection.is_highlighted())
            // Where several are chosen: only the one the keys are on offers its menu, and the
            // one open, not chosen, keeps a quieter mark.
            .when_some(self.choice, |row, choice| {
                row.offers_menu(choice.focus != OptionFocus::Elsewhere)
                    .when(choice.open, |row| row.variant(ItemVariant::Outline))
            })
            .media(mark)
            .title_element(first)
            .description_element(second)
            .when_some(self.on_click, |row, handler| {
                row.on_click(move |event, window, cx| handler(event, window, cx))
            })
            .when_some(self.menu, |row, menu| {
                row.context_menu(move |window, cx| menu(window, cx))
            })
            .when_some(self.position, |row, (position, count)| {
                ListOption::position(row, position, count)
            })
            .h(height)
            .w_full();
        row.style().refine(&style);
        row
    }
}

impl Styled for ItemRow {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Why a row is there, a word in its `tone`, after the dot that parts it from where it is
/// (`after`): one text, so the two are cut together, with an ellipsis, never wider than the room
/// left.
fn reason_text(id: ElementId, reason: &str, tone: Tone, after: bool, cx: &App) -> impl IntoElement + use<> {
    let dot = if after { "· " } else { "" };
    let quiet = gpui_kit::HighlightStyle {
        color: Some(cx.theme().muted_foreground),
        font_weight: Some(FontWeight::NORMAL),
        ..gpui_kit::HighlightStyle::default()
    };
    div()
        .id(id)
        .test_support()
        .min_w_0()
        // The same separator as before the brief: a small gap, then the dot.
        .when(after, |text| text.ml(Space::Xs))
        .typography(Typography::Sm)
        .font_weight(FontWeight::MEDIUM)
        .text_color(tone.text_color(cx))
        .truncate()
        .child(gpui_kit::StyledText::new(format!("{dot}{reason}")).with_highlights([(0..dot.len(), quiet)]))
        // What it says, for tests reading what a row shows: the reason, without the dot.
        .test_text(reason.to_owned())
}

/// The agent's headline on a row, after why it is there when it says.
///
/// After them, it is never narrower than [`Width::RowBrief`]: narrower, it wraps out of sight
/// rather than showing a few words. Alone, it takes the line and truncates.
fn brief_line(id: ElementId, brief: &str, after: bool) -> impl IntoElement + use<> {
    let text = if after { format!("· {brief}") } else { brief.to_owned() };
    div()
        .id((id.clone(), "line"))
        .test_support()
        .min_w_0()
        .when(after, |brief| {
            brief
                .flex_grow_1()
                .flex_shrink(1.)
                .flex_basis(Width::RowBrief)
                .min_w(Width::RowBrief)
        })
        .when(!after, |brief| brief.flex_1())
        .child(
            Label::new(SharedString::from(text))
                .id(id)
                .truncate()
                .typography(Typography::Sm)
                .muted(true),
        )
}

impl std::fmt::Debug for ItemRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ItemRow")
            .field("id", &self.id)
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}

impl ListOption for ItemRow {
    fn position(mut self, position: usize, count: usize) -> Self {
        self.position = Some((position, count));
        self
    }

    fn choice(mut self, choice: Choice) -> Self {
        self.selection = Selection::chosen(choice.chosen, choice.focus == OptionFocus::Shown);
        self.choice = Some(choice);
        self
    }
}
