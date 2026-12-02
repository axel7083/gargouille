//! The event stream: the engine's commits, notifications and status, to every client of
//! `GET /events`, with the commits a reconnecting client missed replayed first.

use std::collections::BTreeSet;
use std::convert::Infallible;
use std::str::FromStr as _;
use std::sync::Arc;
use std::time::Duration;

use gargouille_api::Event;
use gargouille_api::sse::encode;
use gargouille_engine::{Change, Changed, Engine, History, InboxRow, RecvError};
use gargouille_model::{ItemKey, Revision};
use http_body_util::{BodyExt as _, StreamBody};
use hyper::body::{Bytes, Frame};
use hyper::{Response, StatusCode};
use tokio::sync::{broadcast, mpsc};

use crate::{Body, Service};

/// How often an idle stream says it is alive (a comment), so a client can tell a dead one.
const KEEP_ALIVE: Duration = Duration::from_secs(30);

/// Follows the engine and broadcasts what it does to every stream, in one task.
pub(crate) fn follow(service: &Service) {
    let engine = Arc::clone(&service.engine);
    let events = service.events.clone();
    // Subscribed now, before the engine reads anything: nothing is missed.
    let mut changes = engine.changes();
    let mut notifications = engine.notifications();
    let mut status = engine.status();
    tokio::spawn(async move {
        loop {
            let event = tokio::select! {
                commit = changes.recv() => match commit {
                    Ok(commit) => {
                        let rows = rows(&engine, &commit.changes).await;
                        Event::Changes { revision: commit.revision, changes: commit.changes, rows }
                    }
                    // Some commits were missed: every client must read everything again.
                    Err(RecvError::Lagged(_)) => match engine.revision().await {
                        Ok(revision) => Event::Reset { revision },
                        Err(_) => return,
                    },
                    Err(RecvError::Closed) => return,
                },
                notification = notifications.recv() => match notification {
                    Ok(notification) => Event::Notification(notification),
                    Err(RecvError::Lagged(_)) => continue,
                    Err(RecvError::Closed) => return,
                },
                moved = status.changed() => match moved {
                    Ok(()) => Event::Status(status.borrow_and_update().clone()),
                    Err(_) => return,
                },
            };
            // Nobody listening is fine.
            let _ = events.send(Arc::new(event));
        }
    });
}

/// The inbox rows, as they are now, of the items `changes` touched.
async fn rows(engine: &Engine, changes: &[Change]) -> Vec<InboxRow> {
    let keys: BTreeSet<&str> = changes
        .iter()
        .filter(|change| matches!(change.entity, Changed::Item | Changed::ItemState | Changed::Details))
        .map(|change| change.key.as_str())
        .collect();
    let mut rows = Vec::new();
    for key in keys {
        let Ok(key) = ItemKey::from_str(key) else { continue };
        if let Ok(Some(view)) = engine.item(key).await {
            rows.push(view.row);
        }
    }
    rows
}

/// `GET /events`: the status, the commits after `last` (or a reset when they were pruned), then
/// everything as it happens.
pub(crate) fn stream(service: &Service, last: Option<i64>) -> Response<Body> {
    // Subscribed before reading the history: a commit made meanwhile is in one or the other.
    let mut live = service.events.subscribe();
    let engine = Arc::clone(&service.engine);
    let (frames, body) = mpsc::channel::<Bytes>(64);
    tokio::spawn(async move {
        let send = |event: &Event| frames.send(Bytes::from(encode(event)));
        let status = engine.status().borrow().clone();
        if send(&Event::Status(status)).await.is_err() {
            return;
        }
        // The last revision this client has: live commits up to it are not sent again.
        let mut floor: Option<Revision> = None;
        if let Some(last) = last {
            match engine.history(Revision(last)).await {
                Ok(History::Replay(commits)) => {
                    floor = Some(Revision(last));
                    for commit in commits {
                        let rows = rows(&engine, &commit.changes).await;
                        floor = Some(commit.revision);
                        let event = Event::Changes {
                            revision: commit.revision,
                            changes: commit.changes,
                            rows,
                        };
                        if send(&event).await.is_err() {
                            return;
                        }
                    }
                }
                Ok(History::Forgotten { now }) => {
                    floor = Some(now);
                    if send(&Event::Reset { revision: now }).await.is_err() {
                        return;
                    }
                }
                Err(error) => {
                    tracing::warn!("cannot replay changes: {error}");
                    return;
                }
            }
        }
        let mut alive = tokio::time::interval(KEEP_ALIVE);
        alive.tick().await;
        loop {
            tokio::select! {
                event = live.recv() => match event {
                    Ok(event) => {
                        if let (Event::Changes { revision, .. }, Some(floor)) = (&*event, floor)
                            && *revision <= floor
                        {
                            continue;
                        }
                        if send(&event).await.is_err() {
                            return;
                        }
                    }
                    // This client fell behind: it reads everything again.
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        let Ok(revision) = engine.revision().await else { return };
                        floor = Some(revision);
                        if send(&Event::Reset { revision }).await.is_err() {
                            return;
                        }
                    }
                    Err(broadcast::error::RecvError::Closed) => return,
                },
                _ = alive.tick() => {
                    if frames.send(Bytes::from_static(b": alive\n\n")).await.is_err() {
                        return;
                    }
                }
            }
        }
    });
    let stream = futures::stream::unfold(body, |mut body| async move {
        body.recv()
            .await
            .map(|bytes| (Ok::<_, Infallible>(Frame::data(bytes)), body))
    });
    let mut response = Response::new(StreamBody::new(stream).boxed());
    *response.status_mut() = StatusCode::OK;
    let headers = response.headers_mut();
    headers.insert(
        hyper::header::CONTENT_TYPE,
        "text/event-stream".parse().expect("a valid header value"),
    );
    headers.insert(
        hyper::header::CACHE_CONTROL,
        "no-store".parse().expect("a valid header value"),
    );
    response
}
