//! What a click may do on an item, as its source offers it: each [`Action`] given its place in
//! the panel (the header, the merge box, the checks, the comment editor), its words, and
//! whether it asks first. Whatever kind offered it, an action is shown the same way.

use gargouille_model::{Action, MergeMethod, Section};
use gpui_kit::SharedString;

use crate::text;

/// Where an action is offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    /// With the item's other buttons, in its header.
    Header,
    /// In the merge box.
    Merge,
    /// At the end of the checks' title.
    Checks,
    /// The comment editor, at the end of the discussion.
    Editor,
}

/// The question asked before an outward write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Confirm {
    pub(crate) title: SharedString,
    pub(crate) description: SharedString,
    pub(crate) destructive: bool,
}

/// An action as the panel offers it. Several actions may be one button (the failed runs a
/// rerun starts again).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ActionShown {
    /// What a click performs, in order.
    pub(crate) actions: Vec<Action>,
    pub(crate) place: Place,
    /// Its element's id: `item-action-merge-squash`.
    pub(crate) id: SharedString,
    pub(crate) label: SharedString,
    /// The one action the place leads with.
    pub(crate) primary: bool,
    /// Offered, but the item cannot take it now (merging while blocked).
    pub(crate) disabled: bool,
    pub(crate) confirm: Option<Confirm>,
    /// What the margin says once it is done.
    pub(crate) done: SharedString,
}

/// `actions` as the panel offers them, for item `reference` with `sections`: done has its own
/// button, and a review is the code review's; the failed runs are rerun with one button.
/// How an action is offered: its place, its id's suffix, the translation keys of its label and
/// of what the margin says once it is done, and of the question asked first (title, why,
/// destructive).
type Offer = (
    Place,
    Option<&'static str>,
    &'static str,
    &'static str,
    Option<(&'static str, &'static str, bool)>,
);

/// How `action` is offered; `None` when it is not here (done has its own button, a review is
/// the code review's).
fn offer(action: &Action) -> Option<Offer> {
    Some(match action {
        Action::MarkDone | Action::Review { .. } => return None,
        Action::Comment { .. } => (Place::Editor, None, "action.comment", "action.done.comment", None),
        Action::Merge { method, .. } => {
            let (suffix, label) = match method {
                MergeMethod::Merge => ("merge", "action.merge.merge"),
                MergeMethod::Squash => ("squash", "action.merge.squash"),
                MergeMethod::Rebase => ("rebase", "action.merge.rebase"),
            };
            let ask = ("action.ask.merge", "action.ask.merge_why", false);
            (Place::Merge, Some(suffix), label, "action.done.merge", Some(ask))
        }
        Action::AutoMerge { enable: true, .. } => {
            let ask = ("action.ask.auto_merge", "action.ask.auto_merge_why", false);
            (
                Place::Merge,
                Some("on"),
                "action.auto_merge.on",
                "action.done.auto_merge_on",
                Some(ask),
            )
        }
        Action::AutoMerge { enable: false, .. } => (
            Place::Merge,
            Some("off"),
            "action.auto_merge.off",
            "action.done.auto_merge_off",
            None,
        ),
        Action::MergeQueue { add: true } => {
            let ask = ("action.ask.queue", "action.ask.queue_why", false);
            (
                Place::Merge,
                Some("add"),
                "action.queue.add",
                "action.done.queue_add",
                Some(ask),
            )
        }
        Action::MergeQueue { add: false } => (
            Place::Merge,
            Some("remove"),
            "action.queue.remove",
            "action.done.queue_remove",
            None,
        ),
        Action::UpdateBranch { rebase } => {
            let (suffix, label) = if *rebase {
                ("rebase", "action.update.rebase")
            } else {
                ("merge", "action.update.merge")
            };
            let ask = ("action.ask.update", "action.ask.update_why", false);
            (Place::Merge, Some(suffix), label, "action.done.update", Some(ask))
        }
        Action::RerunFailed { .. } => (Place::Checks, None, "action.rerun", "action.done.rerun", None),
        Action::ReadyForReview => {
            let ask = ("action.ask.ready", "action.ask.ready_why", false);
            (Place::Header, None, "action.ready", "action.done.ready", Some(ask))
        }
        Action::DeleteBranch => {
            let ask = ("action.ask.delete_branch", "action.ask.delete_branch_why", true);
            (
                Place::Header,
                None,
                "action.delete_branch",
                "action.done.delete_branch",
                Some(ask),
            )
        }
        Action::MarkRead => (Place::Header, None, "action.mark_read", "action.done.mark_read", None),
        Action::Unsubscribe => (
            Place::Header,
            None,
            "action.unsubscribe",
            "action.done.unsubscribe",
            None,
        ),
    })
}

