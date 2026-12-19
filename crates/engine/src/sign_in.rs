//! Signing in to a provider known by name ([`KnownProvider`]) in the browser, for a key the user
//! never types. All of it happens on this machine: the browser comes back to a listener on the
//! loopback interface, open for this one sign-in, and the key goes from the provider to the
//! keychain. No client is registered, and nothing of ours stands in between. Which provider
//! signs in how is data ([`SignIn`]): nothing here names one.
//!
//! [`SignIn::KeyByPkce`] (OpenRouter's):
//!
//! 1. A verifier (32 random bytes), its S256 challenge and a `state`; a listener on `127.0.0.1`,
//!    any free port.
//! 2. The user's browser opens [`SignInStarted::url`]; they sign in and approve (they may set
//!    the key's credit limit and expiry there).
//! 3. The browser comes back to `http://localhost:<port>/callback?code=…&state=…`; only a request
//!    with this sign-in's `state` is taken. The code and the verifier are exchanged for a key. A
//!    user who refuses is not sent back: the wait ends when [`SignInStarted::done`] is dropped,
//!    or after ten minutes, as long as a code lives.
//! 4. The key is stored as the provider's (added when there is none at the known URL, replaced
//!    when there is one), which `providers.toml` records as signed in (`sign_in`).

use std::fmt::Write as _;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use gargouille_llm::{ApiKey, KnownProvider, NewProvider, SignIn, account};
use gargouille_source::http::{Method, Request};
use serde::Deserialize;
use sha2::{Digest as _, Sha256};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};

use crate::handle::{Answer, Handle};
use crate::providers;
use crate::{Error, Result, Shared};

/// How long the user has to sign in and approve.
const WAIT: Duration = Duration::from_mins(10);

/// How long a connection has to send its request.
const REQUEST_WAIT: Duration = Duration::from_secs(5);

/// How much of a request is read: its first line, with room.
const REQUEST_BYTES: usize = 8 * 1024;

/// A sign-in, started: the page to open, and what comes of it.
#[derive(Debug)]
pub struct SignInStarted {
    /// The page to open in the user's browser.
    pub url: String,
    /// The id of the provider the key was stored for, once the user approved. Dropping it gives
    /// the sign-in up: the listener closes.
    pub done: Handle<String>,
}

/// The label the key gets at the provider, where the user may change it.
const KEY_LABEL: &str = "Gargouille";

/// A PKCE verifier, its S256 challenge, and the `state` the browser comes back with.
struct Pkce {
    verifier: String,
    challenge: String,
    state: String,
}

impl Pkce {
    fn new() -> Result<Self> {
        let (mut random, mut state) = ([0_u8; 32], [0_u8; 16]);
        getrandom::fill(&mut random)
            .and_then(|()| getrandom::fill(&mut state))
            .map_err(|error| sign_in(format!("no random bytes ({error})")))?;
        Ok(Self::of(&random, &state))
    }

    /// The verifier written from `random` (43 characters of the unreserved set), the state from
    /// `state`.
    fn of(random: &[u8; 32], state: &[u8; 16]) -> Self {
        let encode = |bytes: &[u8]| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
        let verifier = encode(random);
        let challenge = encode(&Sha256::digest(verifier.as_bytes()));
        Self {
            verifier,
            challenge,
            state: encode(state),
        }
    }
}

fn sign_in(why: impl Into<String>) -> Error {
    Error::SignIn(why.into())
}

/// The page where the user approves, coming back to `port` on this machine.
fn authorize_url(authorize: &str, port: u16, pkce: &Pkce) -> String {
    let callback = format!("http://localhost:{port}/callback");
    let mut url = reqwest::Url::parse(authorize).expect("a known provider's URL");
    url.query_pairs_mut()
        .append_pair("callback_url", &callback)
        .append_pair("code_challenge", &pkce.challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", &pkce.state)
        .append_pair("key_label", KEY_LABEL);
    url.into()
}

/// Starts a sign-in to the known provider `id`: listens, and says which page to open.
pub(crate) async fn start(shared: Arc<Shared>, id: String) -> Result<SignInStarted> {
    let known = KnownProvider::by_id(&id).ok_or_else(|| sign_in(format!("{id:?} is not a provider known by name")))?;
    let Some(SignIn::KeyByPkce {
        authorize, exchange, ..
    }) = known.sign_in
    else {
        return Err(sign_in(format!("{} has no sign-in: its key is pasted", known.name)));
    };
    let pkce = Pkce::new()?;
    // IPv4 only would miss a browser resolving `localhost` to `::1` first on a machine without
    // fallback; the browsers in use try both.
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|error| sign_in(format!("cannot listen on this machine ({error})")))?;
    let port = listener
        .local_addr()
        .map_err(|error| sign_in(error.to_string()))?
        .port();
    let url = authorize_url(authorize, port, &pkce);
    let (mut answer, done): (Answer<String>, _) = Handle::pair();
    tokio::spawn(async move {
        let finished = tokio::select! {
            () = answer.given_up_at_last() => return,
            finished = finish(&shared, known, exchange, &listener, &pkce) => finished,
        };
        answer.send(finished);
    });
    Ok(SignInStarted { url, done })
}

