//! Finishing a review, open at its button: pending comments, nothing to send, your own change,
//! being sent, a source with only Comment and Approve. Real public data: a comment on tokio-rs/tokio#8870.

#![expect(
    clippy::disallowed_methods,
    reason = "a story's canvas is a fixed size, not part of the interface"
)]

use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Window, div, rems, size};

use super::Story;
use crate::tokens::Width;
use crate::{FinishReview, FinishReviewLabels, PendingComment, TextareaState, Verdict};

pub(super) fn stories() -> Vec<Story> {
    let story = |name, height: f32, render| Story {
        component: "FinishReview",
        name,
        size: size(rems(36.), rems(height)),
        render,
    };
    vec![
        story("finish-review", 30., |window, cx| {
            finish_review("fr", Finish::Pending, window, cx)
        }),
        story("finish-review-empty", 26., |window, cx| {
            finish_review("fr-empty", Finish::Empty, window, cx)
        }),
        story("finish-review-own", 30., |window, cx| {
            finish_review("fr-own", Finish::Own, window, cx)
        }),
        story("finish-review-submitting", 30., |window, cx| {
            finish_review("fr-sending", Finish::Submitting, window, cx)
        }),
        story("finish-review-two-verdicts", 30., |window, cx| {
            finish_review("fr-two", Finish::TwoVerdicts, window, cx)
        }),
    ]
}

/// Finishing a review's words, in English.
pub(super) fn finish_review_labels() -> FinishReviewLabels {
    FinishReviewLabels {
        button: "Finish review".into(),
        title: "Finish your review".into(),
        pending: Rc::new(|count| format!("{count} pending").into()),
        pending_list: "Pending comments".into(),
        summary: "Summary".into(),
        verdict: "Verdict".into(),
        comment: "Comment".into(),
        approve: "Approve".into(),
        request_changes: "Request changes".into(),
        submit: "Submit review".into(),
        discard: "Discard".into(),
        own_change: "Your own change: you can comment, not approve it or request changes.".into(),
    }
}

/// A toolbar's end: what opens there stays in the window.
fn at_end(element: impl IntoElement) -> AnyElement {
    div().w_full().flex().justify_end().child(element).into_any_element()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Finish {
    Pending,
    Empty,
    Own,
    Submitting,
    /// A source with no "Request changes", as GitLab.
    TwoVerdicts,
}

fn finish_review(id: &'static str, finish: Finish, window: &mut Window, cx: &mut App) -> AnyElement {
    let summary = window.use_keyed_state((ElementId::from(id), "summary"), cx, |window, cx| {
        TextareaState::new(window, cx)
            .placeholder("Leave a summary (optional)")
            .rows(3)
    });
    let pending = if finish == Finish::Empty {
        Vec::new()
    } else {
        vec![PendingComment::new(
            "harness.rs:87",
            "Could DropRef live beside RawTask, so that wake_by_ref can use the same guard?",
        )]
    };
    at_end(
        div().w(Width::Margin).flex().justify_end().child(
            FinishReview::new(id, &summary, finish_review_labels())
                .pending(pending)
                .when(finish == Finish::TwoVerdicts, |review| {
                    review.verdicts([Verdict::Comment, Verdict::Approve])
                })
                .verdict(match finish {
                    Finish::Pending | Finish::Submitting | Finish::TwoVerdicts => Verdict::Approve,
                    Finish::Empty | Finish::Own => Verdict::Comment,
                })
                .own_change(finish == Finish::Own)
                .submitting(finish == Finish::Submitting)
                .on_verdict(|_, _, _| {})
                .on_submit(|_, _, _| {})
                .on_discard(|_, _| {})
                .default_open(true),
        ),
    )
}
