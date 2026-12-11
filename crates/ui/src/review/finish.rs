//! "Finish your review": the comments you wrote, a summary, your verdict, sent at once.

use std::rc::Rc;

use gpui_kit::component::input::TextareaState;
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Entity, FontWeight, Role, SharedString, TestSupportExt as _, Window, div};

use super::child;
use crate::tokens::{ActiveDensity as _, ControlSize, Row, Space, Typography, TypographyExt as _, Width};
use crate::{
    Button, ButtonVariant, Icon, IconName, IconSize, IconTone, Label, Popover, PopoverDismiss, PopoverSide, RadioGroup,
    Tag, TagVariant, Textarea,
};

type VerdictHandler = Rc<dyn Fn(&Verdict, &mut Window, &mut App)>;
type Handler = Rc<dyn Fn(&mut Window, &mut App)>;
type OpenHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

/// Past this many pending comments, the list scrolls: the summary and Submit review stay in
/// view.
const PENDING_ROWS: u16 = 5;

/// What a review says of a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Verdict {
    /// Comments, without a verdict.
    #[default]
    Comment,
    /// Ready to merge.
    Approve,
    /// Not until what the comments ask is done.
    RequestChanges,
}

impl Verdict {
    const ALL: [Self; 3] = [Self::Comment, Self::Approve, Self::RequestChanges];

    /// What it reads, in `labels`' words.
    #[must_use]
    pub fn label(self, labels: &FinishReviewLabels) -> SharedString {
        match self {
            Self::Comment => labels.comment.clone(),
            Self::Approve => labels.approve.clone(),
            Self::RequestChanges => labels.request_changes.clone(),
        }
    }
}

/// The words of a [`FinishReview`], translated by its owner: counts too, so each language says
/// them its own way.
#[derive(Clone)]
pub struct FinishReviewLabels {
    /// Its button: "Finish review".
    pub button: SharedString,
    /// The popover's title, and the form's name: "Finish your review".
    pub title: SharedString,
    /// How many comments wait to be sent: "1 pending".
    pub pending: Rc<dyn Fn(usize) -> SharedString>,
    /// The list of those comments: "Pending comments".
    pub pending_list: SharedString,
    /// The summary's name: "Summary".
    pub summary: SharedString,
    /// The verdicts' name: "Verdict".
    pub verdict: SharedString,
    /// [`Verdict::Comment`]: "Comment".
    pub comment: SharedString,
    /// [`Verdict::Approve`]: "Approve".
    pub approve: SharedString,
    /// [`Verdict::RequestChanges`]: "Request changes".
    pub request_changes: SharedString,
    /// "Submit review".
    pub submit: SharedString,
    /// "Discard".
    pub discard: SharedString,
    /// On your own change, in place of the verdicts: "Your own change: you can comment, not
    /// approve it or request changes."
    pub own_change: SharedString,
}

impl std::fmt::Debug for FinishReviewLabels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FinishReviewLabels")
            .field("button", &self.button)
            .finish_non_exhaustive()
    }
}

/// A comment of your review, not sent yet: where it is ("harness.rs:87") and its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingComment {
    /// Where it is: a file's name and a line.
    pub location: SharedString,
    /// Its text, as written.
    pub text: SharedString,
}

impl PendingComment {
    /// A comment at `location` reading `text`.
    pub fn new(location: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
        Self {
            location: location.into(),
            text: text.into(),
        }
    }
}

/// Finishing a review, from a popover under its button ("Finish review · 1"): the comments you
/// wrote and will send, a summary, your verdict (Comment, Approve, Request changes: those the
/// source supports, [`FinishReview::verdicts`]), then Submit review or Discard.
///
/// Its summary's state is kept by its owner, as is the verdict. On your own change, only
/// Comment is offered ([`FinishReview::own_change`]), as forges allow. A review that is not an
/// approval needs something to send: a pending comment or a summary.
///
/// Its button opens it and Discard closes it. To close it once the review is sent, its owner
/// decides when it is open ([`FinishReview::open`], [`FinishReview::on_open_change`]).
#[derive(IntoElement)]
pub struct FinishReview {
    id: ElementId,
    summary: Entity<TextareaState>,
    labels: FinishReviewLabels,
    pending: Rc<Vec<PendingComment>>,
    verdicts: Rc<Vec<Verdict>>,
    verdict: Verdict,
    own: bool,
    submitting: bool,
    default_open: bool,
    open: Option<bool>,
    on_open_change: Option<OpenHandler>,
    on_verdict: Option<VerdictHandler>,
    on_submit: Option<VerdictHandler>,
    on_discard: Option<Handler>,
}

impl FinishReview {
    /// A review whose summary is typed in `summary`, in `labels`' words.
    pub fn new(id: impl Into<ElementId>, summary: &Entity<TextareaState>, labels: FinishReviewLabels) -> Self {
        Self {
            id: id.into(),
            summary: summary.clone(),
            labels,
            pending: Rc::default(),
            verdicts: Rc::new(Verdict::ALL.to_vec()),
            verdict: Verdict::Comment,
            own: false,
            submitting: false,
            default_open: false,
            open: None,
            on_open_change: None,
            on_verdict: None,
            on_submit: None,
            on_discard: None,
        }
    }

