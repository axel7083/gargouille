//! A [`Transport`] answering with recorded responses, for source kinds' tests: no network.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

use futures::future::BoxFuture;

use crate::Result;
use crate::http::{Method, Request, Response, Transport, check};

/// Answers each request with the next response recorded for its method and path, and keeps the
/// requests. A full URL is matched by its path and query (`https://api.github.com/x?page=2` is
/// `/x?page=2`); a request nothing was recorded for panics, naming it.
#[derive(Debug, Default)]
pub struct Replay {
    routes: Mutex<HashMap<(Method, String), VecDeque<Response>>>,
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
            .push_back(response);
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
        self.sent.lock().unwrap().push(request);
        Box::pin(async move { check(response) })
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
