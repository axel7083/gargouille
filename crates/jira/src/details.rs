//! A ticket's details, as sections.

use gargouille_model::{Comment, Discussion, Fact, ItemKey, Link, Relation, Section, Timestamp, Transition};
use gargouille_source::Result;
use gargouille_source::http::Request;

use crate::{JiraConnector, KIND, api, text, time};

/// The latest comments kept: the rows count them from the source's total.
const COMMENTS: usize = gargouille_model::LATEST_COMMENTS;
/// The fields the panel reads.
const FIELDS: &str =
    "summary,status,issuetype,priority,assignee,reporter,fixVersions,parent,issuelinks,description,comment";

/// Description, facts, links, the latest comments of ticket `key`, and where it may move next.
pub(crate) async fn ticket(connector: &JiraConnector, key: &str) -> Result<Vec<Section>> {
    let issue: api::Issue = connector
        .read
        .send(
            Request::get(format!("/issue/{key}"))
                .query("fields", FIELDS)
                .query("expand", "transitions"),
        )
        .await?
        .json()?;
    let fields = issue.fields;
    let status = fields.status.as_ref().map(|status| status.name.clone());
    // Where it is already is no move.
    let transitions: Vec<Transition> = issue
        .transitions
        .into_iter()
        .filter_map(|transition| {
            let to = transition.to?.name;
            (Some(&to) != status.as_ref()).then_some(Transition { id: transition.id, to })
        })
        .collect();

    let mut facts = Vec::new();
    let mut fact = |label: &str, value: Option<String>| {
        if let Some(value) = value.filter(|value| !value.is_empty()) {
            facts.push(Fact {
                label: label.to_owned(),
                value,
                branch: None,
            });
        }
    };
    fact("status", fields.status.as_ref().map(|status| status.name.clone()));
    fact("type", fields.issuetype.as_ref().map(|kind| kind.name.clone()));
    fact(
        "priority",
        fields.priority.as_ref().map(|priority| priority.name.clone()),
    );
    fact(
        "assignee",
        fields.assignee.as_ref().map(|user| user.display_name.clone()),
    );
    fact(
        "reporter",
        fields.reporter.as_ref().map(|user| user.display_name.clone()),
    );
    let versions: Vec<&str> = fields
        .fix_versions
        .iter()
        .map(|version| version.name.as_str())
        .collect();
    fact("fix versions", Some(versions.join(", ")));

    let ticket = |key: &str| ItemKey::ticket(KIND, &connector.host, key);
    let mut links: Vec<Link> = fields
        .parent
        .iter()
        .map(|parent| Link {
            relation: Relation::Parent,
            key: ticket(&parent.key),
        })
        .collect();
    links.extend(fields.issuelinks.iter().filter_map(|link| {
        let blocks = link.kind.name.eq_ignore_ascii_case("blocks");
        match (&link.outward_issue, &link.inward_issue) {
            (Some(other), _) => Some(Link {
                relation: if blocks { Relation::Blocks } else { Relation::Related },
                key: ticket(&other.key),
            }),
            (None, Some(other)) => Some(Link {
                relation: if blocks { Relation::BlockedBy } else { Relation::Related },
                key: ticket(&other.key),
            }),
            (None, None) => None,
        }
    }));

    // Without the field, how many there are is not known.
    let (comments, total) = fields
        .comment
        .map_or((Vec::new(), None), |comments| (comments.comments, Some(comments.total)));
    let mut comments: Vec<Comment> = comments
        .into_iter()
        .map(|comment| Comment {
            id: comment.id,
            author_is_bot: comment.author.as_ref().is_some_and(api::User::is_bot),
            avatar: comment.author.as_ref().and_then(api::User::avatar),
            author: comment.author.map_or_default(|author| author.display_name),
            body: text::plain(&comment.body),
            at: time(&comment.created).unwrap_or(Timestamp(0)),
        })
        .collect();
    let skip = comments.len().saturating_sub(COMMENTS);
    comments.drain(..skip);

    Ok(vec![
        Section::Description(text::plain(&fields.description)),
        Section::Facts(facts),
        Section::Links(links),
        Section::Discussion(Discussion { comments, total }),
        Section::Transitions(transitions),
    ])
}
