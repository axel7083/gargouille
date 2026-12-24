//! The groups of the inbox, wherever an item is shown: which one holds it, and moving it to
//! another by hand.

use gargouille_engine::{BriefGroup, Engine, Origin};
use gargouille_model::{Care, ItemKey};

use super::Row;
use crate::text;

/// A group of the inbox: by care, or, when a model briefs the items, as the agent sorted them
/// ([`Group::sorted`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    /// What needs the user, not done.
    NeedsMe,
    /// Sorted by the agent, "Dismissed", not done: what a brief says needs nothing of the user
    /// ([`Care::NeedsMe`] and [`BriefGroup::Handled`]), and what the rules ruled out
    /// ([`Care::Dismissed`]). A group, not that care: by care, what the rules ruled out is in
    /// Done, and an item moved to Dismissed by hand would be [`Care::Later`].
    Dismissed,
    /// What can wait, not done; sorted by the agent, what is for the user's information.
    Later,
    /// What is done; without a model, what is not for the user too.
    Done,
}

/// How many groups there are, at most.
pub(crate) const GROUPS: usize = 4;

impl Group {
    /// Its place in what is kept by group, an array of [`GROUPS`]: not its place in the list
    /// ([`Self::order`]).
    pub(crate) fn index(self) -> usize {
        match self {
            Self::NeedsMe => 0,
            Self::Dismissed => 1,
            Self::Later => 2,
            Self::Done => 3,
        }
    }

    /// Every group, each at its [`Self::index`].
    pub(crate) const ALL: [Self; GROUPS] = [Self::NeedsMe, Self::Dismissed, Self::Later, Self::Done];

    /// The groups, in the list's order: sorted by the agent (`agent`), or by care.
    #[must_use]
    pub fn order(agent: bool) -> &'static [Self] {
        if agent {
            &[Self::NeedsMe, Self::Later, Self::Dismissed, Self::Done]
        } else {
            &[Self::NeedsMe, Self::Later, Self::Done]
        }
    }

    /// The group `row` is in, by care.
    #[must_use]
    pub fn of(row: &Row) -> Self {
        match row.care {
            _ if row.done => Self::Done,
            Care::NeedsMe => Self::NeedsMe,
            Care::Later => Self::Later,
            // Not for the user: out of the way, with what is done.
            Care::Dismissed => Self::Done,
        }
    }

    /// The group `row` is in: sorted by the agent (`agent`: a model briefs the items) or by care.
    /// Sorted by the agent, what needs the user goes where its brief says, unless the user moved
    /// it by hand; what the rules ruled out is dismissed.
    #[must_use]
    pub fn sorted(row: &Row, agent: bool) -> Self {
        if !agent || row.done {
            return Self::of(row);
        }
        match row.care {
            Care::NeedsMe => match gargouille_engine::agent_group(row.care, row.moved, row.group, agent) {
                Some(BriefGroup::Handled) => Self::Dismissed,
                Some(BriefGroup::Fyi) => Self::Later,
                Some(BriefGroup::NeedsYou) | None => Self::NeedsMe,
            },
            Care::Later => Self::Later,
            Care::Dismissed => Self::Dismissed,
        }
    }

    /// Where its items come in what `@` suggests: what needs the user, what is worth knowing,
    /// what was dismissed, what is done: the list's order.
    #[must_use]
    pub fn suggestion_rank(self) -> usize {
        match self {
            Self::NeedsMe => 0,
            Self::Later => 1,
            Self::Dismissed => 2,
            Self::Done => 3,
        }
    }

    /// The care that puts an item not done in it; none for Done (done is marked, not a care).
    /// Dismissed is what needs nothing now: later.
    fn care(self) -> Option<Care> {
        match self {
            Self::NeedsMe => Some(Care::NeedsMe),
            Self::Later | Self::Dismissed => Some(Care::Later),
            Self::Done => None,
        }
    }

    /// Its id, in element ids.
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::NeedsMe => "needs-me",
            Self::Dismissed => "dismissed",
            Self::Later => "later",
            Self::Done => "done",
        }
    }

    /// The translation key of its name, sorted by the agent (`agent`) or by care.
    pub(crate) fn label_key(self, agent: bool) -> &'static str {
        match (self, agent) {
            (Self::NeedsMe, false) => "inbox.group.needs-me",
            (Self::NeedsMe, true) => "inbox.group.needs-you",
            (Self::Dismissed, _) => "inbox.group.dismissed",
            (Self::Later, false) => "inbox.group.later",
            (Self::Later, true) => "inbox.group.fyi",
            (Self::Done, _) => "inbox.group.done",
        }
    }

    /// What a menu says to move an item to it: "Move to" and its name, sorted by the agent
    /// (`agent`) or by care.
    pub(crate) fn move_label(self, agent: bool) -> String {
        rust_i18n::t!("inbox.move", group = text(self.label_key(agent))).into_owned()
    }
}

