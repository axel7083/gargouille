//! HTTP for source kinds: one place for conditional requests, rate limits, poll intervals,
//! pagination and error mapping. A kind talks to its API through a [`Transport`]: [`Http`] in the
//! app, recorded responses in tests.

use std::sync::Once;
use std::time::Duration;

use futures::future::BoxFuture;
use gargouille_model::Timestamp;
use serde::de::DeserializeOwned;

use crate::{Error, Quota, Result};

/// A request to a source's API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// GET, POST, PUT, PATCH, DELETE.
    pub method: Method,
    /// A path under the API's base URL (`/notifications`), or a full URL (pagination links).
    pub path: String,
    /// Query parameters.
    pub query: Vec<(String, String)>,
    /// The `ETag` of what the caller already has: a 304 answers without a body.
    pub etag: Option<String>,
    /// A JSON body.
    pub body: Option<serde_json::Value>,
    /// Headers of its own (`anthropic-version`). Never a secret: a request prints whole; the
    /// credentials are the client's ([`Authorization`]).
    pub headers: Vec<(String, String)>,
    /// How long it may take, in place of the client's (60 s): a model's answer may take longer.
    pub timeout: Option<Duration>,
    /// What its body may weigh, at most (bytes): a larger one is an error, and is not read
    /// further than that. Unbounded when `None`.
    pub max_body: Option<usize>,
    /// A redirect the client does not follow (to another origin, where the credentials never
    /// go) is answered as is, its `Location` made absolute ([`Response::redirect`]), in place of
    /// an error: for a caller that follows it without credentials.
    pub redirect_back: bool,
}

/// An HTTP method.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Method {
    /// Read.
    Get,
    /// Create.
    Post,
    /// Replace.
    Put,
    /// Change.
    Patch,
    /// Delete.
    Delete,
}

impl Request {
    /// A GET of `path`.
    #[must_use]
    pub fn get(path: impl Into<String>) -> Self {
        Self::new(Method::Get, path)
    }

    /// A request of `method` on `path`.
    #[must_use]
    pub fn new(method: Method, path: impl Into<String>) -> Self {
        Self {
            method,
            path: path.into(),
            query: Vec::new(),
            etag: None,
            body: None,
            headers: Vec::new(),
            timeout: None,
            max_body: None,
            redirect_back: false,
        }
    }

    /// Adds a header of its own, never a secret (it prints with the request).
    #[must_use]
    pub fn header(mut self, name: &str, value: impl Into<String>) -> Self {
        self.headers.push((name.to_owned(), value.into()));
        self
    }

    /// Adds a query parameter.
    #[must_use]
    pub fn query(mut self, name: &str, value: impl Into<String>) -> Self {
        self.query.push((name.to_owned(), value.into()));
        self
    }

    /// Makes the request conditional on `etag` (`If-None-Match`).
    #[must_use]
    pub fn etag(mut self, etag: Option<String>) -> Self {
        self.etag = etag;
        self
    }

    /// Lets it take `timeout`, in place of the client's.
    #[must_use]
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// Lets its answer's body weigh `max_body` bytes at most.
    #[must_use]
    pub fn max_body(mut self, max_body: usize) -> Self {
        self.max_body = Some(max_body);
        self
    }

    /// Answers a redirect the client does not follow (another origin) as is, in place of an
    /// error ([`Request::redirect_back`]).
    #[must_use]
    pub fn redirect_back(mut self) -> Self {
        self.redirect_back = true;
        self
    }

    /// Sets a JSON body.
    #[must_use]
    pub fn json(mut self, body: serde_json::Value) -> Self {
        self.body = Some(body);
        self
    }
}

/// A successful (2xx or 304) response, or a redirect handed back ([`Request::redirect_back`]),
/// with what the engine and kinds need from its headers.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Response {
    /// The status code.
    pub status: u16,
    /// Its headers, names in lower case.
    pub headers: Vec<(String, String)>,
    /// Its body.
    pub body: Vec<u8>,
}

impl Response {
    /// A 304: what the caller has is still current.
    #[must_use]
    pub fn not_modified(&self) -> bool {
        self.status == 304
    }

    /// Where it redirects to, as an absolute URL: a redirect handed back
    /// ([`Request::redirect_back`]), to follow without credentials. `None` for any other answer.
    #[must_use]
    pub fn redirect(&self) -> Option<&str> {
        ((300..400).contains(&self.status) && self.status != 304)
            .then(|| self.header("location"))
            .flatten()
    }

    /// The value of header `name` (lower case).
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(header, _)| header == name)
            .map(|(_, value)| value.as_str())
    }

    /// Its `ETag`.
    #[must_use]
    pub fn etag(&self) -> Option<&str> {
        self.header("etag")
    }

    /// How long the server asks to wait before polling again (`X-Poll-Interval`, seconds).
    #[must_use]
    pub fn poll_interval(&self) -> Option<Duration> {
        self.header("x-poll-interval")?.parse().ok().map(Duration::from_secs)
    }

    /// The rate limit, from GitHub's `X-RateLimit-*` or GitLab's `RateLimit-*` headers.
    #[must_use]
    pub fn quota(&self) -> Option<Quota> {
        quota(|name| self.header(name))
    }

    /// The next page, from the `Link` header.
    #[must_use]
    pub fn next_page(&self) -> Option<String> {
        link(self.header("link")?, "next")
    }

    /// The previous page, from the `Link` header.
    #[must_use]
    pub fn prev_page(&self) -> Option<String> {
        link(self.header("link")?, "prev")
    }

    /// The last page, from the `Link` header.
    #[must_use]
    pub fn last_page(&self) -> Option<String> {
        link(self.header("link")?, "last")
    }

    /// The body as JSON.
    ///
    /// # Errors
    ///
    /// When the body is not that JSON.
    pub fn json<T: DeserializeOwned>(&self) -> Result<T> {
        serde_json::from_slice(&self.body).map_err(|error| Error::Other(format!("unexpected response: {error}")))
    }
}

/// How a request reaches a source: HTTP in the app, recorded responses in tests.
pub trait Transport: Send + Sync {
    /// Sends `request`; an error status becomes an [`Error`].
    fn send(&self, request: Request) -> BoxFuture<'_, Result<Response>>;
}

/// The entries at the end of a list a source keeps oldest first, from its `first` page: the last
/// page (by the `Link` header), and the page before it when the last holds fewer than `want` (the
/// first page's answer when that is the first, not asked again).
///
/// # Errors
///
/// When a page cannot be read, or is not a list of `T`.
pub async fn last_pages<T: DeserializeOwned>(transport: &dyn Transport, first: Request, want: usize) -> Result<Vec<T>> {
    let first = transport.send(first).await?;
    let Some(last) = first.last_page() else {
        return first.json();
    };
    let last = transport.send(Request::get(last)).await?;
    let mut page: Vec<T> = last.json()?;
    if page.len() < want
        && let Some(previous) = last.prev_page()
    {
        // The page before the last is the first, already read: not asked again.
        let first_again = last.header("link").and_then(|header| link(header, "first")) == Some(previous.clone());
        let mut before: Vec<T> = if first_again {
            first.json()?
        } else {
            transport.send(Request::get(previous)).await?.json()?
        };
        before.append(&mut page);
        page = before;
    }
    Ok(page)
}

/// How what no connection serves is read (a person's picture on another host than the
/// connection's: the source's avatar host, a CDN): without any credentials. [`HttpFetch`] in the
/// app, recorded answers in tests.
pub trait Fetch: Send + Sync {
    /// Sends `request`, whose path is a full `https://` URL, without credentials; an error
    /// status becomes an [`Error`].
    fn fetch(&self, request: Request) -> BoxFuture<'_, Result<Response>>;
}

/// The app's [`Fetch`]: one client for every host, without credentials ([`Http::anywhere`]):
/// HTTPS only, never to this machine nor a private network, redirects followed by the same rules.
#[derive(Debug, Default)]
pub struct HttpFetch {
    /// Made on first use.
    http: std::sync::OnceLock<std::result::Result<Http, String>>,
}

