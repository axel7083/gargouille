//! Which commits a review covers, picked from a popover at its button; and a point picked from
//! choices, read as one labelled control ("From: 9513c4f").

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::component::{ActiveTheme as _, StyledExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ElementId, FontWeight, Role, SharedString, StyleRefinement, TestSupportExt as _, Toggled, Window,
    div,
};

use super::child;
use crate::keyboard::Roving;
use crate::tokens::{ControlSize, Radius, Space, Typography, TypographyExt as _, Width};
use crate::{
    Button, Checkbox, Icon, IconName, IconSize, Label, Popover, PopoverDismiss, PopoverSide, Separator, Tag, TagVariant,
};

type SelectionHandler = Rc<dyn Fn(&CommitSelection, &mut Window, &mut App)>;
type PointHandler = Rc<dyn Fn(&usize, &mut Window, &mut App)>;

/// The words of a [`CommitPicker`], translated by its owner: counts too, so each language says
/// them its own way.
#[derive(Clone)]
pub struct CommitPickerLabels {
    /// "All commits".
    pub all: SharedString,
    /// "Since your last review".
    pub since_last_review: SharedString,
    /// Above the commits, to tick some: "Or choose".
    pub choose: SharedString,
    /// A commit made since your last review: "New".
    pub new: SharedString,
    /// The list's name: "Commits to review".
    pub menu: SharedString,
    /// A number of commits: "1 commit", "3 commits".
    pub commits: Rc<dyn Fn(usize) -> SharedString>,
    /// Some of them, of how many: "2 of 4 commits".
    pub some: Rc<dyn Fn(usize, usize) -> SharedString>,
    /// One of them, given its hash: "Commit 55c00d5".
    pub one: Rc<dyn Fn(&str) -> SharedString>,
}

impl std::fmt::Debug for CommitPickerLabels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommitPickerLabels")
            .field("all", &self.all)
            .finish_non_exhaustive()
    }
}

/// A commit of a change: its short hash, its title, when (short, then in full).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    /// Its abbreviated hash.
    pub sha: SharedString,
    /// Its title, the first line of its message.
    pub title: SharedString,
    /// When it was made, short ("2 Dec").
    pub when: SharedString,
}

impl Commit {
    /// The commit `sha`, `title`, made `when`.
    pub fn new(sha: impl Into<SharedString>, title: impl Into<SharedString>, when: impl Into<SharedString>) -> Self {
        Self {
            sha: sha.into(),
            title: title.into(),
            when: when.into(),
        }
    }
}

/// The commits a review covers: always one run of them, oldest to newest, with no gap, since a
/// review is fetched as the changes between two commits.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum CommitSelection {
    /// All of them: the whole change.
    #[default]
    All,
    /// Those after the last one you reviewed.
    SinceLastReview,
    /// Those from `first` to `last`, by their index, oldest first, both included.
    Range {
        /// The oldest commit covered.
        first: usize,
        /// The newest commit covered.
        last: usize,
    },
}

impl CommitSelection {
    /// The indices of the commits it covers among `count`, those after `reviewed` (the last
    /// one you reviewed) being new: one run, maybe empty (nothing new since your last review).
    #[must_use]
    pub fn commits(&self, count: usize, reviewed: Option<usize>) -> Range<usize> {
        match *self {
            Self::All => 0..count,
            Self::SinceLastReview => reviewed.map_or(0, |at| at + 1).min(count)..count,
            Self::Range { first, last } => {
                let (first, last) = (first.min(last), first.max(last));
                first.min(count)..last.saturating_add(1).min(count)
            }
        }
    }

