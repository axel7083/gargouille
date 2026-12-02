use std::borrow::Cow;

use gpui_kit::assets::icon_assets;
use gpui_kit::{AssetSource, SharedString};

icon_assets!(
    Icons,
    [
        CircleCheckBig,
        CircleDot,
        CircleSlash,
        CircleQuestionMark,
        Clock,
        ListChecks,
        GitCommitHorizontal,
        GitBranch,
        GitMerge,
        GitPullRequest,
        GitPullRequestClosed,
        GitPullRequestDraft,
        Sparkles,
        Ticket,
        TicketCheck,
    ]
);

/// The marks of the sources: [Simple Icons](https://simpleicons.org) 15.22.0, CC0
/// (`assets/icons/sources`).
const SOURCE_MARKS: [(&str, &[u8]); 3] = [
    (
        "icons/sources/github.svg",
        include_bytes!("../assets/icons/sources/github.svg"),
    ),
    (
        "icons/sources/gitlab.svg",
        include_bytes!("../assets/icons/sources/gitlab.svg"),
    ),
    (
        "icons/sources/jira.svg",
        include_bytes!("../assets/icons/sources/jira.svg"),
    ),
];

/// The app's assets: gpui-kit's own (its components' icons), then the icons our components add.
/// Register it with `application().with_assets(Assets)`.
#[derive(Debug, Clone, Copy, Default)]
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        // Ours first: gpui-kit's source fails, rather than finding nothing, on a path it lacks.
        if let Some((_, svg)) = SOURCE_MARKS.iter().find(|(mark, _)| *mark == path) {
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
            gpui_kit::component::IconName::Inbox.path(),
        ] {
            assert!(Assets.load(&path).unwrap().is_some_and(|svg| !svg.is_empty()), "{path}");
        }
    }
}