impl Fetch for HttpFetch {
    fn fetch(&self, request: Request) -> BoxFuture<'_, Result<Response>> {
        let http = self
            .http
            .get_or_init(|| Http::anywhere().map_err(|error| error.to_string()));
        match http {
            Ok(http) => Box::pin(http.send_request(request)),
            Err(error) => {
                let error = error.clone();
                Box::pin(async move { Err(Error::Other(error)) })
            }
        }
    }
}

/// How a connection authenticates its requests.
#[derive(Clone, PartialEq, Eq)]
pub enum Authorization {
    /// `Authorization: Bearer <token>`.
    Bearer(String),
    /// A header of its own: `PRIVATE-TOKEN: <token>`.
    Header {
        /// The header's name.
        name: String,
        /// Its value.
        value: String,
    },
    /// `Authorization: Basic` (Jira: email and API token).
    Basic {
        /// The user.
        user: String,
        /// The password or API token.
        password: String,
    },
}

impl Authorization {
    /// What must never be repeated: the token, the header's value, the password.
    fn secret(&self) -> &str {
        match self {
            Self::Bearer(token) => token,
            Self::Header { value, .. } => value,
            Self::Basic { password, .. } => password,
        }
    }
}

impl std::fmt::Debug for Authorization {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never print a token.
        let kind = match self {
            Self::Bearer(_) => "Bearer",
            Self::Header { .. } => "Header",
            Self::Basic { .. } => "Basic",
        };
        f.write_str(kind)
    }
}

/// HTTP over reqwest: TLS verified against the operating system's trust store (internal
/// certificate authorities work), the system proxy, timeouts.
///
/// Credentials only ever go to the API's own origin over HTTPS: a full URL from a response
/// (pagination, a subject's link) must be on that origin, and redirects are followed only within
/// it.
#[derive(Debug, Clone)]
pub struct Http {
    client: reqwest::Client,
    base: reqwest::Url,
    authorization: Option<Authorization>,
    /// Any public host, without credentials ([`Http::anywhere`]), in place of `base`'s origin.
    anywhere: bool,
}

/// Redirects followed, at most.
const MAX_REDIRECTS: usize = 5;

/// Whether `url` carries a user name or password of its own.
fn has_userinfo(url: &reqwest::Url) -> bool {
    !url.username().is_empty() || url.password().is_some()
}

/// Whether the credentials may go to `url`: on `origin`, with no user name or password of its
/// own. The one rule for a request's URL and for a redirect.
fn allowed(url: &reqwest::Url, origin: &reqwest::Url) -> bool {
    same_origin(url, origin) && !has_userinfo(url)
}

fn same_origin(a: &reqwest::Url, b: &reqwest::Url) -> bool {
    a.scheme() == b.scheme()
        && a.host_str().map(str::to_ascii_lowercase) == b.host_str().map(str::to_ascii_lowercase)
        && a.port_or_known_default() == b.port_or_known_default()
}

/// Whether `url` is on the loopback interface (`localhost`, `127.0.0.1`, `::1`).
fn is_loopback(url: &reqwest::Url) -> bool {
    url.host_str().is_some_and(|host| {
        host.eq_ignore_ascii_case("localhost")
            || host
                .trim_start_matches('[')
                .trim_end_matches(']')
                .parse::<std::net::IpAddr>()
                .is_ok_and(|address| address.is_loopback())
    })
}

/// Whether a key may be sent to `url`: over HTTPS, or over plain HTTP to this machine (the
/// loopback interface). The rule of [`Http::for_endpoint`], for whoever hands a key on (an agent
/// given an LLM provider).
#[must_use]
pub fn key_may_go_to(url: &str) -> bool {
    reqwest::Url::parse(url.trim()).is_ok_and(|url| match url.scheme() {
        "https" => true,
        "http" => is_loopback(&url),
        _ => false,
    })
}

/// Whether an address is on the public internet: not this machine, a private or shared network,
/// a link-local, multicast, documentation or reserved range (IPv4-mapped IPv6 read as IPv4).
#[must_use]
pub fn is_public(address: std::net::IpAddr) -> bool {
    match address {
        std::net::IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            !(v4.is_unspecified()
                || v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_documentation()
                || v4.is_multicast()
                || a == 0
                // Shared address space (carrier-grade NAT), benchmarking, reserved.
                || (a == 100 && (64..128).contains(&b))
                || (a == 198 && (18..20).contains(&b))
                || a >= 240)
        }
        std::net::IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_public(std::net::IpAddr::V4(v4));
            }
            let first = v6.segments()[0];
            !(v6.is_unspecified()
                || v6.is_loopback()
                || v6.is_multicast()
                // Unique local, link-local, documentation.
                || (first & 0xfe00) == 0xfc00
                || (first & 0xffc0) == 0xfe80
                || first == 0x2001 && v6.segments()[1] == 0x0db8)
        }
    }
}

/// Whether a client without credentials may reach `url`: HTTPS, no user name or password, and
/// not an address that isn't public ([`is_public`]); a name's addresses are checked as it is
/// resolved ([`PublicOnly`]).
fn may_reach(url: &reqwest::Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    // An address written in place of a name (`[::1]` for IPv6).
    let address = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<std::net::IpAddr>()
        .ok();
    url.scheme() == "https" && !has_userinfo(url) && address.is_none_or(is_public)
}

/// Resolves a name to its public addresses only ([`is_public`]); one with none is refused.
struct PublicOnly;

impl reqwest::dns::Resolve for PublicOnly {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let found = tokio::net::lookup_host((host.as_str(), 0)).await?;
            let public: Vec<std::net::SocketAddr> = found.filter(|address| is_public(address.ip())).collect();
            if public.is_empty() {
                return Err("no public address: this machine or a private network is not reached".into());
            }
            let addresses: reqwest::dns::Addrs = Box::new(public.into_iter());
            Ok(addresses)
        })
    }
}

/// `url`, normalised (its dot segments resolved), when it is on `host` ([`on_host`]): as a
/// string, and its path's segments as written (percent-encoded). `None` when it is not, or a
/// segment is empty, or hides a dot or a separator (`%2e`, `%2f`, `%5c`): what a kind checks of
/// an attachment's path is exactly the path the request goes to.
#[must_use]
pub fn path_on_host(url: &str, host: &str) -> Option<(String, Vec<String>)> {
    if !on_host(url, host) {
        return None;
    }
    let parsed = reqwest::Url::parse(url).ok()?;
    let segments: Vec<String> = parsed.path_segments()?.map(str::to_owned).collect();
    let hidden = |segment: &str| {
        let lower = segment.to_ascii_lowercase();
        ["%2e", "%2f", "%5c"].iter().any(|code| lower.contains(code))
    };
    if segments.iter().any(|segment| {
        segment.is_empty() || segment == "." || segment == ".." || segment.contains('\\') || hidden(segment)
    }) {
        return None;
    }
    Some((parsed.to_string(), segments))
}

/// What a person's picture may weigh, at most (bytes): an avatar is a few kilobytes.
pub const MAX_PICTURE: usize = 1024 * 1024;

/// `url`'s authority: its host, in lower case, and its port when not the scheme's default
/// (`ghe.example.com:8443`). `None` when `url` is not a URL with a host.
#[must_use]
pub fn authority(url: &str) -> Option<String> {
    let url = reqwest::Url::parse(url).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    Some(match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host,
    })
}

/// Whether a connection on `host` (`gitlab.example.com`, with its port when not 443) may send
/// its credentials to `url`: over HTTPS, on that host and port, with no user name or password of
/// its own. A picture a source names elsewhere (Gravatar, a CDN) is read without them.
#[must_use]
pub fn on_host(url: &str, host: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|parsed| {
        parsed.scheme() == "https"
            && !has_userinfo(&parsed)
            && authority(url).is_some_and(|found| authority(&format!("https://{host}")) == Some(found))
    })
}

