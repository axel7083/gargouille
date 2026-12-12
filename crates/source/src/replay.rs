//! A [`Transport`] answering with recorded responses, for source kinds' tests: no network.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

use futures::future::BoxFuture;

use crate::Result;
use crate::http::{Method, Request, Response, Transport, check};

/// A recorded answer: a response, or the reason the source cannot be reached.
type Recording = std::result::Result<Response, String>;

/// A method and a path, as requests are matched.
type Route = (Method, String);

/// Answers each request with the next response recorded for its method and path, and keeps the
/// requests. A full URL is matched by its path and query (`https://api.github.com/x?page=2` is
/// `/x?page=2`); a request nothing was recorded for panics, naming it. A response recorded for a
/// body ([`Replay::on_body`]) answers the first request carrying it, before the others.
#[derive(Debug, Default)]
pub struct Replay {
    routes: Mutex<HashMap<Route, VecDeque<Recording>>>,
    /// Recorded for a method, a path and a text the request's body carries, in order.
    by_body: Mutex<Vec<(Route, String, Recording)>>,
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

    /// Records `response` for the next `method` request on `path` whose JSON body carries `text`,
    /// whatever order the requests come in: concurrent requests each get their own answer.
    ///
    /// # Panics
    ///
    /// When another test thread panicked holding the routes.
    pub fn on_body(&self, method: Method, path: &str, text: &str, response: Response) -> &Self {
        self.by_body
            .lock()
            .unwrap()
            .push(((method, path.to_owned()), text.to_owned(), Ok(response)));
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
        let route = (request.method, path);
        let body = request.body.as_ref().map(ToString::to_string);
        let for_body = body.and_then(|body| {
            let mut by_body = self.by_body.lock().unwrap();
            let at = by_body
                .iter()
                .position(|(to, text, _)| *to == route && body.contains(text.as_str()))?;
            Some(by_body.remove(at).2)
        });
        let response = for_body.unwrap_or_else(|| {
            self.routes
                .lock()
                .unwrap()
                .get_mut(&route)
                .and_then(VecDeque::pop_front)
                .unwrap_or_else(|| panic!("no recorded response for {:?} {}", route.0, route.1))
        });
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

    #[test]
    fn a_response_recorded_for_a_body_answers_the_request_carrying_it_whatever_the_order() {
        let replay = Replay::default();
        replay
            .on_body(Method::Post, "/ask", "item 1", ok("one", &[]))
            .on_body(Method::Post, "/ask", "item 2", ok("two", &[]))
            .on(Method::Post, "/ask", ok("any", &[]));
        let ask = |item: &str| {
            let request = Request::new(Method::Post, "/ask").json(serde_json::json!({ "about": item }));
            String::from_utf8(futures::executor::block_on(replay.send(request)).unwrap().body).unwrap()
        };
        assert_eq!(ask("item 2"), "two");
        assert_eq!(ask("item 1"), "one");
        assert_eq!(ask("item 2"), "any", "each answers once, then the plain ones");
        assert_eq!(replay.sent().len(), 3, "all kept");
    }
}
