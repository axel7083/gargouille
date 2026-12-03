//! Sample sources for the stories and mockups: fake data, like `acme/widget`. The app's come
//! from the source crates (`SourceKind::identity`).

use gargouille_model::SourceIdentity;

/// A sample forge with GitHub's look: [Simple Icons](https://simpleicons.org) 15.22.0, CC0.
pub const GITHUB: SourceIdentity = SourceIdentity {
    id: "sample-github",
    name: "GitHub",
    mark: include_bytes!("../assets/samples/github.svg"),
    color_light: 0x18_17_17,
    color_dark: 0xF0_F6_FC,
};

/// A sample forge with GitLab's look: Simple Icons 15.22.0, CC0.
pub const GITLAB: SourceIdentity = SourceIdentity {
    id: "sample-gitlab",
    name: "GitLab",
    mark: include_bytes!("../assets/samples/gitlab.svg"),
    color_light: 0xE2_43_29,
    color_dark: 0xFC_6D_26,
};

/// A sample tracker with Jira's look: Simple Icons 15.22.0, CC0.
pub const JIRA: SourceIdentity = SourceIdentity {
    id: "sample-jira",
    name: "Jira",
    mark: include_bytes!("../assets/samples/jira.svg"),
    color_light: 0x00_52_CC,
    color_dark: 0x4C_9A_FF,
};