/// Whether moving an item from `from` (marked done or not: `done`) to `to` changes anything:
/// Done always does (it marks done, or not done); a group it is in already does not, unless it
/// is marked done (then it is in no other group).
pub(crate) fn moves(from: Group, to: Group, done: bool) -> bool {
    to == Group::Done || to != from || done
}

/// Moves `key` (marked done or not: `done`) to `group` by hand: Needs me and Later take it out of
/// done; Done marks it done, or not done when it is.
pub(crate) fn move_to(engine: &Engine, key: ItemKey, group: Group, done: bool) -> gargouille_engine::Handle<()> {
    match group.care() {
        Some(care) => engine.move_to(key, care),
        None if done => engine.reopen(key),
        None => engine.mark_done(key, Origin::Click),
    }
}

#[cfg(test)]
mod tests {
    use gargouille_model::{ItemState, ItemType};
    use gpui_kit::SharedString;

    use super::*;

    fn row(care: Care, done: bool) -> Row {
        Row {
            key: ItemKey::change("fake", "example.com", "acme/widget", 1),
            title: "Change 1".into(),
            item_type: ItemType::PullRequest,
            state: ItemState::Open,
            care,
            reference: SharedString::default(),
            reason: None,
            author: None,
            author_picture: None,
            brief: None,
            time: (SharedString::default(), SharedString::default()),
            group: None,
            moved: false,
            done,
            url: None,
        }
    }

    fn briefed(care: Care, group: Option<BriefGroup>, moved: bool) -> Row {
        Row {
            group,
            moved,
            ..row(care, false)
        }
    }

    #[test]
    fn each_group_is_at_its_index() {
        for (at, group) in Group::ALL.into_iter().enumerate() {
            assert_eq!(group.index(), at, "{group:?}");
        }
    }

    #[test]
    fn sorted_by_the_agent_the_briefs_group_wins_unless_the_user_moved_it() {
        let sorted = |row: &Row| Group::sorted(row, true);
        assert_eq!(sorted(&briefed(Care::NeedsMe, None, false)), Group::NeedsMe);
        assert_eq!(
            sorted(&briefed(Care::NeedsMe, Some(BriefGroup::NeedsYou), false)),
            Group::NeedsMe
        );
        assert_eq!(
            sorted(&briefed(Care::NeedsMe, Some(BriefGroup::Handled), false)),
            Group::Dismissed
        );
        assert_eq!(
            sorted(&briefed(Care::NeedsMe, Some(BriefGroup::Fyi), false)),
            Group::Later,
            "for your information"
        );
        assert_eq!(
            sorted(&briefed(Care::NeedsMe, Some(BriefGroup::Handled), true)),
            Group::NeedsMe,
            "moved by hand: the user's verdict holds"
        );
        assert_eq!(sorted(&briefed(Care::Later, None, false)), Group::Later);
        assert_eq!(
            sorted(&briefed(Care::Dismissed, None, false)),
            Group::Dismissed,
            "ruled out by the rules: dismissed"
        );
        assert_eq!(sorted(&row(Care::NeedsMe, true)), Group::Done);
    }

    #[test]
    fn without_a_model_the_groups_are_the_cares() {
        let classic = |row: &Row| Group::sorted(row, false);
        assert_eq!(
            classic(&briefed(Care::NeedsMe, Some(BriefGroup::Handled), false)),
            Group::NeedsMe
        );
        assert_eq!(classic(&briefed(Care::Dismissed, None, false)), Group::Done);
        assert_eq!(
            Group::order(false),
            [Group::NeedsMe, Group::Later, Group::Done].as_slice()
        );
        assert_eq!(
            Group::order(true),
            [Group::NeedsMe, Group::Later, Group::Dismissed, Group::Done].as_slice()
        );
        for agent in [false, true] {
            for group in Group::order(agent) {
                let key = group.label_key(agent);
                assert_ne!(crate::text(key).as_ref(), key, "no text for {key}");
            }
        }
        assert_eq!(crate::text(Group::NeedsMe.label_key(true)).as_ref(), "Needs you");
        assert_eq!(crate::text(Group::Dismissed.label_key(true)).as_ref(), "Dismissed");
        assert_eq!(
            crate::text(Group::Later.label_key(true)).as_ref(),
            "For your information"
        );
    }
}