/// Waits for the browser, exchanges its code and stores the key: the provider's id.
async fn finish(
    shared: &Arc<Shared>,
    known: &'static KnownProvider,
    exchange_path: &str,
    listener: &TcpListener,
    pkce: &Pkce,
) -> Result<String> {
    let code = tokio::time::timeout(WAIT, callback(listener, known.name, &pkce.state))
        .await
        .map_err(|_| sign_in("the browser did not come back in time"))??;
    let key = exchange(shared, known, exchange_path, &code, &pkce.verifier).await?;
    store(shared, known, key).await
}

/// What a request to the listener is.
#[derive(Debug, PartialEq, Eq)]
enum Came {
    /// The browser coming back with a code.
    Code(String),
    /// The browser coming back without one: what it said instead.
    Refused(String),
    /// Something else (a favicon, another program, another sign-in's state): answered 404, the
    /// wait goes on.
    Other,
}

/// What the request starting with `head` is, for the sign-in that sent `state`.
fn came(head: &str, state: &str) -> Came {
    let mut line = head.lines().next().unwrap_or_default().split(' ');
    let (Some("GET"), Some(target)) = (line.next(), line.next()) else {
        return Came::Other;
    };
    let Ok(url) = reqwest::Url::parse(&format!("http://localhost{target}")) else {
        return Came::Other;
    };
    if url.path() != "/callback" {
        return Came::Other;
    }
    let value = |name: &str| {
        url.query_pairs()
            .find(|(key, value)| key == name && !value.is_empty())
            .map(|(_, value)| value.into_owned())
    };
    if value("state").as_deref() != Some(state) {
        return Came::Other;
    }
    match value("code") {
        Some(code) => Came::Code(code),
        None => Came::Refused(
            value("error_description")
                .or_else(|| value("error"))
                .unwrap_or_else(|| "no code".to_owned()),
        ),
    }
}

/// The start of what `stream` sends, up to its headers' end.
async fn head(stream: &mut TcpStream) -> String {
    let mut read = Vec::new();
    let mut buffer = [0_u8; 1024];
    while read.len() < REQUEST_BYTES && !read.windows(4).any(|window| window == b"\r\n\r\n") {
        match stream.read(&mut buffer).await {
            Ok(0) | Err(_) => break,
            Ok(count) => read.extend_from_slice(&buffer[..count]),
        }
    }
    String::from_utf8_lossy(&read).into_owned()
}

async fn respond(stream: &mut TcpStream, status: &str, said: &str) {
    let body = format!(
        "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>Gargouille</title>\
         <body style=\"font-family: system-ui, sans-serif; margin: 4rem auto; max-width: 32rem\">\
         <h1>Gargouille</h1><p>{said}</p></body></html>"
    );
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;
}

/// Answers the connections to `listener` until the browser comes back: its code.
async fn callback(listener: &TcpListener, name: &str, state: &str) -> Result<String> {
    loop {
        let (mut stream, _) = listener
            .accept()
            .await
            .map_err(|error| sign_in(format!("cannot listen on this machine ({error})")))?;
        // A connection that says nothing (a browser's spare one) does not hold the next.
        let Ok(head) = tokio::time::timeout(REQUEST_WAIT, head(&mut stream)).await else {
            continue;
        };
        match came(&head, state) {
            Came::Code(code) => {
                respond(
                    &mut stream,
                    "200 OK",
                    &format!("{name} answered. You can close this tab and go back to Gargouille."),
                )
                .await;
                return Ok(code);
            }
            Came::Refused(why) => {
                respond(
                    &mut stream,
                    "400 Bad Request",
                    &format!("{name} gave no code: nothing was changed. You can close this tab."),
                )
                .await;
                return Err(sign_in(format!("{name} gave no code ({why})")));
            }
            Came::Other => respond(&mut stream, "404 Not Found", "Nothing here.").await,
        }
    }
}

/// Exchanges `code` for a key, proving with `verifier` that this app asked for it.
async fn exchange(shared: &Shared, known: &KnownProvider, path: &str, code: &str, verifier: &str) -> Result<ApiKey> {
    #[derive(Deserialize)]
    struct Exchanged {
        key: String,
    }
    let transport = shared.llm.connect(known.url, None)?;
    let name = known.name;
    let request = Request::new(Method::Post, path).json(serde_json::json!({
        "code": code,
        "code_verifier": verifier,
        "code_challenge_method": "S256",
    }));
    let response = transport
        .send(request)
        .await
        .map_err(|error| sign_in(format!("{name} refused the code: {error}")))?;
    let exchanged: Exchanged = response
        .json()
        .map_err(|_| sign_in(format!("{name} answered without a key")))?;
    if exchanged.key.trim().is_empty() {
        return Err(sign_in(format!("{name} answered without a key")));
    }
    Ok(ApiKey::new(exchanged.key))
}