/// `actions` as the panel offers them, for item `reference` with `sections`: done has its own
/// button, and a review is the code review's; the failed runs are rerun with one button.
pub(crate) fn shown(actions: &[Action], sections: &[Section], reference: &str) -> Vec<ActionShown> {
    let can_merge = sections.iter().find_map(|section| match section {
        Section::Merge(merge) => Some(merge.can_merge),
        _ => None,
    });
    let mut shown: Vec<ActionShown> = Vec::new();
    let mut merged_first = false;
    for action in actions {
        let Some((place, suffix, label, done, ask)) = offer(action) else {
            continue;
        };
        if let Action::RerunFailed { .. } = action
            && let Some(rerun) = shown
                .iter_mut()
                .find(|shown| matches!(shown.actions.first(), Some(Action::RerunFailed { .. })))
        {
            rerun.actions.push(action.clone());
            continue;
        }
        let merging = matches!(action, Action::Merge { .. });
        let primary = merging && !merged_first;
        merged_first |= merging;
        shown.push(ActionShown {
            actions: vec![action.clone()],
            place,
            id: match suffix {
                Some(suffix) => format!("item-action-{}-{suffix}", action.name()).into(),
                None => format!("item-action-{}", action.name()).into(),
            },
            label: text(label),
            primary,
            disabled: merging && can_merge == Some(false),
            confirm: ask.map(|(title, why, destructive)| Confirm {
                title: rust_i18n::t!(title, reference = reference).into_owned().into(),
                description: text(why),
                destructive,
            }),
            done: text(done),
        });
    }
    shown
}

#[cfg(test)]
mod tests {
    use gargouille_model::{MergeStatus, Mergeability};

    use super::*;

    fn merge_box(can_merge: bool) -> Section {
        Section::Merge(Mergeability {
            status: MergeStatus::Clean,
            can_merge,
            can_bypass: false,
            can_update_branch: false,
            methods: vec![MergeMethod::Squash, MergeMethod::Merge],
            head_sha: "abc".into(),
            auto_merge: false,
            queue: None,
        })
    }

    fn merge(method: MergeMethod) -> Action {
        Action::Merge {
            method,
            head_sha: "abc".into(),
            message: None,
        }
    }

    #[test]
    fn each_action_has_its_place_and_the_outward_ones_ask() {
        let actions = [
            Action::MarkDone,
            Action::Comment { body: String::new() },
            merge(MergeMethod::Squash),
            merge(MergeMethod::Merge),
            Action::RerunFailed { run_id: "1".into() },
            Action::RerunFailed { run_id: "2".into() },
            Action::ReadyForReview,
            Action::AutoMerge {
                enable: false,
                method: None,
            },
        ];
        let shown = shown(&actions, &[merge_box(true)], "acme/widget#1");
        let places: Vec<_> = shown
            .iter()
            .map(|shown| (shown.id.as_ref(), shown.place, shown.primary, shown.confirm.is_some()))
            .collect();
        assert_eq!(
            places,
            [
                ("item-action-comment", Place::Editor, false, false),
                ("item-action-merge-squash", Place::Merge, true, true),
                ("item-action-merge-merge", Place::Merge, false, true),
                ("item-action-rerun_failed", Place::Checks, false, false),
                ("item-action-ready_for_review", Place::Header, false, true),
                ("item-action-auto_merge-off", Place::Merge, false, false),
            ]
        );
        assert_eq!(shown[3].actions.len(), 2, "one button reruns every failed run");
        assert_eq!(
            shown[1].confirm.as_ref().unwrap().title,
            "Merge acme/widget#1?",
            "it names what it merges"
        );
    }

    #[test]
    fn merging_is_offered_disabled_while_the_merge_box_says_it_cannot() {
        let blocked = shown(&[merge(MergeMethod::Squash)], &[merge_box(false)], "x");
        assert!(blocked[0].disabled);
        let ready = shown(&[merge(MergeMethod::Squash)], &[merge_box(true)], "x");
        assert!(!ready[0].disabled);
    }
}