    /// The comments written and not sent yet.
    #[must_use]
    pub fn pending(mut self, pending: impl IntoIterator<Item = PendingComment>) -> Self {
        self.pending = Rc::new(pending.into_iter().collect());
        self
    }

    /// The verdicts offered, in order: those the source supports (GitLab has no
    /// [`Verdict::RequestChanges`]). All three when not given.
    #[must_use]
    pub fn verdicts(mut self, verdicts: impl IntoIterator<Item = Verdict>) -> Self {
        self.verdicts = Rc::new(verdicts.into_iter().collect());
        self
    }

    /// The verdict chosen. One not offered is not: the first offered is.
    #[must_use]
    pub fn verdict(mut self, verdict: Verdict) -> Self {
        self.verdict = verdict;
        self
    }

    /// Your own change: you can comment, not approve it or request changes.
    #[must_use]
    pub fn own_change(mut self, own: bool) -> Self {
        self.own = own;
        self
    }

    /// Being sent: Submit review spins and nothing can change.
    #[must_use]
    pub fn submitting(mut self, submitting: bool) -> Self {
        self.submitting = submitting;
        self
    }

    /// Open when first drawn.
    #[must_use]
    pub fn default_open(mut self, open: bool) -> Self {
        self.default_open = open;
        self
    }

    /// Whether it is open, decided by its owner: closed once the review is sent.
    #[must_use]
    pub fn open(mut self, open: bool) -> Self {
        self.open = Some(open);
        self
    }

    /// What its button, Discard, a click outside it or Escape asks: open it (`true`) or close it
    /// (`false`).
    #[must_use]
    pub fn on_open_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_open_change = Some(Rc::new(handler));
        self
    }

    /// What choosing a verdict does.
    #[must_use]
    pub fn on_verdict(mut self, handler: impl Fn(&Verdict, &mut Window, &mut App) + 'static) -> Self {
        self.on_verdict = Some(Rc::new(handler));
        self
    }

    /// What Submit review does, given the verdict.
    #[must_use]
    pub fn on_submit(mut self, handler: impl Fn(&Verdict, &mut Window, &mut App) + 'static) -> Self {
        self.on_submit = Some(Rc::new(handler));
        self
    }

    /// What Discard does: drop the pending comments and the summary. It closes the popover.
    #[must_use]
    pub fn on_discard(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_discard = Some(Rc::new(handler));
        self
    }
}

impl std::fmt::Debug for FinishReview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FinishReview")
            .field("id", &self.id)
            .field("verdict", &self.verdict)
            .finish_non_exhaustive()
    }
}

/// Whether a review can be sent: an approval, or something to say. Forges refuse a comment or a
/// request for changes with neither a comment nor a summary.
fn can_submit(verdict: Verdict, pending: usize, summary: &str) -> bool {
    verdict == Verdict::Approve || pending > 0 || !summary.trim().is_empty()
}

/// The verdict a review gives: a comment on your own change, else the one chosen if it is
/// offered, else the first offered.
fn effective(chosen: Verdict, offered: &[Verdict], own: bool) -> Verdict {
    if own {
        Verdict::Comment
    } else if offered.contains(&chosen) {
        chosen
    } else {
        offered.first().copied().unwrap_or(Verdict::Comment)
    }
}

/// The comments to send, one line each: where, and how they start.
fn pending_list(id: &ElementId, pending: &[PendingComment], name: SharedString, cx: &App) -> gpui_kit::AnyElement {
    let rows = pending.iter().enumerate().map(|(at, comment)| {
        div()
            .id(child(id, format!("pending-{at}")))
            .test_support()
            .role(Role::ListItem)
            .aria_label(format!("{}: {}", comment.location, comment.text))
            .flex()
            .items_center()
            .gap(Space::Xs)
            .min_w_0()
            .child(
                Icon::new(IconName::MessageSquare)
                    .size(IconSize::Sm)
                    .tone(IconTone::Muted),
            )
            .child(
                Label::new(comment.location.clone())
                    .id(child(id, format!("pending-{at}-at")))
                    .typography(Typography::Mono)
                    .flex_shrink_0(),
            )
            .child(
                Label::secondary(comment.text.clone())
                    .id(child(id, format!("pending-{at}-text")))
                    .typography(Typography::Sm)
                    .truncate()
                    .min_w_0(),
            )
    });
    div()
        .id(child(id, "pending"))
        .test_support()
        .role(Role::List)
        .aria_label(name)
        .flex()
        .flex_col()
        .gap(Space::Xxs)
        .max_h(cx.density().rows_height(Row::OneLine, PENDING_ROWS))
        .overflow_y_scroll()
        .children(rows)
        .into_any_element()
}

