//! A [`Transport`] answering with recorded responses, for source kinds' tests: no network.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

use futures::future::BoxFuture;

use crate::Result;
use crate::http::{Method, Request, Response, Transport, check};

/// A recorded answer: a response, or the reason the source cannot be reached.
type Recording = std::result::Result<Response, String>;

/// Answers each request with the next response recorded for its method and path, and keeps the
/// requests. A full URL is matched by its path and query (`https://api.github.com/x?page=2` is
/// `/x?page=2`); a request nothing was recorded for panics, naming it.
#[derive(Debug, Default)]
pub struct Replay {
    routes: Mutex<HashMap<(Method, String), VecDeque<Recording>>>,
    sent: Mutex<Vec<Request>>,
}

impl Replay {
    /// Records `response` for the next `method` request on `path`.
    ///
    /// # Panics
    ///
    /// When another test thread panicked holding the routes.
    pub fn on(&self, method: Method, path: &str, response: Response) -> &Self {
        self.routes
            .lock()
            .unwrap()
            .entry((method, path.to_owned()))
            .or_default()
            .push_back(Ok(response));
        self
    }

    /// Records that the next `method` request on `path` cannot reach the source (`reason`): no
    /// network, VPN down.
    ///
    /// # Panics
    ///
    /// When another test thread panicked holding the routes.
    pub fn unreachable(&self, method: Method, path: &str, reason: &str) -> &Self {
        self.routes
            .lock()
            .unwrap()
            .entry((method, path.to_owned()))
            .or_default()
            .push_back(Err(reason.to_owned()));
        self
    }

    /// The requests sent so far, in order.
    ///
    /// # Panics
    ///
    /// When another test thread panicked holding them.
    #[must_use]
    pub fn sent(&self) -> Vec<Request> {
        self.sent.lock().unwrap().clone()
    }
}

impl Transport for Replay {
    fn send(&self, request: Request) -> BoxFuture<'_, Result<Response>> {
        let path = match request.path.split_once("://") {
            Some((_, rest)) => rest
                .find('/')
                .map_or_else(|| "/".to_owned(), |at| rest[at..].to_owned()),
            None => request.path.clone(),
        };
        let response = self
            .routes
            .lock()
            .unwrap()
            .get_mut(&(request.method, path.clone()))
            .and_then(VecDeque::pop_front)
            .unwrap_or_else(|| panic!("no recorded response for {:?} {path}", request.method));
        let max_body = request.max_body;
        self.sent.lock().unwrap().push(request);
        Box::pin(async move {
            match response {
                // As over HTTP ([`crate::http::Http`]): a body larger than the request allows.
                Ok(response) => match max_body {
                    Some(max_body) if response.body.len() > max_body => Err(crate::Error::Other(format!(
                        "the answer is larger than {max_body} bytes"
                    ))),
                    _ => check(response),
                },
                Err(reason) => Err(crate::Error::Unreachable(reason)),
            }
        })
    }
}

/// A 200 with `body` and `headers`.
#[must_use]
pub fn ok(body: &str, headers: &[(&str, &str)]) -> Response {
    Response {
        status: 200,
        headers: headers
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect(),
        body: body.as_bytes().to_vec(),
    }
}

/// An empty response with `status`.
#[must_use]
pub fn status(status: u16) -> Response {
    Response {
        status,
        ..Response::default()
    }
}

/// A [`PollReport`](crate::PollReport) keeping what a poll told, in order.
#[derive(Debug, Default)]
pub struct Recorded {
    /// The entries reported, each time with whether they were complete.
    pub entries: Mutex<Vec<(Vec<gargouille_model::FeedEntry>, bool)>>,
    /// The progress reported: `done` of `total`.
    pub progress: Mutex<Vec<(u32, u32)>>,
}

impl crate::PollReport for Recorded {
    fn entries(&self, entries: Vec<gargouille_model::FeedEntry>, complete: bool) -> BoxFuture<'_, ()> {
        self.entries.lock().unwrap().push((entries, complete));
        Box::pin(async {})
    }

    fn progress(&self, done: u32, total: u32) {
        self.progress.lock().unwrap().push((done, total));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recorded_body_larger_than_the_request_allows_is_refused_as_over_http() {
        let replay = Replay::default();
        replay
            .on(Method::Get, "/big", ok(&"x".repeat(100), &[]))
            .on(Method::Get, "/big", ok(&"x".repeat(100), &[]));
        let answer = futures::executor::block_on(replay.send(Request::get("/big").max_body(10)));
        assert!(
            matches!(answer, Err(crate::Error::Other(_))),
            "{:?}",
            answer.map(|answer| answer.body.len())
        );
        assert!(futures::executor::block_on(replay.send(Request::get("/big").max_body(100))).is_ok());
    }
}
