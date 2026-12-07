//! GitLab's references in a text: its links, `group/project!34` and `group/project#12`, and
//! `!34` and `#12` in the home project. Unlike GitHub, the marker tells a merge request (`!`) from
//! an issue (`#`).

use std::sync::LazyLock;

use gargouille_model::ItemKey;
use gargouille_source::{Found, ReferenceContext, SourceKind, links, starts_reference};
use regex::Regex;

use crate::KIND;

static QUALIFIED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"([A-Za-z0-9][A-Za-z0-9_.-]*(?:/[A-Za-z0-9][A-Za-z0-9_.-]*)+)([!#])([0-9]+)\b")
        .expect("a valid pattern")
});
static BARE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([!#])([0-9]+)\b").expect("a valid pattern"));

/// The item `marker` (`!` or `#`) and `number` name in `path` on `host`.
fn key(host: &str, path: &str, marker: &str, number: u64) -> ItemKey {
    if marker == "!" {
        ItemKey::change(KIND, host, path, number)
    } else {
        ItemKey::issue(KIND, host, path, number)
    }
}

pub(crate) fn find(kind: &dyn SourceKind, text: &str, context: &ReferenceContext) -> Vec<Found> {
    let mut found: Vec<Found> = links(text)
        .filter_map(|(range, link)| {
            kind.parse_link(link).map(|key| Found {
                range,
                candidates: vec![key],
            })
        })
        .collect();
    let hosts = context.hosts_of(KIND, "gitlab.com");
    for capture in QUALIFIED.captures_iter(text) {
        let whole = capture.get(0).expect("the whole match");
        if !starts_reference(text, whole.start()) {
            continue;
        }
        let Ok(number) = capture[3].parse() else { continue };
        let candidates = hosts
            .iter()
            .map(|host| key(host, &capture[1], &capture[2], number))
            .collect();
        found.push(Found {
            range: whole.range(),
            candidates,
        });
    }
    if let Some(home) = context.home_of(KIND) {
        for capture in BARE.captures_iter(text) {
            let whole = capture.get(0).expect("the whole match");
            if !starts_reference(text, whole.start()) {
                continue;
            }
            let Ok(number) = capture[2].parse() else { continue };
            found.push(Found {
                range: whole.range(),
                candidates: vec![key(home.host(), home.path(), &capture[1], number)],
            });
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use gargouille_source::{Container, SourceHost};

    use super::*;
    use crate::GitLab;

    fn spans(text: &str, context: &ReferenceContext) -> Vec<(String, Vec<String>)> {
        find(&GitLab, text, context)
            .into_iter()
            .map(|found| {
                (
                    text[found.range].to_owned(),
                    found.candidates.iter().map(ToString::to_string).collect(),
                )
            })
            .collect()
    }

    fn context() -> ReferenceContext {
        ReferenceContext {
            home: Some(ItemKey::change(KIND, "gitlab.acme.com", "group/app", 88)),
            hosts: vec![SourceHost {
                kind: KIND.into(),
                host: "gitlab.acme.com".into(),
            }],
            ..ReferenceContext::default()
        }
    }

    #[test]
    fn a_link_to_a_self_hosted_instance_is_one_item() {
        let found = spans(
            "see https://gitlab.acme.com/group/sub/app/-/merge_requests/9",
            &ReferenceContext::default(),
        );
        assert_eq!(found[0].1, ["gitlab:gitlab.acme.com/group/sub/app!9"]);
    }

    #[test]
    fn the_marker_tells_a_merge_request_from_an_issue() {
        let found = spans("group/app!34 and group/sub/app#12", &context());
        assert_eq!(found[0].1, ["gitlab:gitlab.acme.com/group/app!34"]);
        assert_eq!(found[1].1, ["gitlab:gitlab.acme.com/group/sub/app#12"]);
    }

    #[test]
    fn bare_references_are_read_in_the_home_project_only() {
        assert_eq!(spans("needs !103", &ReferenceContext::default()), []);
        let found = spans("needs !103, fixes #7", &context());
        assert_eq!(found[0].1, ["gitlab:gitlab.acme.com/group/app!103"]);
        assert_eq!(found[1].1, ["gitlab:gitlab.acme.com/group/app#7"]);
    }

    #[test]
    fn an_exclamation_after_a_word_is_not_a_reference() {
        assert_eq!(spans("wow!3", &context()), []);
    }

    #[test]
    fn an_issue_is_written_with_a_hash_a_merge_request_with_a_bang_and_read_back() {
        let context = ReferenceContext {
            hosts: vec![SourceHost {
                kind: KIND.into(),
                host: "gitlab.acme.com".into(),
            }],
            containers: vec![Container {
                kind: KIND.into(),
                host: "gitlab.acme.com".into(),
                path: "group/sub/app".into(),
            }],
            ..ReferenceContext::default()
        };
        for (key, expected) in [
            (
                ItemKey::issue(KIND, "gitlab.acme.com", "group/sub/app", 12),
                "group/sub/app#12",
            ),
            (
                ItemKey::change(KIND, "gitlab.acme.com", "group/sub/app", 34),
                "group/sub/app!34",
            ),
        ] {
            let written = GitLab.reference(&key);
            assert_eq!(written, expected, "{key}");
            let found = GitLab.find_references(&written, &context);
            assert_eq!(found.len(), 1, "{written}");
            assert_eq!(found[0].range, 0..written.len());
            assert_eq!(
                found[0].candidates,
                std::slice::from_ref(&key),
                "{key} read back from {written}"
            );
        }
    }
}