    /// The selection once the commit `index` is ticked or unticked, still one run:
    ///
    /// - ticking a commit ticks every one between it and the run (as a shift-click does);
    /// - unticking the oldest or the newest shrinks the run by it;
    /// - unticking one in the middle keeps the newer side, the commits after it: a review goes
    ///   forward through the history, and the rule needs no memory of earlier clicks;
    /// - the last commit left stays ticked.
    ///
    /// All of them is [`CommitSelection::All`], those since your last review
    /// [`CommitSelection::SinceLastReview`].
    #[must_use]
    pub fn toggle(&self, index: usize, count: usize, reviewed: Option<usize>) -> Self {
        if index >= count {
            return self.clone();
        }
        let run = self.commits(count, reviewed);
        let (first, last) = if run.is_empty() {
            (index, index)
        } else if run.contains(&index) {
            let (first, last) = (run.start, run.end - 1);
            if first == last {
                return self.clone();
            } else if index == last {
                (first, last - 1)
            } else if index == first {
                (first + 1, last)
            } else {
                (index + 1, last)
            }
        } else {
            (run.start.min(index), (run.end - 1).max(index))
        };
        if first == 0 && last + 1 == count {
            Self::All
        } else if reviewed.is_some() && Self::SinceLastReview.commits(count, reviewed) == (first..last + 1) {
            Self::SinceLastReview
        } else {
            Self::Range { first, last }
        }
    }

    /// What its button reads, in `labels`' words: "All commits · 4", "Since your last review ·
    /// 1", "2 of 4 commits", or the one commit ("Commit 55c00d5").
    #[must_use]
    pub fn label(&self, commits: &[Commit], reviewed: Option<usize>, labels: &CommitPickerLabels) -> SharedString {
        let count = commits.len();
        match self {
            Self::All => format!("{} · {count}", labels.all).into(),
            Self::SinceLastReview => {
                format!("{} · {}", labels.since_last_review, self.commits(count, reviewed).len()).into()
            }
            Self::Range { .. } => {
                let run = self.commits(count, reviewed);
                match (run.len(), commits.get(run.start)) {
                    (1, Some(commit)) => (labels.one)(&commit.sha),
                    (picked, _) => (labels.some)(picked, count),
                }
            }
        }
    }
}

/// A row of a popover's list: what it is and reads, and whether it is the one taken.
pub(super) struct ChoiceRow {
    pub(super) id: ElementId,
    pub(super) role: Role,
    pub(super) checked: bool,
    pub(super) label: SharedString,
}

/// A choice of a popover's list: its row, the roving tab stop over the others.
pub(super) fn choice<F: Fn(&mut Window, &mut App) + 'static>(
    row: ChoiceRow,
    roving: Roving,
    on_click: F,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + ParentElement + Styled + FluentBuilder + use<F> {
    let ChoiceRow {
        id,
        role,
        checked,
        label,
    } = row;
    let hover = cx.theme().list_hover;
    let row = div()
        .id(id)
        .test_support()
        .role(role)
        .aria_label(label)
        .aria_toggled(if checked { Toggled::True } else { Toggled::False })
        .flex()
        .items_center()
        .gap(Space::Sm)
        .px(Space::Sm)
        .py(Space::Xs)
        .rounded(Radius::Md.get(cx))
        .cursor_pointer()
        .hover(move |row| row.bg(hover))
        .on_click(move |_, window, cx| on_click(window, cx));
    roving.apply(row, window, cx)
}

/// The commits a review covers, chosen from a popover under its button: all of them (the
/// default), those since your last review, or a run of them, ticked: never with a gap, as
/// [`CommitSelection::toggle`] says.
///
/// The button reads the choice ("All commits · 4"). In the popover, Up and Down go through the
/// choices, Enter or Space takes one; Escape or a click outside closes it.
#[derive(IntoElement)]
pub struct CommitPicker {
    id: ElementId,
    commits: Rc<Vec<Commit>>,
    selection: CommitSelection,
    reviewed: Option<usize>,
    reviewed_when: Option<SharedString>,
    labels: CommitPickerLabels,
    default_open: bool,
    size: ControlSize,
    on_change: Option<SelectionHandler>,
}

impl CommitPicker {
    /// A picker of `commits`, oldest first, all of them chosen, in `labels`' words.
    pub fn new(
        id: impl Into<ElementId>,
        commits: impl IntoIterator<Item = Commit>,
        labels: CommitPickerLabels,
    ) -> Self {
        Self {
            id: id.into(),
            commits: Rc::new(commits.into_iter().collect()),
            labels,
            selection: CommitSelection::All,
            reviewed: None,
            reviewed_when: None,
            default_open: false,
            size: ControlSize::Sm,
            on_change: None,
        }
    }

