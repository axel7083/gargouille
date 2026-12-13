use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::RwLock;

use gargouille_model::SourceIdentity;

use gpui_kit::assets::icon_assets;
use gpui_kit::{AssetSource, SharedString};

icon_assets!(
    Icons,
    [
        ArrowRightLeft,
        Brain,
        Circle,
        CircleDashed,
        CirclePause,
        FilePen,
        MessageCircle,
        MessageCircleQuestionMark,
        Repeat,
        Reply,
        ShieldCheck,
        ShieldQuestionMark,
        SquareSlash,
        SquareTerminal,
        Trash,
        Wrench,
        CircleCheckBig,
        CircleDot,
        CircleSlash,
        CircleQuestionMark,
        Clock,
        ListChecks,
        GitCommitHorizontal,
        GitBranch,
        FolderGit2,
        FileDiff,
        Link,
        GitMerge,
        GitPullRequest,
        GitPullRequestClosed,
        GitPullRequestDraft,
        Sparkles,
        ListFilter,
        SquarePlus,
        Ticket,
        TicketCheck,
        // Renaming something: a session, a view.
        Pencil,
        // Ending a session for good (closing it, not stopping a turn).
        Power,
        // Settings: the connections section.
        Plug,
        // An AI provider's row: an endpoint serving models.
        Server,
        // Reviewing a change: its folders folded all at once, the comments on its files.
        ChevronsDownUp,
        MessageSquare,
        // A comment on a whole file; adding a reaction to a comment.
        MessageSquarePlus,
        FaceSlightlySmilingPlus,
        // Where a new session runs: a scratch folder, a new worktree, a repository to clone, and
        // a search that found nothing.
        FolderDot,
        GitBranchPlus,
        Download,
        SearchX,
    ]
);

/// The marks of the sources, by path: each source crate gives its own (`SourceIdentity::mark`),
/// registered the first time one is drawn.
static MARKS: RwLock<BTreeMap<String, &'static [u8]>> = RwLock::new(BTreeMap::new());

/// The asset path of `source`'s mark, registering it on first use.
pub(crate) fn source_mark(source: &SourceIdentity) -> SharedString {
    let path = format!("sources/{}.svg", source.id);
    let known = MARKS.read().is_ok_and(|marks| marks.contains_key(&path));
    if !known && let Ok(mut marks) = MARKS.write() {
        marks.insert(path.clone(), source.mark);
    }
    path.into()
}

/// The app's assets: gpui-kit's own (its components' icons), then the icons our components add.
/// Register it with `application().with_assets(Assets)`.
#[derive(Debug, Clone, Copy, Default)]
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        // Ours first: gpui-kit's source fails, rather than finding nothing, on a path it lacks.
        if let Some(svg) = MARKS.read().ok().and_then(|marks| marks.get(path).copied()) {
            return Ok(Some(Cow::Borrowed(svg)));
        }
        match Icons.load(path)? {
            Some(found) => Ok(Some(found)),
            None => gpui_kit::assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> gpui_kit::Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::Assets.list(path)?;
        paths.extend(Icons.list(path)?);
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::IconNamed as _;

    use super::*;

    #[test]
    fn our_icons_and_the_kits_both_load() {
        for path in [
            gpui_kit::assets::IconName::GitPullRequest.path(),
            gpui_kit::assets::IconName::Ticket.path(),
            gpui_kit::assets::IconName::Pencil.path(),
            gpui_kit::assets::IconName::Power.path(),
            gpui_kit::component::IconName::Inbox.path(),
        ] {
            assert!(Assets.load(&path).unwrap().is_some_and(|svg| !svg.is_empty()), "{path}");
        }
    }

    #[test]
    fn where_a_session_runs_has_its_icons() {
        use gpui_kit::assets::IconName;
        for icon in [
            IconName::FolderDot,
            IconName::GitBranchPlus,
            IconName::Download,
            IconName::SearchX,
        ] {
            let path = icon.path();
            assert!(Assets.load(&path).unwrap().is_some_and(|svg| !svg.is_empty()), "{path}");
        }
    }
}