/// Reads the picture at `url` (a person's avatar a source named) through `transport`, a
/// connection's on `host`, conditionally on `etag`; `None` when `url` is not on that host
/// ([`on_host`]): the connection's credentials go nowhere else.
#[must_use]
pub fn picture<'a>(
    transport: &'a dyn Transport,
    host: &str,
    url: &str,
    etag: Option<&str>,
) -> Option<BoxFuture<'a, Result<Response>>> {
    on_host(url, host).then(|| transport.send(Request::get(url).etag(etag.map(str::to_owned)).max_body(MAX_PICTURE)))
}

impl Http {
    /// A client for the API at `base` (`https://api.github.com`), authenticating with
    /// `authorization` when given.
    ///
    /// # Errors
    ///
    /// When `base` is not an `https://` URL, or the HTTP client cannot be built.
    pub fn new(base: &str, authorization: Option<Authorization>) -> Result<Self> {
        let base = reqwest::Url::parse(base.trim_end_matches('/'))
            .map_err(|error| Error::Other(format!("not a URL: {base:?} ({error})")))?;
        if base.scheme() != "https" {
            return Err(Error::Other(format!(
                "{} is not HTTPS: tokens are only sent over HTTPS",
                base.origin().ascii_serialization()
            )));
        }
        if has_userinfo(&base) {
            return Err(Error::Other(format!(
                "{} carries a user name or password: credentials are given apart from the URL",
                base.origin().ascii_serialization()
            )));
        }
        Self::build(base, authorization, false)
    }

    /// A client for an endpoint the user configured (an LLM provider): like [`Http::new`], but
    /// plain HTTP is taken where no secret leaves the machine: without `authorization`, or on the
    /// loopback interface (`localhost`, `127.0.0.1`, `::1`: a model server on this machine).
    ///
    /// # Errors
    ///
    /// When `base` is not an `http://` or `https://` URL, sends a key over plain HTTP to another
    /// machine, carries a user name or password, or the HTTP client cannot be built.
    pub fn for_endpoint(base: &str, authorization: Option<Authorization>) -> Result<Self> {
        let url = reqwest::Url::parse(base.trim_end_matches('/'))
            .map_err(|error| Error::Other(format!("not a URL: {base:?} ({error})")))?;
        match url.scheme() {
            "https" => Self::new(base, authorization),
            "http" if authorization.is_none() || is_loopback(&url) => {
                if has_userinfo(&url) {
                    return Err(Error::Other(format!(
                        "{} carries a user name or password: credentials are given apart from the URL",
                        url.origin().ascii_serialization()
                    )));
                }
                Self::build(url, authorization, false)
            }
            "http" => Err(Error::Other(format!(
                "{} is not HTTPS: a key is only sent over HTTPS, or to this machine",
                url.origin().ascii_serialization()
            ))),
            scheme => Err(Error::Other(format!("{scheme}:// is not HTTP: {base:?}"))),
        }
    }

    /// A client for any public host, without credentials: what no connection serves (an
    /// image in a comment, a person's picture elsewhere). HTTPS only; never this machine, a
    /// private network or a link-local address, by its name's addresses as by an address
    /// written; redirects followed by the same rules, five at most.
    ///
    /// # Errors
    ///
    /// When the HTTP client cannot be built.
    pub fn anywhere() -> Result<Self> {
        let base = reqwest::Url::parse("https://anywhere.invalid").map_err(|error| Error::Other(error.to_string()))?;
        Self::build(base, None, true)
    }