/// The popover's form.
fn form(review: &FinishReview, dismiss: &PopoverDismiss, cx: &App) -> gpui_kit::AnyElement {
    let id = &review.id;
    let count = review.pending.len();
    let verdict = effective(review.verdict, &review.verdicts, review.own);
    let summary_text = review.summary.read(cx).value();
    let ready = can_submit(verdict, count, &summary_text) && !review.submitting;
    let labels = &review.labels;
    let pending = pending_list(id, &review.pending, labels.pending_list.clone(), cx);
    let radios = {
        let (handler, offered) = (review.on_verdict.clone(), review.verdicts.clone());
        offered
            .iter()
            .fold(
                RadioGroup::new(child(id, "verdict"), labels.verdict.clone()),
                |radios, offer| radios.option(offer.label(labels)),
            )
            .selected(offered.iter().position(|offer| *offer == verdict))
            .disabled(review.submitting)
            .on_change(move |index, window, cx| {
                if let (Some(handler), Some(verdict)) = (&handler, offered.get(*index)) {
                    handler(verdict, window, cx);
                }
            })
    };
    let submit = {
        let handler = review.on_submit.clone();
        Button::new(child(id, "submit"), labels.submit.clone())
            .variant(ButtonVariant::Primary)
            .size(ControlSize::Sm)
            .disabled(!ready)
            .loading(review.submitting)
            .on_click(move |_, window, cx| {
                if let Some(handler) = &handler {
                    handler(&verdict, window, cx);
                }
            })
    };
    let discard = review.on_discard.clone().map(|handler| {
        let dismiss = dismiss.clone();
        Button::new(child(id, "discard"), labels.discard.clone())
            .variant(ButtonVariant::Ghost)
            .size(ControlSize::Sm)
            .disabled(review.submitting)
            .on_click(move |_, window, cx| {
                handler(window, cx);
                dismiss.dismiss(window, cx);
            })
    });
    div()
        .id(child(id, "form"))
        .test_support()
        .role(Role::Form)
        .aria_label(labels.title.clone())
        .w(Width::Margin)
        .flex()
        .flex_col()
        .gap(Space::Sm)
        .child(
            div()
                .flex()
                .items_center()
                .gap(Space::Sm)
                .child(
                    Label::new(labels.title.clone())
                        .id(child(id, "title"))
                        .font_weight(FontWeight::MEDIUM)
                        .flex_1(),
                )
                .when(count > 0, |head| {
                    head.child(
                        Tag::new(child(id, "count"), (labels.pending)(count))
                            .variant(TagVariant::Warning)
                            .size(ControlSize::Sm),
                    )
                }),
        )
        .when(count > 0, |form| form.child(pending))
        .child(
            Textarea::new(child(id, "summary"), &review.summary, labels.summary.clone())
                .disabled(review.submitting)
                .prose(true),
        )
        // On your own change there is no verdict to give: it is a comment.
        .when(!review.own, |form| form.child(radios))
        .when(review.own, |form| {
            form.child(
                Label::secondary(labels.own_change.clone())
                    .id(child(id, "own"))
                    .typography(Typography::Sm),
            )
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(Space::Sm)
                .child(submit)
                .children(discard),
        )
        .into_any_element()
}

impl RenderOnce for FinishReview {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let count = self.pending.len();
        let label: SharedString = if count == 0 {
            self.labels.button.clone()
        } else {
            format!("{} · {count}", self.labels.button).into()
        };
        let trigger = Button::new(child(&self.id, "trigger"), label)
            .variant(ButtonVariant::Primary)
            .size(ControlSize::Sm);
        let (popover, default_open) = (child(&self.id, "popover"), self.default_open);
        let (open, on_open_change) = (self.open, self.on_open_change.clone());
        let review = Rc::new(self);
        Popover::dismissable(popover, trigger, move |dismiss, _, cx| form(&review, dismiss, cx))
            .side(PopoverSide::BelowEnd)
            .default_open(default_open)
            .when_some(open, Popover::open)
            .when_some(on_open_change, |popover, handler| {
                popover.on_open_change(move |open, window, cx| handler(open, window, cx))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_verdict_not_offered_gives_way_to_the_first_offered() {
        let gitlab = [Verdict::Comment, Verdict::Approve];
        assert_eq!(effective(Verdict::Approve, &gitlab, false), Verdict::Approve);
        assert_eq!(effective(Verdict::RequestChanges, &gitlab, false), Verdict::Comment);
        assert_eq!(
            effective(Verdict::Approve, &gitlab, true),
            Verdict::Comment,
            "your own change"
        );
        assert_eq!(
            effective(Verdict::Approve, &[], false),
            Verdict::Comment,
            "nothing offered"
        );
    }

    #[test]
    fn a_comment_only_review_needs_something_to_say() {
        assert!(!can_submit(Verdict::Comment, 0, "  "));
        assert!(can_submit(Verdict::Comment, 1, ""));
        assert!(can_submit(Verdict::Comment, 0, "Looks right."));
        assert!(can_submit(Verdict::Approve, 0, ""), "an approval says enough");
    }

    #[test]
    fn requesting_changes_needs_something_to_say() {
        assert!(!can_submit(Verdict::RequestChanges, 0, " "), "forges refuse it empty");
        assert!(can_submit(Verdict::RequestChanges, 1, ""));
        assert!(can_submit(Verdict::RequestChanges, 0, "Please add a test."));
    }
}
