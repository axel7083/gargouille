//! The REST side: each endpoint of the contract, answered by the engine.

use std::convert::Infallible;
use std::str::FromStr as _;

use gargouille_api::{CareRequest, DoneRequest, Origin, PerformRequest, Problem, Version};
use gargouille_engine::{Error, InboxQuery};
use gargouille_model::{Care, ItemKey};
use http_body_util::{BodyExt as _, Full, Limited};
use hyper::body::{Bytes, Incoming};
use hyper::{Method, Request, Response, StatusCode};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::{Body, Service, events};

/// A request answered with an error: its status and what to show.
#[derive(Debug)]
struct Rejected {
    status: StatusCode,
    message: String,
}

impl Rejected {
    fn into_response(self) -> Response<Body> {
        answer_with(self.status, &Problem { message: self.message })
    }
}

/// The largest request body: a comment or a review, not a file.
const MAX_BODY: usize = 1024 * 1024;

pub(crate) async fn handle(service: Service, request: Request<Incoming>) -> Result<Response<Body>, Infallible> {
    Ok(answer(service, request).await.unwrap_or_else(Rejected::into_response))
}

/// The answer to `request`; `Err` carries an error's answer, so `?` works throughout.
async fn answer(service: Service, request: Request<Incoming>) -> Result<Response<Body>, Rejected> {
    let method = request.method().clone();
    let path = request.uri().path().to_owned();
    let query = request.uri().query().unwrap_or_default().to_owned();
    let segments: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    let engine = &service.engine;
    match (&method, segments.as_slice()) {
        (&Method::GET, ["version"]) => Ok(ok(&Version::current(&service.release))),
        (&Method::GET, ["status"]) => Ok(ok(&*engine.status().borrow())),
        (&Method::GET, ["inbox"]) => Ok(ok(&engine
            .inbox(inbox_query(&query)?)
            .await
            .map_err(|error| problem(&error))?)),
        (&Method::GET, ["items", key]) => Ok(ok(&engine
            .item(item_key(key)?)
            .await
            .map_err(|error| problem(&error))?)),
        (&Method::POST, ["items", key, "details"]) => {
            engine
                .refresh_details(item_key(key)?)
                .await
                .map_err(|error| problem(&error))?;
            Ok(ok(&()))
        }
        (&Method::POST, ["items", key, "done"]) => {
            let key = item_key(key)?;
            let body: DoneRequest = json_body(request).await?;
            engine
                .mark_done(key, origin(body.origin))
                .await
                .map_err(|error| problem(&error))?;
            Ok(ok(&()))
        }
        (&Method::POST, ["items", key, "reopen"]) => {
            engine.reopen(item_key(key)?).await.map_err(|error| problem(&error))?;
            Ok(ok(&()))
        }
        (&Method::POST, ["items", key, "care"]) => {
            let key = item_key(key)?;
            let body: CareRequest = json_body(request).await?;
            engine.set_care(key, body.care).await.map_err(|error| problem(&error))?;
            Ok(ok(&()))
        }
        (&Method::POST, ["items", key, "actions"]) => {
            let key = item_key(key)?;
            let body: PerformRequest = json_body(request).await?;
            let receipt = engine
                .perform(key, body.action, origin(body.origin))
                .await
                .map_err(|error| problem(&error))?;
            Ok(ok(&receipt))
        }
        (&Method::POST, ["sync"]) => {
            engine.sync_now();
            Ok(ok(&()))
        }
        (&Method::GET, ["connections", id, "account"]) => {
            let id = decode(id).ok_or_else(|| bad("not a connection id"))?;
            Ok(ok(&engine.account(id).await.map_err(|error| problem(&error))?))
        }
        (&Method::GET, ["events"]) => {
            let last = request
                .headers()
                .get("last-event-id")
                .and_then(|value| value.to_str().ok())
                .map(|value| {
                    value
                        .trim()
                        .parse::<i64>()
                        .map_err(|_| bad("Last-Event-ID is not a revision"))
                })
                .transpose()?;
            Ok(events::stream(&service, last))
        }
        _ => Err(rejected(StatusCode::NOT_FOUND, format!("no {method} {path}"))),
    }
}

fn origin(origin: Origin) -> gargouille_engine::Origin {
    match origin {
        Origin::Click => gargouille_engine::Origin::Click,
        Origin::Cli => gargouille_engine::Origin::Cli,
    }
}

/// `include_done=true&care=needs_me`.
fn inbox_query(query: &str) -> Result<InboxQuery, Rejected> {
    let mut inbox = InboxQuery::default();
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        match name {
            "include_done" => inbox.include_done = value == "true",
            "care" => {
                inbox.care = Some(Care::from_str(value).map_err(|_| bad("care is needs_me, later or dismissed"))?);
            }
            _ => return Err(bad(&format!("unknown parameter {name:?}"))),
        }
    }
    Ok(inbox)
}

fn item_key(segment: &str) -> Result<ItemKey, Rejected> {
    decode(segment)
        .and_then(|text| ItemKey::from_str(&text).ok())
        .ok_or_else(|| bad("not an item key"))
}

/// A percent-encoded path segment, decoded.
fn decode(segment: &str) -> Option<String> {
    let bytes = segment.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let hex = std::str::from_utf8(bytes.get(at + 1..at + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).ok()
}

async fn json_body<T: DeserializeOwned>(request: Request<Incoming>) -> Result<T, Rejected> {
    let body = Limited::new(request.into_body(), MAX_BODY)
        .collect()
        .await
        .map_err(|_| bad("the body is too large or broken"))?
        .to_bytes();
    serde_json::from_slice(&body).map_err(|error| bad(&format!("not the expected JSON: {error}")))
}

fn ok<T: Serialize + ?Sized>(value: &T) -> Response<Body> {
    answer_with(StatusCode::OK, value)
}

fn bad(message: &str) -> Rejected {
    rejected(StatusCode::BAD_REQUEST, message.to_owned())
}

fn rejected(status: StatusCode, message: String) -> Rejected {
    Rejected { status, message }
}

/// An engine error as an answer: unknown is 404, the source's failure 502, a connection not
/// connected 503, anything else 500.
fn problem(error: &Error) -> Rejected {
    let status = match error {
        Error::UnknownItem(_) => StatusCode::NOT_FOUND,
        Error::Source(_) => StatusCode::BAD_GATEWAY,
        Error::NotConnected(_) => StatusCode::SERVICE_UNAVAILABLE,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    };
    rejected(status, error.to_string())
}

pub(crate) fn answer_with<T: Serialize + ?Sized>(status: StatusCode, value: &T) -> Response<Body> {
    let json = serde_json::to_vec(value).unwrap_or_default();
    let mut response = Response::new(Full::new(Bytes::from(json)).boxed());
    *response.status_mut() = status;
    response.headers_mut().insert(
        hyper::header::CONTENT_TYPE,
        "application/json".parse().expect("a valid header value"),
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_percent_decoded() {
        assert_eq!(
            decode("github%3Agithub.com%2Facme%2Fwidget%2112").as_deref(),
            Some("github:github.com/acme/widget!12")
        );
        assert_eq!(decode("%zz"), None);
        assert_eq!(decode("%4"), None);
    }
}
