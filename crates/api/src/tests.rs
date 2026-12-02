use std::collections::HashSet;

use gargouille_engine::{FeedStatus, Notification, Status};
use gargouille_model::{ItemKey, Revision};
use gargouille_store::{Change, Entity};

use crate::sse::{Decoder, encode};
use crate::{API_VERSION, Endpoint, Event, Version};

fn key() -> ItemKey {
    ItemKey::change("github", "github.com", "acme/widget", 12)
}

fn events() -> Vec<Event> {
    vec![
        Event::Changes {
            revision: Revision(42),
            changes: vec![Change {
                entity: Entity::ItemState,
                key: key().to_string(),
            }],
            rows: Vec::new(),
        },
        Event::Notification(Notification {
            key: key(),
            title: "Add a cache".into(),
            url: "https://github.com/acme/widget/pull/12".into(),
        }),
        Event::Status(Status {
            ready: true,
            feeds: [(
                "inbox".to_owned(),
                FeedStatus {
                    polls: 3,
                    ..FeedStatus::default()
                },
            )]
            .into(),
            ..Status::default()
        }),
        Event::Reset { revision: Revision(7) },
    ]
}

#[test]
fn every_event_goes_through_a_stream_in_any_chunks() {
    let stream: String = events().iter().map(encode).collect::<String>() + ": keep-alive\n\n";
    let mut decoder = Decoder::default();
    let mut read = Vec::new();
    // Chunks that cut frames anywhere, as a socket delivers them.
    for chunk in stream.as_bytes().chunks(7) {
        read.extend(decoder.feed(std::str::from_utf8(chunk).unwrap()));
    }
    let read: Vec<Event> = read.into_iter().map(Result::unwrap).collect();
    assert_eq!(read, events());
    assert_eq!(decoder.last_id(), Some("42"), "the revision to resume from");
}

#[test]
fn a_changes_frame_carries_its_revision_as_its_id() {
    let frame = encode(&events()[0]);
    assert!(frame.starts_with("id: 42\nevent: changes\ndata: {"), "{frame}");
    assert!(frame.ends_with("\n\n"));
    assert!(!encode(&events()[1]).contains("id:"), "only changes resume");
}

#[test]
fn a_frame_that_is_not_an_event_is_an_error_for_itself_only() {
    let mut decoder = Decoder::default();
    let read = decoder.feed(&format!(
        "event: what\ndata: {{\"event\":\"what\"}}\n\n{}",
        encode(&events()[3])
    ));
    assert!(read[0].is_err());
    assert_eq!(read[1].as_ref().unwrap(), &events()[3]);
}

#[test]
fn routes_are_unique_and_versions_must_match() {
    let routes: HashSet<_> = Endpoint::ALL.iter().map(|endpoint| endpoint.route()).collect();
    assert_eq!(routes.len(), Endpoint::ALL.len());
    let client = Version::current("0.2.0");
    assert!(
        client.can_talk_to(&Version::current("0.3.0")),
        "releases differ, the contract does not"
    );
    assert!(!client.can_talk_to(&Version {
        api: API_VERSION + 1,
        release: "1.0.0".into()
    }));
}

#[test]
fn bodies_use_snake_case_names() {
    let json = serde_json::to_value(crate::DoneRequest {
        origin: crate::Origin::Cli,
    })
    .unwrap();
    assert_eq!(json, serde_json::json!({"origin": "cli"}));
    let change = serde_json::to_value(&events()[0]).unwrap();
    assert_eq!(change["changes"][0]["entity"], "item_state");
}