/// Stores `key` for the provider at `known`'s URL, recorded as signed in: the one configured,
/// its key replaced, or a new one. Its id.
async fn store(shared: &Arc<Shared>, known: &'static KnownProvider, key: ApiKey) -> Result<String> {
    let config = providers::config(shared).await?;
    if let Some(configured) = config.providers.iter().find(|provider| provider.url == known.url) {
        let provider = NewProvider {
            id: configured.id.clone(),
            name: configured.name.clone(),
            url: configured.url.clone(),
            forms: configured.forms.clone(),
        };
        providers::edit_signed_in(Arc::clone(shared), provider, key, known.id).await?;
        return Ok(configured.id.clone());
    }
    // Its id may name something else (a gateway the user called so).
    let taken = |id: &str| config.providers.iter().any(|provider| provider.id == id);
    // One more candidate than there are providers: one is free.
    let id = std::iter::once(known.id.to_owned())
        .chain((2..config.providers.len() + 3).map(|number| format!("{}-{number}", known.id)))
        .find(|id| !taken(id))
        .expect("more ids than providers");
    let provider = NewProvider {
        id: id.clone(),
        name: known.name.to_owned(),
        url: known.url.to_owned(),
        forms: known.forms.to_vec(),
    };
    providers::add_signed_in(Arc::clone(shared), provider, key, known.id).await?;
    Ok(id)
}

/// The page where the user manages the key provider `id` signed in for (to revoke it); `None`
/// when its key was not signed in for, or is gone. The key's hash is in it, never the key.
pub(crate) async fn key_page(shared: &Shared, id: &str) -> Result<Option<String>> {
    let config = providers::config(shared).await?;
    let provider = config
        .provider(id)
        .ok_or_else(|| Error::UnknownProvider(id.to_owned()))?;
    let Some(SignIn::KeyByPkce { key_page, .. }) = provider
        .sign_in
        .as_deref()
        .and_then(KnownProvider::by_id)
        .and_then(|known| known.sign_in)
    else {
        return Ok(None);
    };
    let Some(key) = providers::given(shared.tokens.get(&account(id)).await?.map(ApiKey::from)) else {
        return Ok(None);
    };
    let mut page = key_page.to_owned();
    for byte in Sha256::digest(key.expose().as_bytes()) {
        let _ = write!(page, "{byte:02x}");
    }
    Ok(Some(page))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 7636, appendix B.
    fn pkce() -> Pkce {
        let random = [
            116, 24, 223, 180, 151, 153, 224, 37, 79, 250, 96, 125, 216, 173, 187, 186, 22, 212, 37, 77, 105, 214, 191,
            240, 91, 88, 5, 88, 83, 132, 141, 121,
        ];
        Pkce::of(&random, &[7; 16])
    }

    #[test]
    fn the_challenge_is_the_verifiers_sha256_in_unpadded_base64url() {
        let pkce = pkce();
        assert_eq!(pkce.verifier, "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk");
        assert_eq!(pkce.challenge, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        assert_eq!(pkce.state, "BwcHBwcHBwcHBwcHBwcHBw");
    }

    #[test]
    fn two_sign_ins_share_neither_verifier_nor_state() {
        let (one, other) = (Pkce::new().unwrap(), Pkce::new().unwrap());
        assert_ne!(one.verifier, other.verifier);
        assert_ne!(one.state, other.state);
    }

    #[test]
    fn the_page_to_open_comes_back_to_this_machine() {
        assert_eq!(
            authorize_url("https://openrouter.ai/auth", 49152, &pkce()),
            "https://openrouter.ai/auth?callback_url=http%3A%2F%2Flocalhost%3A49152%2Fcallback\
             &code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM&code_challenge_method=S256\
             &state=BwcHBwcHBwcHBwcHBwcHBw&key_label=Gargouille"
        );
    }

    #[test]
    fn only_the_callback_with_this_sign_ins_state_ends_the_wait() {
        let came = |head: &str| came(head, "s1");
        assert_eq!(
            came("GET /callback?code=a%2Fb%2Bc&state=s1 HTTP/1.1\r\nHost: localhost\r\n\r\n"),
            Came::Code("a/b+c".into())
        );
        assert_eq!(
            came("GET /callback?error=access_denied&state=s1 HTTP/1.1\r\n\r\n"),
            Came::Refused("access_denied".into())
        );
        assert_eq!(
            came("GET /callback?code=&state=s1 HTTP/1.1\r\n\r\n"),
            Came::Refused("no code".into())
        );
        for other in [
            "GET /callback?code=1 HTTP/1.1\r\n\r\n",
            "GET /callback?code=1&state=s2 HTTP/1.1\r\n\r\n",
            "GET /favicon.ico HTTP/1.1\r\n\r\n",
            "GET /callback/x?code=1&state=s1 HTTP/1.1\r\n\r\n",
            "POST /callback?code=1&state=s1 HTTP/1.1\r\n\r\n",
            "",
        ] {
            assert_eq!(came(other), Came::Other, "{other:?}");
        }
    }
}