    /// A client for `base`, whatever its scheme: [`Http::new`] checks it is HTTPS; the tests
    /// talk plain HTTP to servers on the loopback interface.
    fn build(base: reqwest::Url, authorization: Option<Authorization>, anywhere: bool) -> Result<Self> {
        static PROVIDER: Once = Once::new();
        PROVIDER.call_once(|| {
            // One process-wide TLS provider: ring, as the updater already uses. Installing it
            // twice is harmless (it is already installed). rustls deprecates ring's provider
            // since 0.23.48 because ring has no post-quantum key exchange; the alternative,
            // aws-lc-rs, is a C build this project leaves out (see docs/dependencies.md).
            #[allow(deprecated)]
            let provider = rustls::crypto::ring::default_provider();
            let _ = provider.install_default();
        });
        let origin = base.clone();
        let redirects = reqwest::redirect::Policy::custom(move |attempt| {
            // `previous` holds the first request's URL as well as each redirect's.
            let allowed = if anywhere {
                may_reach(attempt.url())
            } else {
                allowed(attempt.url(), &origin)
            };
            if attempt.previous().len() > MAX_REDIRECTS || !allowed {
                attempt.stop()
            } else {
                attempt.follow()
            }
        });
        let client = reqwest::Client::builder()
            .redirect(redirects)
            .user_agent(concat!("gargouille/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(60));
        // Anywhere: a name is reached only at public addresses, redirects and later lookups
        // included (no DNS rebinding to this machine).
        let client = if anywhere {
            client.dns_resolver(PublicOnly)
        } else {
            client
        };
        // The tests' servers are on the loopback interface: a proxy of the machine running them
        // must not stand in between.
        #[cfg(test)]
        let client = client.no_proxy();
        let client = client
            .build()
            .map_err(|error| Error::Other(format!("cannot build the HTTP client: {error}")))?;
        Ok(Self {
            client,
            base,
            authorization,
            anywhere,
        })
    }

    /// The URL of `path`: under the base when it starts with `/`, otherwise a full URL (a
    /// pagination link, a URL in a payload). Either way it must end up on the base's origin, with
    /// no user name or password of its own: nothing a server returns, nor a path glued to the
    /// base (`@elsewhere/…`), takes the credentials to another host.
    fn url(&self, path: &str) -> Result<reqwest::Url> {
        if self.anywhere {
            let url = reqwest::Url::parse(path).map_err(|error| Error::Other(format!("not a URL: {error}")))?;
            if !may_reach(&url) {
                return Err(Error::Other(
                    "refusing a URL that is not HTTPS to a public host (this machine, a private network)".into(),
                ));
            }
            return Ok(url);
        }
        let url = if path.starts_with('/') {
            reqwest::Url::parse(&format!("{}{path}", self.base.as_str().trim_end_matches('/')))
        } else {
            reqwest::Url::parse(path)
        }
        .map_err(|error| Error::Other(format!("not a URL: {error}")))?;
        if has_userinfo(&url) {
            return Err(Error::Other(
                "refusing to send credentials to a URL carrying a user name or password".into(),
            ));
        }
        if !allowed(&url, &self.base) {
            return Err(Error::Other(format!(
                "refusing to send credentials to {}: not {}",
                url.origin().ascii_serialization(),
                self.base.origin().ascii_serialization()
            )));
        }
        Ok(url)
    }

    /// Sends `request` in a `http.request` span (at `debug`): its method, its URL without the
    /// query ([`log_url`]), the answer's status and the quota it says is left; never a header.
    async fn send_request(&self, request: Request) -> Result<Response> {
        use tracing::Instrument as _;

        let url = self.url(&request.path)?;
        let method = match request.method {
            Method::Get => reqwest::Method::GET,
            Method::Post => reqwest::Method::POST,
            Method::Put => reqwest::Method::PUT,
            Method::Patch => reqwest::Method::PATCH,
            Method::Delete => reqwest::Method::DELETE,
        };
        let span = tracing::debug_span!(
            "http.request",
            method = method.as_str(),
            url = log_url(&url),
            status = tracing::field::Empty,
            remaining = tracing::field::Empty,
            error = tracing::field::Empty,
        );
        let sent = self.send_to(url, method, request).instrument(span.clone()).await;
        if let Err(error) = &sent {
            // In a word: an error's text may quote the answer.
            span.record("error", error_kind(error));
        }
        sent
    }

    async fn send_to(&self, url: reqwest::Url, method: reqwest::Method, request: Request) -> Result<Response> {
        let mut builder = self.client.request(method, url).query(&request.query);
        if let Some(timeout) = request.timeout {
            builder = builder.timeout(timeout);
        }
        builder = match &self.authorization {
            Some(Authorization::Bearer(token)) => builder.bearer_auth(token),
            Some(Authorization::Header { name, value }) => {
                let mut value = reqwest::header::HeaderValue::from_str(value)
                    .map_err(|_| Error::Other(format!("the {name} token is not a valid header value")))?;
                value.set_sensitive(true);
                builder.header(name.as_str(), value)
            }
            Some(Authorization::Basic { user, password }) => builder.basic_auth(user, Some(password)),
            None => builder,
        };
        for (name, value) in &request.headers {
            builder = builder.header(name.as_str(), value.as_str());
        }
        if let Some(etag) = &request.etag {
            builder = builder.header("if-none-match", etag.as_str());
        }
        if let Some(body) = &request.body {
            builder = builder
                .header("content-type", "application/json")
                .body(body.to_string());
        }
        let response = builder
            .send()
            .await
            .map_err(|error| Error::Unreachable(error.without_url().to_string()))?;
        let status = response.status().as_u16();
        if response.status().is_redirection() && status != 304 && request.redirect_back {
            // Where it points, made absolute against the URL that answered: the caller follows
            // it, without the credentials.
            return response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|location| location.to_str().ok())
                .and_then(|location| response.url().join(location).ok())
                .map(|location| Response {
                    status,
                    headers: vec![("location".to_owned(), location.to_string())],
                    body: Vec::new(),
                })
                .ok_or_else(|| Error::Other(format!("HTTP {status}: a redirect without a valid Location")));
        }
        if response.status().is_redirection() && status != 304 {
            // The redirect policy stopped: another origin, or too many hops. Where it pointed is
            // left out of the message.
            if self.anywhere {
                return Err(Error::Other(format!(
                    "HTTP {status}: a redirect to a private address (or too many) is not followed"
                )));
            }
            return Err(Error::Other(format!(
                "HTTP {status}: a redirect away from {} (or too many) is not followed, so the credentials stay there",
                self.base.origin().ascii_serialization()
            )));
        }
        let headers: Vec<(String, String)> = response
            .headers()
            .iter()
            .filter_map(|(name, value)| Some((name.as_str().to_owned(), value.to_str().ok()?.to_owned())))
            .collect();
        let span = tracing::Span::current();
        span.record("status", status);
        if let Some(quota) = quota(|name| {
            headers
                .iter()
                .find(|(header, _)| header.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
        }) {
            span.record("remaining", quota.remaining);
        }
        let body = read_body(response, request.max_body).await?;
        let secret = self.authorization.as_ref().map(Authorization::secret);
        check_with(Response { status, headers, body }, secret.as_slice())
    }
}

/// `response`'s body, refused when larger than `max_body`: by its `Content-Length` before any of
/// it is read, else as soon as what was read goes past it.
async fn read_body(mut response: reqwest::Response, max_body: Option<usize>) -> Result<Vec<u8>> {
    let unreachable = |error: reqwest::Error| Error::Unreachable(error.without_url().to_string());
    let Some(max_body) = max_body else {
        return Ok(response.bytes().await.map_err(unreachable)?.to_vec());
    };
    let too_large = || Error::Other(format!("the answer is larger than {max_body} bytes"));
    if response
        .content_length()
        .is_some_and(|length| usize::try_from(length).map_or(true, |length| length > max_body))
    {
        return Err(too_large());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(unreachable)? {
        if body.len() + chunk.len() > max_body {
            return Err(too_large());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

impl Transport for Http {
    fn send(&self, request: Request) -> BoxFuture<'_, Result<Response>> {
        Box::pin(self.send_request(request))
    }
}

/// What kind of error `error` is, in a word, as a request's span logs it.
fn error_kind(error: &Error) -> &'static str {
    match error {
        Error::Unreachable(_) => "unreachable",
        Error::RateLimited { .. } => "rate_limited",
        Error::Unauthorized(_) => "unauthorized",
        Error::NotFound => "not_found",
        Error::Unsupported => "unsupported",
        Error::Other(_) => "other",
    }
}

/// `url` as it is logged: its scheme, host, port and path, without its query, fragment or
/// credentials (a token may ride in any of them).
#[must_use]
pub fn log_url(url: &reqwest::Url) -> String {
    let mut url = url.clone();
    url.set_query(None);
    url.set_fragment(None);
    let _ = url.set_username("");
    let _ = url.set_password(None);
    url.to_string()
}

/// `text` without `secret`, nor what is left of it where `text` was cut (a prefix of it, three
/// characters or more, at the end).
#[must_use]
pub fn redact(text: &str, secret: &str) -> String {
    if secret.is_empty() {
        return text.to_owned();
    }
    let mut text = text.replace(secret, "…");
    let cut = secret
        .char_indices()
        .map(|(at, c)| at + c.len_utf8())
        .rev()
        .filter(|&len| secret[..len].chars().count() >= 3)
        .find(|&len| text.ends_with(&secret[..len]));
    if let Some(len) = cut {
        text.truncate(text.len() - len);
        text.push('…');
    }
    text
}

/// What an error answer says: its `message`, or its `error.message` (OpenAI's and Anthropic's
/// shapes), or the start of its body; without any of `secrets`, removed before the body is cut.
fn error_message(response: &Response, secrets: &[&str]) -> String {
    let parsed = response.json::<serde_json::Value>().ok().and_then(|body| {
        body.get("message")
            .or_else(|| body.get("error").and_then(|error| error.get("message")))
            // Jira's: `{"errorMessages": ["…"], "errors": {}}`.
            .or_else(|| body.get("errorMessages").and_then(|messages| messages.get(0)))
            .and_then(|message| message.as_str().map(str::to_owned))
    });
    let mut message = parsed.unwrap_or_else(|| String::from_utf8_lossy(&response.body).into_owned());
    for secret in secrets {
        message = redact(&message, secret);
    }
    let mut message: String = message.chars().take(200).collect();
    for secret in secrets {
        message = redact(&message, secret);
    }
    message
}

/// Turns an error status into an [`Error`]; passes 2xx and 304 through.
///
/// # Errors
///
/// For any other status.
pub fn check(response: Response) -> Result<Response> {
    check_with(response, &[])
}

/// [`check`], with `secrets` (the client's credential) left out of the error's message.
fn check_with(response: Response, secrets: &[&str]) -> Result<Response> {
    let status = response.status;
    if (200..300).contains(&status) || status == 304 {
        return Ok(response);
    }
    let message = error_message(&response, secrets);
    let quota = response.quota();
    // GitHub answers 403 both when the token may not and when a limit is hit: the primary limit
    // (no requests left), or a secondary one (`Retry-After`, or only a message saying so).
    let retry_after = response.header("retry-after").and_then(retry_at);
    let secondary = {
        let message = message.to_ascii_lowercase();
        message.contains("secondary rate limit") || message.contains("abuse")
    };
    let spent = quota.is_some_and(|quota| quota.remaining == 0) || retry_after.is_some() || secondary;
    // Without a time to wait for a secondary limit, GitHub asks for at least a minute.
    let retry_after = retry_after.or_else(|| secondary.then(|| Timestamp(Timestamp::now().0.saturating_add(60_000))));
    Err(match status {
        429 => Error::RateLimited {
            reset_at: retry_after.or(quota.and_then(|quota| quota.reset_at)),
        },
        403 if spent => Error::RateLimited {
            reset_at: retry_after.or(quota.and_then(|quota| quota.reset_at)),
        },
        401 | 403 => Error::Unauthorized(message),
        404 => Error::NotFound,
        _ => Error::Other(format!("HTTP {status}: {message}")),
    })
}

/// When `Retry-After` allows the next request: seconds from now, or an HTTP date.
fn retry_at(value: &str) -> Option<Timestamp> {
    let value = value.trim();
    match value.parse::<i64>() {
        Ok(seconds) => Some(Timestamp(
            Timestamp::now().0.saturating_add(seconds.saturating_mul(1000)),
        )),
        Err(_) => Timestamp::parse_http_date(value),
    }
}

fn quota<'a>(header: impl Fn(&str) -> Option<&'a str>) -> Option<Quota> {
    let number = |name: &str| header(name)?.trim().parse::<u64>().ok();
    let (remaining, limit, reset) = ["x-ratelimit-", "ratelimit-"].iter().find_map(|prefix| {
        Some((
            number(&format!("{prefix}remaining"))?,
            number(&format!("{prefix}limit"))?,
            number(&format!("{prefix}reset")),
        ))
    })?;
    Some(Quota {
        remaining,
        limit,
        // Both GitHub and GitLab give the reset as Unix seconds.
        reset_at: reset
            .and_then(|seconds| i64::try_from(seconds).ok())
            .map(|seconds| Timestamp(seconds.saturating_mul(1000))),
    })
}

/// The URL of relation `rel` in a `Link` header.
fn link(header: &str, rel: &str) -> Option<String> {
    let wanted = format!("rel=\"{rel}\"");
    header.split(',').find_map(|part| {
        let (url, params) = part.split_once(';')?;
        params
            .split(';')
            .any(|param| param.trim() == wanted)
            .then(|| url.trim().trim_start_matches('<').trim_end_matches('>').to_owned())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_pages_ask_for_the_first_once() {
        use crate::replay::{Replay, ok};
        let replay = Replay::default();
        let base = "https://api.example.com/items";
        let last = format!(r#"<{base}?page=2>; rel="last", <{base}?page=1>; rel="first""#);
        let from_last = format!(r#"<{base}?page=1>; rel="prev", <{base}?page=1>; rel="first""#);
        replay
            .on(Method::Get, "/items", ok("[1, 2, 3]", &[("link", &last)]))
            .on(Method::Get, "/items?page=2", ok("[4]", &[("link", &from_last)]));
        let read: Vec<u32> = futures::executor::block_on(last_pages(&replay, Request::get("/items"), 3)).unwrap();
        assert_eq!(read, [1, 2, 3, 4]);
        assert_eq!(replay.sent().len(), 2, "page 1 is not asked twice");
    }

    #[test]
    fn a_picture_is_on_a_connections_host_only_over_https_at_that_host_and_port() {
        assert!(on_host(
            "https://gitlab.example.com/uploads/-/system/user/avatar/2/a.png",
            "gitlab.example.com"
        ));
        assert!(
            on_host("https://GitLab.Example.com/u.png", "gitlab.example.com"),
            "hosts ignore case"
        );
        assert!(on_host("https://git.example.com:8443/u.png", "git.example.com:8443"));
        assert!(
            on_host("https://git.example.com:443/u.png", "git.example.com"),
            "the default port"
        );
        assert!(!on_host("https://git.example.com:8443/u.png", "git.example.com"));
        assert!(
            on_host("https://git.example.com/u.png", "Git.example.com:443"),
            "a host written with its default port"
        );
        assert!(!on_host("https://avatars.githubusercontent.com/u/1", "github.com"));
        assert!(!on_host("https://github.com.evil.example/u.png", "github.com"));
        assert!(
            !on_host("http://gitlab.example.com/u.png", "gitlab.example.com"),
            "not HTTPS"
        );
        assert!(
            !on_host("https://me@gitlab.example.com/u.png", "gitlab.example.com"),
            "user info"
        );
        assert!(!on_host("/uploads/u.png", "gitlab.example.com"), "not a full URL");
    }

    #[test]
    fn a_picture_goes_through_the_connection_only_on_its_host() {
        let replay = crate::replay::Replay::default();
        replay.on(Method::Get, "/u/2.png", response(200, &[("etag", "\"p1\"")], "png"));
        let on = picture(
            &replay,
            "gitlab.example.com",
            "https://gitlab.example.com/u/2.png",
            Some("\"p0\""),
        )
        .expect("on the connection's host");
        let read = futures::executor::block_on(on).unwrap();
        assert_eq!(read.etag(), Some("\"p1\""));
        assert_eq!(replay.sent()[0].etag.as_deref(), Some("\"p0\""), "asked conditionally");
        assert_eq!(replay.sent()[0].max_body, Some(MAX_PICTURE), "bounded");
        assert!(
            picture(
                &replay,
                "gitlab.example.com",
                "https://secure.gravatar.com/avatar/x",
                None
            )
            .is_none()
        );
        assert_eq!(replay.sent().len(), 1, "nothing sent for another host");
    }

    fn response(status: u16, headers: &[(&str, &str)], body: &str) -> Response {
        Response {
            status,
            headers: headers
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
            body: body.as_bytes().to_vec(),
        }
    }

    #[test]
    fn github_and_gitlab_rate_limit_headers_give_a_quota() {
        let github = response(
            200,
            &[
                ("x-ratelimit-remaining", "4990"),
                ("x-ratelimit-limit", "5000"),
                ("x-ratelimit-reset", "1700000000"),
            ],
            "",
        );
        assert_eq!(
            github.quota(),
            Some(Quota {
                remaining: 4990,
                limit: 5000,
                reset_at: Some(Timestamp(1_700_000_000_000))
            })
        );
        let gitlab = response(200, &[("ratelimit-remaining", "10"), ("ratelimit-limit", "2000")], "");
        assert_eq!(gitlab.quota().map(|q| q.remaining), Some(10));
        assert_eq!(response(200, &[], "").quota(), None);
    }

    #[test]
    fn the_next_page_comes_from_the_link_header() {
        let link = r#"<https://api.github.com/notifications?page=2>; rel="next", <https://api.github.com/notifications?page=5>; rel="last""#;
        assert_eq!(
            response(200, &[("link", link)], "").next_page().as_deref(),
            Some("https://api.github.com/notifications?page=2")
        );
        let last = r#"<https://api.github.com/notifications?page=1>; rel="prev""#;
        assert_eq!(response(200, &[("link", last)], "").next_page(), None);
        assert_eq!(
            response(200, &[("link", link)], "").last_page().as_deref(),
            Some("https://api.github.com/notifications?page=5")
        );
    }

    #[test]
    fn the_poll_interval_is_read_in_seconds() {
        assert_eq!(
            response(200, &[("x-poll-interval", "60")], "").poll_interval(),
            Some(Duration::from_secs(60))
        );
    }

    #[test]
    fn statuses_map_to_errors() {
        assert!(check(response(304, &[], "")).is_ok());
        assert!(
            matches!(check(response(401, &[], r#"{"message":"Bad credentials"}"#)), Err(Error::Unauthorized(m)) if m == "Bad credentials")
        );
        assert!(matches!(
            check(response(
                403,
                &[
                    ("x-ratelimit-remaining", "0"),
                    ("x-ratelimit-limit", "5000"),
                    ("x-ratelimit-reset", "1")
                ],
                ""
            )),
            Err(Error::RateLimited {
                reset_at: Some(Timestamp(1000))
            })
        ));
        assert!(matches!(
            check(response(403, &[("retry-after", "60")], "")),
            Err(Error::RateLimited { reset_at: Some(_) })
        ));
        assert!(matches!(
            check(response(403, &[], r#"{"message":"Resource not accessible"}"#)),
            Err(Error::Unauthorized(_))
        ));
        assert!(matches!(check(response(404, &[], "")), Err(Error::NotFound)));
        assert!(matches!(check(response(502, &[], "bad gateway")), Err(Error::Other(m)) if m.contains("502")));
    }

    #[test]
    fn secondary_rate_limits_are_rate_limits() {
        let without_header = response(
            403,
            &[("x-ratelimit-remaining", "4000"), ("x-ratelimit-limit", "5000")],
            r#"{"message":"You have exceeded a secondary rate limit. Please wait a few minutes before you try again."}"#,
        );
        assert!(matches!(
            check(without_header),
            Err(Error::RateLimited { reset_at: Some(_) })
        ));
        let dated = response(403, &[("retry-after", "Wed, 21 Oct 2015 07:28:00 GMT")], "");
        assert!(matches!(
            check(dated),
            Err(Error::RateLimited {
                reset_at: Some(Timestamp(1_445_412_480_000))
            })
        ));
    }

    #[test]
    fn credentials_go_only_to_the_api_origin_over_https() {
        let http = Http::new("https://api.github.com", Some(Authorization::Bearer("t".into()))).unwrap();
        assert!(http.url("/notifications").is_ok());
        assert!(http.url("https://API.github.com/notifications?page=2").is_ok());
        for elsewhere in [
            "https://evil.example.com/notifications",
            "http://api.github.com/notifications",
            "https://api.github.com:8443/notifications",
            "https://someone@api.github.com/notifications",
            "notifications",
        ] {
            assert!(http.url(elsewhere).is_err(), "{elsewhere}");
        }
        assert!(Http::new("http://ghe.example.com/api/v3", None).is_err());
    }

    /// A server on the loopback interface, answering every request with `reply(path)` (a whole
    /// HTTP response) and keeping each request's head, header names in lower case.
    struct Server {
        origin: String,
        heads: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl Server {
        /// A server reached as `http://{host}:<port>`. Another server is another origin by its
        /// port: the tests never depend on how `localhost` resolves.
        fn start(host: &str, reply: impl Fn(&str) -> String + Send + 'static) -> Self {
            use std::io::{Read as _, Write as _};

            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let origin = format!("http://{host}:{}", listener.local_addr().unwrap().port());
            let heads = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let kept = std::sync::Arc::clone(&heads);
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut stream) = stream else { continue };
                    let mut head = Vec::new();
                    let mut byte = [0; 1];
                    while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|read| read == 1) {
                        head.push(byte[0]);
                    }
                    let head = String::from_utf8_lossy(&head).to_ascii_lowercase();
                    let path = head.split(' ').nth(1).unwrap_or("/").to_owned();
                    kept.lock().unwrap().push(head);
                    let _ = stream.write_all(reply(&path).as_bytes());
                }
            });
            Self { origin, heads }
        }

        fn heads(&self) -> Vec<String> {
            self.heads.lock().unwrap().clone()
        }
    }

    fn reply(status: &str, headers: &[(&str, &str)], body: &str) -> String {
        use std::fmt::Write as _;

        let mut response = format!("HTTP/1.1 {status}\r\n");
        for (name, value) in headers {
            let _ = write!(response, "{name}: {value}\r\n");
        }
        let _ = write!(
            response,
            "content-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        );
        response
    }

    /// A client of `server` over plain HTTP, as [`Http::new`] builds it for HTTPS.
    fn client(server: &Server, authorization: Authorization) -> Http {
        Http::build(reqwest::Url::parse(&server.origin).unwrap(), Some(authorization), false).unwrap()
    }

    fn send(http: &Http, path: &str) -> Result<Response> {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(http.send(Request::get(path)))
    }

    /// Every way a connection authenticates, and how its credential shows in a request's head.
    fn credentials() -> [(Authorization, &'static str); 3] {
        [
            (Authorization::Bearer("s3cret".into()), "authorization: bearer s3cret"),
            (
                Authorization::Header {
                    name: "PRIVATE-TOKEN".into(),
                    value: "s3cret".into(),
                },
                "private-token: s3cret",
            ),
            (
                Authorization::Basic {
                    user: "me".into(),
                    password: "s3cret".into(),
                },
                // base64("me:s3cret")
                "authorization: basic bwu6cznjcmv0",
            ),
        ]
    }

    fn send_bounded(http: &Http, max_body: usize) -> Result<Response> {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(http.send(Request::get("/picture").max_body(max_body)))
    }

    #[test]
    fn a_url_is_logged_without_its_query_fragment_or_credentials() {
        let url =
            reqwest::Url::parse("https://me:s3cret@api.github.com/search/issues?q=crash&access_token=t#top").unwrap();
        assert_eq!(log_url(&url), "https://api.github.com/search/issues");
    }

    /// What `run` logs at `debug`.
    fn logged_at_debug(run: impl FnOnce()) -> String {
        #[derive(Clone, Default)]
        struct Sink(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);
        impl std::io::Write for Sink {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(buf);
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let sink = Sink::default();
        let writer = sink.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::DEBUG)
            .with_writer(move || writer.clone())
            .with_ansi(false)
            .with_span_events(tracing_subscriber::fmt::format::FmtSpan::CLOSE)
            .finish();
        tracing::subscriber::with_default(subscriber, run);
        String::from_utf8(sink.0.lock().unwrap().clone()).unwrap()
    }

    /// A request's span says its method, its path, its status and the quota left, how long it
    /// took as it closes; never a credential, a header's value or the query.
    #[test]
    fn a_request_is_logged_at_debug_with_its_status_and_quota_and_no_secret() {
        let server = Server::start("127.0.0.1", |_| {
            reply(
                "304 Not Modified",
                &[
                    ("x-ratelimit-remaining", "4321"),
                    ("x-ratelimit-limit", "5000"),
                    ("etag", "\"v-secret-etag\""),
                ],
                "",
            )
        });
        for (authorization, _) in credentials() {
            let http = client(&server, authorization);
            let said = logged_at_debug(|| {
                let request = Request::get("/notifications")
                    .query("participating", "private-value")
                    .etag(Some("\"v-secret-etag\"".to_owned()));
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap()
                    .block_on(http.send(request))
                    .unwrap();
            });
            assert!(said.contains("http.request"), "{said}");
            assert!(said.contains("method=\"GET\""), "{said}");
            assert!(said.contains("/notifications"), "{said}");
            assert!(said.contains("status=304"), "{said}");
            assert!(said.contains("remaining=4321"), "{said}");
            assert!(said.contains("time.busy="), "how long: {said}");
            for secret in ["s3cret", "me:", "private-value", "participating", "v-secret-etag"] {
                assert!(!said.contains(secret), "never logged");
            }
        }
    }

    /// A request that gets no answer says why in a word, never the error's text.
    #[test]
    fn a_request_without_an_answer_is_logged_with_its_error_kind() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        drop(listener);
        let http = Http::build(reqwest::Url::parse(&origin).unwrap(), None, false).unwrap();
        let said = logged_at_debug(|| {
            let _ = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(http.send(Request::get("/notifications")));
        });
        assert!(said.contains("error=\"unreachable\""), "{said}");
    }

    #[test]
    fn a_body_its_length_says_is_too_large_is_refused_before_it_is_read() {
        let server = Server::start("127.0.0.1", |_| reply("200 OK", &[], &"x".repeat(100)));
        let http = Http::build(reqwest::Url::parse(&server.origin).unwrap(), None, false).unwrap();
        let answer = send_bounded(&http, 10);
        assert!(
            matches!(answer, Err(Error::Other(ref message)) if message.contains("larger than 10 bytes")),
            "{:?}",
            answer.map(|answer| answer.body.len())
        );
        assert_eq!(send_bounded(&http, 100).unwrap().body.len(), 100, "at the limit");
    }

    #[test]
    fn a_body_without_a_length_is_read_only_up_to_the_limit() {
        // No `Content-Length`: the body ends when the connection closes.
        let server = Server::start("127.0.0.1", |_| {
            format!("HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n{}", "x".repeat(4096))
        });
        let http = Http::build(reqwest::Url::parse(&server.origin).unwrap(), None, false).unwrap();
        let answer = send_bounded(&http, 1000);
        assert!(
            matches!(answer, Err(Error::Other(ref message)) if message.contains("larger than 1000 bytes")),
            "{:?}",
            answer.map(|answer| answer.body.len())
        );
        assert_eq!(send_bounded(&http, 4096).unwrap().body.len(), 4096, "at the limit");
    }

    #[test]
    fn fetching_without_credentials_takes_only_https_urls() {
        let fetch = HttpFetch::default();
        for url in [
            "http://avatars.example.com/u/1",
            "https://me@avatars.example.com/u/1",
            "/u/1",
            "ftp://avatars.example.com/u/1",
        ] {
            let answer = futures::executor::block_on(fetch.fetch(Request::get(url)));
            assert!(matches!(answer, Err(Error::Other(_))), "{url}: {answer:?}");
        }
    }

    #[test]
    fn an_authority_is_a_urls_host_and_port_when_not_the_default() {
        assert_eq!(authority("https://api.github.com").as_deref(), Some("api.github.com"));
        assert_eq!(
            authority("https://GHE.example.com:8443/api/v3").as_deref(),
            Some("ghe.example.com:8443")
        );
        assert_eq!(
            authority("https://ghe.example.com:443/api/v3").as_deref(),
            Some("ghe.example.com")
        );
        assert_eq!(authority("not a url"), None);
    }

    #[test]
    fn a_request_may_set_its_own_timeout() {
        let slow = Server::start("127.0.0.1", |_| {
            std::thread::sleep(std::time::Duration::from_millis(1500));
            reply("200 OK", &[], "{}")
        });
        let http = client(&slow, Authorization::Bearer("s3cret".into()));
        let answer = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(http.send(Request::get("/slow").timeout(Duration::from_millis(100))));
        assert!(matches!(answer, Err(Error::Unreachable(_))), "{answer:?}");
    }

    #[test]
    fn credentials_go_to_the_api_and_follow_its_own_redirects() {
        for (authorization, credential) in credentials() {
            let api = Server::start("127.0.0.1", |path| match path {
                "/moved" => reply("301 Moved Permanently", &[("location", "/notifications")], ""),
                _ => reply("200 OK", &[], "[]"),
            });
            let http = client(&api, authorization);

            assert_eq!(send(&http, "/moved").unwrap().body, b"[]");

            let heads = api.heads();
            assert_eq!(heads.len(), 2, "the redirect within the API is followed");
            assert!(heads.iter().all(|head| head.contains(credential)), "{heads:?}");
        }
    }

    #[test]
    fn a_redirect_to_another_host_is_not_followed() {
        for (authorization, _) in credentials() {
            let elsewhere = Server::start("127.0.0.1", |_| reply("200 OK", &[], "stolen"));
            let target = format!("{}/collect", elsewhere.origin);
            let api = Server::start("127.0.0.1", move |_| {
                reply("302 Found", &[("location", target.as_str())], "")
            });
            let http = client(&api, authorization);

            let refused = send(&http, "/notifications").unwrap_err().to_string();
            assert!(
                refused.contains("not followed") && !refused.contains("collect"),
                "{refused}"
            );
            assert!(
                elsewhere.heads().is_empty(),
                "the other host received {:?}",
                elsewhere.heads()
            );
        }
    }

    #[test]
    fn a_redirect_to_another_host_is_handed_back_when_asked_unfollowed() {
        for (authorization, _) in credentials() {
            let elsewhere = Server::start("127.0.0.1", |_| reply("200 OK", &[], "stolen"));
            let target = format!("{}/signed?jwt=x", elsewhere.origin);
            let api = Server::start("127.0.0.1", move |_| {
                reply("302 Found", &[("location", target.as_str())], "")
            });
            let http = client(&api, authorization);

            let answer = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(http.send(Request::get("/file").redirect_back()))
                .unwrap();
            assert_eq!(answer.status, 302);
            assert_eq!(
                answer.redirect(),
                Some(format!("{}/signed?jwt=x", elsewhere.origin).as_str())
            );
            assert!(elsewhere.heads().is_empty(), "the client never goes there itself");
        }
    }

    #[test]
    fn only_public_addresses_are_public() {
        for private in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "255.255.255.255",
            "::1",
            "::",
            "fc00::1",
            "fd12::1",
            "fe80::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "2001:db8::1",
        ] {
            assert!(!is_public(private.parse().unwrap()), "{private}");
        }
        for public in ["140.82.112.3", "1.1.1.1", "2606:4700:4700::1111", "::ffff:140.82.112.3"] {
            assert!(is_public(public.parse().unwrap()), "{public}");
        }
    }

    #[test]
    fn the_client_without_credentials_never_reaches_this_machine_or_a_private_network() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let fetch = HttpFetch::default();
        for url in [
            "https://127.0.0.1:9/x.png",
            "https://[::1]:9/x.png",
            "https://10.0.0.1/x.png",
            "https://169.254.169.254/latest/meta-data",
            // A name resolving to this machine: refused at its lookup, no request made.
            "https://localhost:9/x.png",
            "http://example.com/x.png",
            "https://me:pw@example.com/x.png",
        ] {
            let refused = runtime.block_on(fetch.fetch(Request::get(url)));
            assert!(refused.is_err(), "{url}");
        }
    }

    #[test]
    fn a_path_on_its_host_is_read_normalised_and_nothing_hides_in_it() {
        assert_eq!(
            path_on_host("https://github.com/user-attachments/assets/0b9e", "github.com"),
            Some((
                "https://github.com/user-attachments/assets/0b9e".to_owned(),
                vec!["user-attachments".into(), "assets".into(), "0b9e".into()]
            ))
        );
        // Dot segments resolved before the path is looked at: what is checked is what is asked.
        assert_eq!(
            path_on_host(
                "https://github.com/user-attachments/assets/../../settings",
                "github.com"
            )
            .map(|(_, segments)| segments),
            Some(vec!["settings".into()])
        );
        assert_eq!(
            path_on_host(
                "https://github.com/user-attachments/assets/%2e%2e/%2e%2e/x",
                "github.com"
            )
            .map(|(_, segments)| segments),
            Some(vec!["x".into()])
        );
        for hidden in [
            "https://github.com/a/b%2fc",
            "https://github.com/a/b%5Cc",
            "https://github.com/a/.%2e./c",
            "https://github.com/a//c",
            "https://elsewhere.example/a",
        ] {
            assert_eq!(path_on_host(hidden, "github.com"), None, "{hidden}");
        }
    }

    #[test]
    fn a_relative_redirect_handed_back_is_made_absolute() {
        let api = Server::start("127.0.0.1", |path| match path {
            // Followed: within the origin.
            "/a" => reply("302 Found", &[("location", "/b")], ""),
            _ => reply("200 OK", &[], "here"),
        });
        let http = client(&api, Authorization::Bearer("s3cret".into()));
        let answer = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(http.send(Request::get("/a").redirect_back()))
            .unwrap();
        assert_eq!(answer.body, b"here", "a redirect within the origin is followed as ever");
        assert_eq!(answer.redirect(), None);
    }

    #[test]
    fn a_next_link_or_a_payload_url_to_another_host_gets_nothing() {
        for (authorization, _) in credentials() {
            let elsewhere = Server::start("127.0.0.1", |_| reply("200 OK", &[], "[]"));
            let next = format!("<{}/notifications?page=2>; rel=\"next\"", elsewhere.origin);
            let payload = format!(r#"{{"url":"{}/repos/acme/widget/pulls/12"}}"#, elsewhere.origin);
            let api = Server::start("127.0.0.1", move |_| {
                reply("200 OK", &[("link", next.as_str())], &payload)
            });
            let http = client(&api, authorization);

            let first = send(&http, "/notifications").unwrap();
            let next = first.next_page().unwrap();
            let subject = first.json::<serde_json::Value>().unwrap()["url"]
                .as_str()
                .unwrap()
                .to_owned();
            for url in [next, subject] {
                let refused = send(&http, &url).unwrap_err().to_string();
                // The refusal names the other origin, never the path or query.
                assert!(
                    refused.contains(&elsewhere.origin) && !refused.contains("page=2"),
                    "{refused}"
                );
            }
            assert!(
                elsewhere.heads().is_empty(),
                "the other host received {:?}",
                elsewhere.heads()
            );
        }
    }

    #[test]
    fn a_path_cannot_move_a_request_to_another_host() {
        let elsewhere = Server::start("127.0.0.1", |_| reply("200 OK", &[], "[]"));
        let api = Server::start("127.0.0.1", |_| reply("200 OK", &[], "[]"));
        let http = client(&api, Authorization::Bearer("s3cret".into()));
        let port = elsewhere.origin.rsplit(':').next().unwrap().to_owned();

        // Glued to the base `http://127.0.0.1:<port>`, this would name another authority.
        let path = format!("@127.0.0.1:{port}/collect");
        assert!(send(&http, &path).is_err(), "{path}");
        assert!(
            elsewhere.heads().is_empty(),
            "the other host received {:?}",
            elsewhere.heads()
        );
    }

    #[test]
    fn a_redirect_carrying_credentials_is_not_followed_even_on_the_same_origin() {
        let own = std::sync::Arc::new(std::sync::OnceLock::<String>::new());
        let target = std::sync::Arc::clone(&own);
        let api = Server::start("127.0.0.1", move |path| match path {
            "/moved" => {
                let port = target.get().cloned().unwrap_or_default();
                let location = format!("http://someone:pass@127.0.0.1:{port}/notifications");
                reply("302 Found", &[("location", location.as_str())], "")
            }
            _ => reply("200 OK", &[], "[]"),
        });
        own.set(api.origin.rsplit(':').next().unwrap().to_owned()).unwrap();
        let http = client(&api, Authorization::Bearer("s3cret".into()));

        let refused = send(&http, "/moved").unwrap_err().to_string();
        assert!(!refused.contains("someone") && !refused.contains("pass"), "{refused}");
        assert_eq!(api.heads().len(), 1, "the redirect is not followed: {:?}", api.heads());
    }

    #[test]
    fn a_base_carrying_credentials_is_refused() {
        let refused = Http::new("https://me:pw@api.github.com", None).unwrap_err().to_string();
        assert!(!refused.contains("pw"), "{refused}");
    }

    #[test]
    fn a_url_with_a_user_name_is_refused_saying_so() {
        let http = Http::new("https://api.github.com", None).unwrap();
        let refused = http
            .url("https://someone@api.github.com/notifications")
            .unwrap_err()
            .to_string();
        assert!(
            refused.contains("user name or password") && !refused.contains("someone"),
            "{refused}"
        );
    }

    #[test]
    fn up_to_five_redirects_are_followed() {
        // `/hop/<n>` redirects to `/hop/<n + 1>` until `<last>`, which answers.
        let chain = |last: usize| {
            Server::start("127.0.0.1", move |path| {
                let hop: usize = path.trim_start_matches("/hop/").parse().unwrap_or(0);
                if hop < last {
                    let next = format!("/hop/{}", hop + 1);
                    reply("302 Found", &[("location", next.as_str())], "")
                } else {
                    reply("200 OK", &[], "[]")
                }
            })
        };
        let five = chain(MAX_REDIRECTS);
        let http = client(&five, Authorization::Bearer("s3cret".into()));
        assert_eq!(send(&http, "/hop/0").unwrap().body, b"[]", "{:?}", five.heads());

        let six = chain(MAX_REDIRECTS + 1);
        let http = client(&six, Authorization::Bearer("s3cret".into()));
        assert!(send(&http, "/hop/0").is_err());
        assert_eq!(
            six.heads().len(),
            MAX_REDIRECTS + 1,
            "the sixth redirect is not followed"
        );
    }

    /// A key as long as real ones (164 characters): longer than what a raw body is cut to.
    fn long_key() -> String {
        format!("sk-proj-{}", "Ab3dE6gH9jK2mN5pQ8sT1vW4yZ7".repeat(6))
    }

    #[test]
    fn an_error_nested_as_openai_and_anthropic_write_it_is_read() {
        let openai = r#"{"error":{"message":"Incorrect API key provided","type":"invalid_request_error"}}"#;
        assert!(
            matches!(check(response(401, &[], openai)), Err(Error::Unauthorized(m)) if m == "Incorrect API key provided")
        );
        let anthropic = r#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#;
        assert!(
            matches!(check(response(401, &[], anthropic)), Err(Error::Unauthorized(m)) if m == "invalid x-api-key")
        );
    }

    #[test]
    fn an_error_listed_as_jira_writes_it_is_read() {
        let jira = r#"{"errorMessages":["Error in the JQL Query: 'x' is a reserved word."],"errors":{}}"#;
        assert!(
            matches!(check(response(400, &[], jira)), Err(Error::Other(m)) if m == "HTTP 400: Error in the JQL Query: 'x' is a reserved word.")
        );
    }

    #[test]
    fn redacting_takes_the_secret_and_what_a_cut_left_of_it() {
        let key = long_key();
        assert_eq!(redact(&format!("bad key {key}!"), &key), "bad key …!");
        assert_eq!(redact(&format!("bad key {}", &key[..40]), &key), "bad key …");
        assert_eq!(redact("nothing here", &key), "nothing here");
        assert_eq!(
            redact("ends with s", "sk-x"),
            "ends with s",
            "a letter or two is not a key"
        );
    }

    #[test]
    fn a_client_never_repeats_its_own_key_in_an_error() {
        let key = long_key();
        let raw = format!("{}{key}", "x".repeat(100));
        let json = format!(r#"{{"error":{{"message":"Incorrect API key provided: {key}"}}}}"#);
        for body in [raw, json] {
            let api = Server::start("127.0.0.1", move |_| reply("401 Unauthorized", &[], &body));
            let http = client(&api, Authorization::Bearer(key.clone()));
            let error = send(&http, "/v1/models").unwrap_err().to_string();
            assert!(!error.contains(&key[..12]), "{error}");
        }
    }

    #[test]
    fn a_requests_own_headers_are_sent() {
        let api = Server::start("127.0.0.1", |_| reply("200 OK", &[], "{}"));
        let http = client(&api, Authorization::Bearer("s3cret".into()));
        let request = Request::get("/v1/models").header("anthropic-version", "2023-06-01");
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(http.send(request))
            .unwrap();
        let heads = api.heads();
        assert!(heads[0].contains("anthropic-version: 2023-06-01"), "{heads:?}");
    }

    #[test]
    fn an_endpoint_takes_plain_http_only_where_no_key_leaves_the_machine() {
        let key = || Some(Authorization::Bearer("s3cret".into()));
        for local in ["http://localhost:11434", "http://127.0.0.1:4000/", "http://[::1]:8080"] {
            assert!(Http::for_endpoint(local, key()).is_ok(), "{local}");
        }
        assert!(Http::for_endpoint("https://llm.example.com", key()).is_ok());
        assert!(
            Http::for_endpoint("http://ollama.example.com:11434", None).is_ok(),
            "no key, nothing secret goes over plain HTTP"
        );
        let refused = Http::for_endpoint("http://llm.example.com", key())
            .unwrap_err()
            .to_string();
        assert!(refused.contains("not HTTPS"), "{refused}");
        assert!(Http::for_endpoint("ftp://llm.example.com", None).is_err());
        assert!(Http::for_endpoint("https://me:pw@llm.example.com", None).is_err());
    }

    #[test]
    fn a_key_may_go_over_https_or_to_this_machine_only() {
        for url in [
            "https://llm.example.com",
            "http://localhost:11434",
            "http://LOCALHOST:1",
            "http://127.0.0.1:4000/",
            "http://[::1]:8080",
        ] {
            assert!(key_may_go_to(url), "{url}");
        }
        for url in [
            "http://llm.example.com",
            "http://192.168.1.2:4000",
            "ftp://localhost",
            "not a url",
        ] {
            assert!(!key_may_go_to(url), "{url}");
        }
    }

    #[test]
    fn an_endpoint_on_this_machine_is_reached_over_plain_http_with_its_key() {
        let api = Server::start("127.0.0.1", |_| reply("200 OK", &[], "{}"));
        let http = Http::for_endpoint(&api.origin, Some(Authorization::Bearer("s3cret".into()))).unwrap();
        send(&http, "/v1/models").unwrap();
        assert!(api.heads()[0].contains("authorization: bearer s3cret"));
    }

    #[test]
    fn the_client_never_prints_its_token() {
        let http = Http::new("https://api.github.com", Some(Authorization::Bearer("s3cret".into()))).unwrap();
        assert!(!format!("{http:?}").contains("s3cret"));
    }

    #[test]
    fn tokens_never_print() {
        assert_eq!(format!("{:?}", Authorization::Bearer("secret".into())), "Bearer");
    }
}