    /// The commits chosen.
    #[must_use]
    pub fn selection(mut self, selection: CommitSelection) -> Self {
        self.selection = selection;
        self
    }

    /// The last commit you reviewed, by its index, and when you did ("4 Dec"): the commits
    /// after it are new, and "Since your last review" chooses them.
    #[must_use]
    pub fn last_reviewed(mut self, index: usize, when: impl Into<SharedString>) -> Self {
        self.reviewed = Some(index);
        self.reviewed_when = Some(when.into());
        self
    }

    /// Open when first drawn.
    #[must_use]
    pub fn default_open(mut self, open: bool) -> Self {
        self.default_open = open;
        self
    }

    /// The size of its button.
    #[must_use]
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }

    /// What a choice does, given the commits chosen now.
    #[must_use]
    pub fn on_change(mut self, handler: impl Fn(&CommitSelection, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl std::fmt::Debug for CommitPicker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommitPicker")
            .field("id", &self.id)
            .field("selection", &self.selection)
            .finish_non_exhaustive()
    }
}

/// What taking a choice does: tell the owner the commits chosen now, and close the popover
/// when it is the whole choice.
fn chooser(
    handler: Option<SelectionHandler>,
    next: CommitSelection,
    dismiss: Option<PopoverDismiss>,
) -> impl Fn(&mut Window, &mut App) + 'static {
    move |window, cx| {
        if let Some(handler) = &handler {
            handler(&next, window, cx);
        }
        if let Some(dismiss) = &dismiss {
            dismiss.dismiss(window, cx);
        }
    }
}

/// The tick of the choice taken, room kept for it on the others.
pub(super) fn mark(on: bool) -> gpui_kit::Div {
    div()
        .size(Space::Md)
        .flex_shrink_0()
        .when(on, |mark| mark.child(Icon::new(IconName::Check).size(IconSize::Sm)))
}

/// A row that is the whole choice (All commits, Since your last review): its name, and a
/// detail after it.
struct WholeRow {
    id: ElementId,
    checked: bool,
    label: SharedString,
    detail: SharedString,
}

/// A whole choice's row: its tick, its name, its detail; read as "name, detail".
fn whole_row<F: Fn(&mut Window, &mut App) + 'static>(
    row: WholeRow,
    roving: Roving,
    on_click: F,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<F> {
    let WholeRow {
        id,
        checked,
        label,
        detail,
    } = row;
    let (label_id, detail_id) = (child(&id, "label"), child(&id, "count"));
    choice(
        ChoiceRow {
            id,
            role: Role::MenuItemRadio,
            checked,
            label: format!("{label}, {detail}").into(),
        },
        roving,
        on_click,
        window,
        cx,
    )
    .child(mark(checked))
    .child(Label::new(label).id(label_id).flex_1())
    .child(Label::secondary(detail).id(detail_id))
}

