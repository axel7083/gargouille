//! Sample sources for the stories and mockups: fake data, like `acme/widget`. The app's come
//! from the source crates (`SourceKind::identity`).

use gargouille_model::{Reaction, SourceIdentity};

/// A sample forge with GitHub's look: [Simple Icons](https://simpleicons.org) 15.22.0, CC0.
pub const GITHUB: SourceIdentity = SourceIdentity {
    id: "sample-github",
    name: "GitHub",
    mark: include_bytes!("../assets/samples/github.svg"),
    color_light: 0x18_17_17,
    color_dark: 0xF0_F6_FC,
    reactions: GITHUB_REACTIONS,
};

/// A sample forge with GitLab's look: Simple Icons 15.22.0, CC0.
pub const GITLAB: SourceIdentity = SourceIdentity {
    id: "sample-gitlab",
    name: "GitLab",
    mark: include_bytes!("../assets/samples/gitlab.svg"),
    color_light: 0xE2_43_29,
    color_dark: 0xFC_6D_26,
    reactions: GITLAB_REACTIONS,
};

/// A sample tracker with Jira's look: Simple Icons 15.22.0, CC0.
pub const JIRA: SourceIdentity = SourceIdentity {
    id: "sample-jira",
    name: "Jira",
    mark: include_bytes!("../assets/samples/jira.svg"),
    color_light: 0x00_52_CC,
    color_dark: 0x4C_9A_FF,
    reactions: &[],
};

/// GitHub's eight reactions, as a sample forge with its look offers them.
pub const GITHUB_REACTIONS: &[Reaction] = &[
    Reaction::new("+1", "👍", "Thumbs up"),
    Reaction::new("-1", "👎", "Thumbs down"),
    Reaction::new("laugh", "😄", "Laugh"),
    Reaction::new("hooray", "🎉", "Hooray"),
    Reaction::new("confused", "😕", "Confused"),
    Reaction::new("heart", "❤", "Heart"),
    Reaction::new("rocket", "🚀", "Rocket"),
    Reaction::new("eyes", "👀", "Eyes"),
];

/// GitLab's award emoji offered first, as a sample forge with its look offers them.
pub const GITLAB_REACTIONS: &[Reaction] = &[
    Reaction::new("thumbsup", "👍", "Thumbs up"),
    Reaction::new("thumbsdown", "👎", "Thumbs down"),
    Reaction::new("smile", "😄", "Smile"),
    Reaction::new("tada", "🎉", "Tada"),
    Reaction::new("confused", "😕", "Confused"),
    Reaction::new("heart", "❤", "Heart"),
    Reaction::new("rocket", "🚀", "Rocket"),
    Reaction::new("eyes", "👀", "Eyes"),
    Reaction::new("joy", "😂", "Joy"),
    Reaction::new("clap", "👏", "Clap"),
    Reaction::new("fire", "🔥", "Fire"),
    Reaction::new("100", "💯", "Hundred points"),
    Reaction::new("white_check_mark", "✅", "Check mark"),
];