/// The popover's list.
fn commit_menu(picker: &CommitPicker, dismiss: &PopoverDismiss, window: &mut Window, cx: &mut App) -> AnyElement {
    let (id, commits, reviewed, labels) = (&picker.id, &picker.commits, picker.reviewed, &picker.labels);
    let count = commits.len();
    let selection = &picker.selection;
    let ticked = selection.commits(count, reviewed);
    let new = CommitSelection::SinceLastReview.commits(count, reviewed).len();
    let since = reviewed.filter(|_| new > 0);
    // The rows the arrows go through: All, Since (when there is one), each commit.
    let mut ids = vec![child(id, "all")];
    if since.is_some() {
        ids.push(child(id, "since"));
    }
    ids.extend((0..count).map(|at| child(id, format!("commit-{at}"))));
    let current = match selection {
        CommitSelection::All => Some(0),
        CommitSelection::SinceLastReview => since.is_some().then_some(1),
        CommitSelection::Range { .. } => None,
    };
    let mut roving = Roving::group(&ids, current, window, cx).into_iter();
    let choose = |next: CommitSelection| chooser(picker.on_change.clone(), next, None);
    // All, or Since your last review, is the whole choice: it closes the popover.
    let take = |next: CommitSelection| chooser(picker.on_change.clone(), next, Some(dismiss.clone()));
    let all_on = *selection == CommitSelection::All;
    let mut menu = div()
        .id(child(id, "menu"))
        .test_support()
        .role(Role::Menu)
        .aria_label(labels.menu.clone())
        .w(Width::Dialog)
        .flex()
        .flex_col()
        .gap(Space::Xxs)
        .child(whole_row(
            WholeRow {
                id: ids[0].clone(),
                checked: all_on,
                label: labels.all.clone(),
                detail: count.to_string().into(),
            },
            roving.next().expect("a row per id"),
            take(CommitSelection::All),
            window,
            cx,
        ));
    if since.is_some() {
        let when = picker.reviewed_when.clone().unwrap_or_default();
        menu = menu.child(whole_row(
            WholeRow {
                id: ids[1].clone(),
                checked: *selection == CommitSelection::SinceLastReview,
                label: labels.since_last_review.clone(),
                detail: format!("{} · {when}", (labels.commits)(new)).into(),
            },
            roving.next().expect("a row per id"),
            take(CommitSelection::SinceLastReview),
            window,
            cx,
        ));
    }
    menu = menu.child(Separator::horizontal()).child(
        Label::secondary(labels.choose.clone())
            .id(child(id, "choose"))
            .typography(Typography::Xs)
            .px(Space::Sm)
            .pt(Space::Xs),
    );
    for (at, commit) in commits.iter().enumerate() {
        let on = ticked.contains(&at);
        let next = selection.toggle(at, count, reviewed);
        let is_new = reviewed.is_some_and(|reviewed| at > reviewed);
        menu = menu.child(
            choice(
                ChoiceRow {
                    id: child(id, format!("commit-{at}")),
                    role: Role::MenuItemCheckBox,
                    checked: on,
                    label: format!("{}, {}, {}", commit.title, commit.sha, commit.when).into(),
                },
                roving.next().expect("a row per id"),
                choose(next),
                window,
                cx,
            )
            .children(commit_details(
                id,
                at,
                commit,
                on,
                is_new.then(|| labels.new.clone()),
                cx,
            )),
        );
    }
    menu.into_any_element()
}

/// What a commit's row shows: its box, its title, `new` when it is new, its hash and date.
fn commit_details(
    id: &ElementId,
    at: usize,
    commit: &Commit,
    on: bool,
    new: Option<SharedString>,
    cx: &App,
) -> Vec<AnyElement> {
    let muted = cx.theme().muted_foreground;
    let mut parts = vec![
        // Its box shows the choice; the row takes the click and the keys.
        Checkbox::new(child(id, format!("commit-{at}-check")), commit.title.clone())
            .size(ControlSize::Sm)
            .tab_stop(false)
            .checked(on)
            .flex_1()
            .min_w_0()
            .into_any_element(),
    ];
    if let Some(new) = new {
        parts.push(
            Tag::new(child(id, format!("commit-{at}-new")), new)
                .variant(TagVariant::Info)
                .size(ControlSize::Sm)
                .into_any_element(),
        );
    }
    parts.push(
        Label::new(commit.sha.clone())
            .id(child(id, format!("commit-{at}-sha")))
            .typography(Typography::Mono)
            .text_color(muted)
            .into_any_element(),
    );
    parts.push(
        Label::secondary(commit.when.clone())
            .id(child(id, format!("commit-{at}-when")))
            .typography(Typography::Xs)
            .into_any_element(),
    );
    parts
}

impl RenderOnce for CommitPicker {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let label = self.selection.label(&self.commits, self.reviewed, &self.labels);
        let trigger = Button::new(child(&self.id, "trigger"), label)
            .leading_icon(IconName::GitCommitHorizontal)
            .size(self.size);
        let popover_id = child(&self.id, "popover");
        let default_open = self.default_open;
        let picker = Rc::new(self);
        Popover::dismissable(popover_id, trigger, move |dismiss, window, cx| {
            commit_menu(&picker, dismiss, window, cx)
        })
        .side(PopoverSide::BelowEnd)
        .default_open(default_open)
    }
}

/// A point chosen among some, read as one labelled control: "From: 9513c4f", "To: latest".
/// Its button opens the choices under it, the one chosen ticked; Up and Down go through them,
/// Enter or Space takes one.
#[derive(IntoElement)]
pub struct PointPicker {
    id: ElementId,
    label: SharedString,
    choices: Rc<Vec<(SharedString, Option<SharedString>)>>,
    selected: usize,
    default_open: bool,
    size: ControlSize,
    style: StyleRefinement,
    on_change: Option<PointHandler>,
}

impl PointPicker {
    /// A picker named `label` ("From"), with no choice yet.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            choices: Rc::default(),
            selected: 0,
            default_open: false,
            size: ControlSize::Sm,
            style: StyleRefinement::default(),
            on_change: None,
        }
    }

    /// Adds a choice, what the button reads once it is chosen, and a detail beside it in the
    /// list ("rt: add test for…"); repeat for several.
    #[must_use]
    pub fn choice(mut self, value: impl Into<SharedString>, detail: Option<SharedString>) -> Self {
        Rc::make_mut(&mut self.choices).push((value.into(), detail));
        self
    }

    /// The choice taken, by its index.
    #[must_use]
    pub fn selected(mut self, index: usize) -> Self {
        self.selected = index;
        self
    }

    /// Open when first drawn.
    #[must_use]
    pub fn default_open(mut self, open: bool) -> Self {
        self.default_open = open;
        self
    }

    /// The size of its button.
    #[must_use]
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }

    /// What taking a choice does, given its index.
    #[must_use]
    pub fn on_change(mut self, handler: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl Styled for PointPicker {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for PointPicker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PointPicker")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}

impl RenderOnce for PointPicker {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let value = self
            .choices
            .get(self.selected)
            .map_or_else(SharedString::default, |(value, _)| value.clone());
        // One control, read as its label and its value: "From: 9513c4f".
        let trigger = Button::new(child(&self.id, "trigger"), format!("{}: {value}", self.label)).size(self.size);
        let (id, choices, selected, handler) = (self.id.clone(), self.choices, self.selected, self.on_change);
        let label = self.label.clone();
        let list = move |dismiss: &PopoverDismiss, window: &mut Window, cx: &mut App| {
            let ids: Vec<ElementId> = (0..choices.len())
                .map(|at| child(&id, format!("choice-{at}")))
                .collect();
            let roving = Roving::group(&ids, Some(selected), window, cx);
            let rows = choices
                .iter()
                .zip(roving)
                .enumerate()
                .map(|(at, ((value, detail), roving))| {
                    let (handler, dismiss) = (handler.clone(), dismiss.clone());
                    choice(
                        ChoiceRow {
                            id: ids[at].clone(),
                            role: Role::MenuItemRadio,
                            checked: at == selected,
                            label: value.clone(),
                        },
                        roving,
                        move |window, cx| {
                            if let Some(handler) = &handler {
                                handler(&at, window, cx);
                            }
                            // One point is the whole choice: it closes the list.
                            dismiss.dismiss(window, cx);
                        },
                        window,
                        cx,
                    )
                    .child(div().size(Space::Md).flex_shrink_0().when(at == selected, |mark| {
                        mark.child(Icon::new(IconName::Check).size(IconSize::Sm))
                    }))
                    .child(
                        Label::new(value.clone())
                            .id(child(&id, format!("choice-{at}-value")))
                            .typography(Typography::Mono)
                            .font_weight(FontWeight::MEDIUM),
                    )
                    .when_some(detail.clone(), |row, detail| {
                        row.child(
                            Label::secondary(detail)
                                .id(child(&id, format!("choice-{at}-detail")))
                                .typography(Typography::Sm)
                                .truncate()
                                .min_w_0()
                                .flex_1(),
                        )
                    })
                });
            div()
                .id(child(&id, "menu"))
                .test_support()
                .role(Role::Menu)
                .aria_label(label.clone())
                .w(Width::Dialog)
                .flex()
                .flex_col()
                .gap(Space::Xxs)
                .children(rows)
                .into_any_element()
        };
        div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Group)
            .aria_label(format!("{}: {value}", self.label))
            .child(Popover::dismissable(child(&self.id, "popover"), trigger, list).default_open(self.default_open))
            .refine_style(&self.style)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels() -> CommitPickerLabels {
        CommitPickerLabels {
            all: "All commits".into(),
            since_last_review: "Since your last review".into(),
            choose: "Or choose".into(),
            new: "New".into(),
            menu: "Commits to review".into(),
            commits: Rc::new(|count| format!("{count} commits").into()),
            some: Rc::new(|some, count| format!("{some} of {count} commits").into()),
            one: Rc::new(|sha| format!("Commit {sha}").into()),
        }
    }

    fn tokio() -> Vec<Commit> {
        vec![
            Commit::new(
                "9513c4f",
                "rt: release task reference if wake_by_val schedule panics",
                "2 Dec",
            ),
            Commit::new("6df8e9d", "rt: catch waker panics in LocalSet::schedule", "2 Dec"),
            Commit::new(
                "b755a7a",
                "rt: add test for panicking LocalSet waker in wake_by_val",
                "2 Dec",
            ),
            Commit::new("55c00d5", "rt: use task::catch_unwind in LocalSet::schedule", "4 Dec"),
        ]
    }

    /// A range from `first` to `last`, both ticked.
    fn range(first: usize, last: usize) -> CommitSelection {
        CommitSelection::Range { first, last }
    }

    #[test]
    fn unticking_an_end_of_all_shrinks_it_and_ticking_it_back_is_all() {
        let some = CommitSelection::All.toggle(0, 4, None);
        assert_eq!(some, range(1, 3));
        assert_eq!(some.label(&tokio(), None, &labels()), "3 of 4 commits");
        assert_eq!(some.toggle(0, 4, None), CommitSelection::All);
        assert_eq!(
            CommitSelection::All.toggle(3, 4, None),
            range(0, 2),
            "the newest end too"
        );
    }

    #[test]
    fn unticking_one_in_the_middle_keeps_the_newer_side() {
        assert_eq!(CommitSelection::All.toggle(1, 4, None), range(2, 3));
        assert_eq!(range(0, 3).toggle(2, 4, None), range(3, 3), "then it is the one commit");
    }

    #[test]
    fn ticking_a_commit_fills_the_gap_to_the_range() {
        assert_eq!(range(1, 1).toggle(3, 4, None), range(1, 3), "newer: up to it");
        assert_eq!(
            range(2, 3).toggle(0, 4, None),
            CommitSelection::All,
            "older: down to it"
        );
        assert_eq!(range(3, 3).toggle(1, 4, None), range(1, 3));
    }

    #[test]
    fn a_range_has_no_gap() {
        assert_eq!(range(1, 2).commits(4, None), 1..3);
        assert_eq!(range(2, 9).commits(4, None), 2..4, "past the end: to the last");
        assert_eq!(CommitSelection::SinceLastReview.commits(4, Some(1)), 2..4);
    }

    #[test]
    fn the_commits_since_your_last_review_are_named_so() {
        let since = CommitSelection::SinceLastReview;
        assert_eq!(since.commits(4, Some(2)), 3..4);
        assert_eq!(since.label(&tokio(), Some(2), &labels()), "Since your last review · 1");
        assert_eq!(range(3, 3).label(&tokio(), None, &labels()), "Commit 55c00d5");
        // Shrinking down to the new commits is choosing them.
        assert_eq!(range(2, 3).toggle(2, 4, Some(2)), CommitSelection::SinceLastReview);
        // Nothing new yet: ticking one starts a range there.
        assert_eq!(CommitSelection::SinceLastReview.toggle(1, 4, Some(3)), range(1, 1));
    }

    #[test]
    fn a_commit_past_the_end_changes_nothing() {
        assert_eq!(
            range(0, 2).toggle(4, 4, None),
            range(0, 2),
            "not a fourth of four, then All"
        );
        assert_eq!(CommitSelection::All.toggle(9, 4, None), CommitSelection::All);
    }

    #[test]
    fn the_last_commit_ticked_stays() {
        assert_eq!(range(2, 2).toggle(2, 4, None), range(2, 2));
    }

    #[test]
    fn all_reads_its_count() {
        assert_eq!(CommitSelection::All.label(&tokio(), None, &labels()), "All commits · 4");
    }
}
