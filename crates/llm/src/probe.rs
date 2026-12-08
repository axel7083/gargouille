//! Testing a provider: its models asked for in each API form, the two kept apart.

use futures::future::BoxFuture;
use gargouille_source::http::{Authorization, Http, Request, Transport};
use serde::Deserialize;

use crate::{ApiForm, ApiKey};

/// The `anthropic-version` sent with Anthropic's form.
pub const ANTHROPIC_VERSION: &str = "2023-06-01";

/// Pages of Anthropic's listing followed, at most: a gateway paging forever is stopped.
const MAX_PAGES: usize = 50;

/// How a test reaches a provider: HTTP in the app ([`HttpConnect`]), recorded responses in
/// tests.
pub trait Connect: Send + Sync {
    /// A transport to `url` (a provider's base URL, without `/v1`), each request authenticated
    /// with `authorization`.
    ///
    /// # Errors
    ///
    /// When the URL is refused before anything is sent (a key over plain HTTP to another
    /// machine).
    fn connect(&self, url: &str, authorization: Option<Authorization>)
    -> gargouille_source::Result<Box<dyn Transport>>;
}

/// The app's: [`Http::for_endpoint`], proxy and trust store aware.
#[derive(Debug, Clone, Copy, Default)]
pub struct HttpConnect;

impl Connect for HttpConnect {
    fn connect(
        &self,
        url: &str,
        authorization: Option<Authorization>,
    ) -> gargouille_source::Result<Box<dyn Transport>> {
        Ok(Box::new(Http::for_endpoint(url, authorization)?))
    }
}

/// What a test found for one API form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormTest {
    /// The provider speaks it: the models it lists in this form, in its order.
    Speaks {
        /// The models' ids.
        models: Vec<String>,
    },
    /// The key is missing, wrong or not allowed to list models (401, 403).
    KeyRefused {
        /// What the provider said (the key, if it repeats it, left out).
        message: String,
    },
    /// No listing at this URL in this form (404): a wrong URL, or a provider not speaking it.
    NotFound,
    /// Too many requests (429): try again later.
    RateLimited,
    /// The provider cannot be reached (no network, VPN down, nothing listening).
    Unreachable {
        /// Why.
        message: String,
    },
    /// The provider answered, but not a listing of this form (another shape, another status).
    Unexpected {
        /// What was wrong.
        message: String,
    },
    /// Nothing was sent: the URL was refused (a key over plain HTTP to another machine).
    NotTried {
        /// Why.
        message: String,
    },
}

impl FormTest {
    /// Whether the provider speaks this form.
    #[must_use]
    pub fn speaks(&self) -> bool {
        matches!(self, Self::Speaks { .. })
    }

    /// Whether it says something about the provider: it speaks the form or answered it does
    /// not. Not when it could not be asked (unreachable, rate limited, not tried).
    #[must_use]
    pub fn is_answer(&self) -> bool {
        matches!(
            self,
            Self::Speaks { .. } | Self::KeyRefused { .. } | Self::NotFound | Self::Unexpected { .. }
        )
    }
}

/// What a test found, form by form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderTest {
    /// OpenAI's form.
    pub openai: FormTest,
    /// Anthropic's form.
    pub anthropic: FormTest,
}

impl ProviderTest {
    /// What it found for `form`.
    #[must_use]
    pub fn form(&self, form: ApiForm) -> &FormTest {
        match form {
            ApiForm::OpenAi => &self.openai,
            ApiForm::Anthropic => &self.anthropic,
        }
    }

    /// The forms the provider speaks.
    #[must_use]
    pub fn forms(&self) -> Vec<ApiForm> {
        ApiForm::ALL
            .into_iter()
            .filter(|form| self.form(*form).speaks())
            .collect()
    }

    /// The forms to record for a provider recorded as speaking `before`: each form the test got
    /// an answer for is as it found; one it could not ask (unreachable…) stays as it was.
    #[must_use]
    pub fn recorded(&self, before: &[ApiForm]) -> Vec<ApiForm> {
        ApiForm::ALL
            .into_iter()
            .filter(|form| {
                let found = self.form(*form);
                if found.is_answer() {
                    found.speaks()
                } else {
                    before.contains(form)
                }
            })
            .collect()
    }
}

/// Tests the provider at `url` (without `/v1`) with `key` (none for a provider that takes none):
/// lists its models in each API form, both at once.
///
/// - OpenAI's: `GET {url}/v1/models` with `Authorization: Bearer <key>`, `data[].id`.
/// - Anthropic's: `GET {url}/v1/models` with `x-api-key: <key>` and `anthropic-version`,
///   `data[].id`, every page (`has_more`, `last_id`, asked again with `after_id`).
pub async fn probe(connect: &dyn Connect, url: &str, key: Option<&ApiKey>) -> ProviderTest {
    let (openai, anthropic) = futures::join!(
        form(connect, url, key, ApiForm::OpenAi),
        form(connect, url, key, ApiForm::Anthropic)
    );
    ProviderTest { openai, anthropic }
}

fn form<'a>(connect: &'a dyn Connect, url: &'a str, key: Option<&'a ApiKey>, form: ApiForm) -> BoxFuture<'a, FormTest> {
    Box::pin(async move {
        let authorization = key.map(|key| match form {
            ApiForm::OpenAi => Authorization::Bearer(key.expose().to_owned()),
            ApiForm::Anthropic => Authorization::Header {
                name: "x-api-key".to_owned(),
                value: key.expose().to_owned(),
            },
        });
        let transport = match connect.connect(url, authorization) {
            Ok(transport) => transport,
            Err(error) => {
                return FormTest::NotTried {
                    message: redact(&error.to_string(), key),
                };
            }
        };
        let found = match form {
            ApiForm::OpenAi => openai(transport.as_ref()).await,
            ApiForm::Anthropic => anthropic(transport.as_ref()).await,
        };
        match found {
            Ok(models) => FormTest::Speaks { models },
            Err(error) => failed(error, key),
        }
    })
}

/// A listing's entries: only their ids are read.
#[derive(Deserialize)]
struct Model {
    id: String,
}

async fn openai(transport: &dyn Transport) -> Result<Vec<String>, Failure> {
    #[derive(Deserialize)]
    struct Listing {
        data: Vec<Model>,
    }
    let response = transport.send(Request::get("/v1/models")).await?;
    let listing: Listing = serde_json::from_slice(&response.body)
        .map_err(|error| Failure::Shape(format!("not OpenAI's listing of models ({error})")))?;
    Ok(listing.data.into_iter().map(|model| model.id).collect())
}

async fn anthropic(transport: &dyn Transport) -> Result<Vec<String>, Failure> {
    #[derive(Deserialize)]
    struct Page {
        data: Vec<Model>,
        has_more: bool,
        last_id: Option<String>,
    }
    let mut models = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let mut request = Request::get("/v1/models").header("anthropic-version", ANTHROPIC_VERSION);
        if let Some(after) = &after {
            request = request.query("after_id", after.as_str());
        }
        let response = transport.send(request).await?;
        let page: Page = serde_json::from_slice(&response.body)
            .map_err(|error| Failure::Shape(format!("not Anthropic's listing of models ({error})")))?;
        models.extend(page.data.into_iter().map(|model| model.id));
        if !page.has_more {
            return Ok(models);
        }
        match page.last_id {
            Some(last) if after.as_ref() != Some(&last) => after = Some(last),
            _ => {
                return Err(Failure::Shape(
                    "Anthropic's listing says it has more, but not after which model".to_owned(),
                ));
            }
        }
    }
    Err(Failure::Shape(format!(
        "Anthropic's listing has more than {MAX_PAGES} pages"
    )))
}

/// Why a form's listing failed.
enum Failure {
    /// The request failed.
    Source(gargouille_source::Error),
    /// The answer is not this form's listing.
    Shape(String),
}

impl From<gargouille_source::Error> for Failure {
    fn from(error: gargouille_source::Error) -> Self {
        Self::Source(error)
    }
}

fn failed(failure: Failure, key: Option<&ApiKey>) -> FormTest {
    use gargouille_source::Error;

    let error = match failure {
        Failure::Shape(message) => return FormTest::Unexpected { message },
        Failure::Source(error) => error,
    };
    match error {
        Error::Unauthorized(message) => FormTest::KeyRefused {
            message: redact(&message, key),
        },
        Error::NotFound => FormTest::NotFound,
        Error::RateLimited { .. } => FormTest::RateLimited,
        Error::Unreachable(message) => FormTest::Unreachable {
            message: redact(&message, key),
        },
        Error::Other(message) => FormTest::Unexpected {
            message: redact(&message, key),
        },
        Error::Unsupported => FormTest::Unexpected {
            message: error.to_string(),
        },
    }
}

/// `message` without `key`, whole or cut: what a provider answers may repeat it, and a
/// transport may have cut its answer short in the middle of it.
fn redact(message: &str, key: Option<&ApiKey>) -> String {
    match key {
        Some(key) => gargouille_source::http::redact(message, key.expose()),
        None => message.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use futures::executor::block_on;
    use gargouille_source::http::{Method, Response};
    use gargouille_source::replay::{Replay, ok, status};

    use super::*;

    const KEY: &str = "sk-test-s3cret";

    /// A gateway answering `GET /v1/models` by the request's form, as LiteLLM does: Anthropic's
    /// when it carries `anthropic-version`, OpenAI's otherwise. Keeps how each transport
    /// authenticated.
    #[derive(Default)]
    struct Gateway {
        openai: Replay,
        anthropic: Replay,
        authorizations: Mutex<Vec<Option<Authorization>>>,
        urls: Mutex<Vec<String>>,
    }

    struct Via(Arc<Gateway>);

    impl Transport for Via {
        fn send(&self, request: Request) -> BoxFuture<'_, gargouille_source::Result<Response>> {
            if request.headers.iter().any(|(name, _)| name == "anthropic-version") {
                self.0.anthropic.send(request)
            } else {
                self.0.openai.send(request)
            }
        }
    }

    impl Connect for Arc<Gateway> {
        fn connect(
            &self,
            url: &str,
            authorization: Option<Authorization>,
        ) -> gargouille_source::Result<Box<dyn Transport>> {
            self.urls.lock().unwrap().push(url.to_owned());
            self.authorizations.lock().unwrap().push(authorization);
            Ok(Box::new(Via(Arc::clone(self))))
        }
    }

    /// Nothing listens.
    struct Down;

    struct Refused;

    impl Transport for Refused {
        fn send(&self, _: Request) -> BoxFuture<'_, gargouille_source::Result<Response>> {
            Box::pin(async {
                Err(gargouille_source::Error::Unreachable(
                    "error sending request: connection refused".into(),
                ))
            })
        }
    }

    impl Connect for Down {
        fn connect(&self, _: &str, _: Option<Authorization>) -> gargouille_source::Result<Box<dyn Transport>> {
            Ok(Box::new(Refused))
        }
    }

    fn key() -> ApiKey {
        ApiKey::new(KEY)
    }

    const OPENAI_MODELS: &str =
        r#"{"object":"list","data":[{"id":"gpt-5","object":"model"},{"id":"openai/gpt-5-mini","object":"model"}]}"#;

    #[test]
    fn openais_form_lists_its_models_with_a_bearer_key() {
        let gateway = Arc::new(Gateway::default());
        gateway.openai.on(Method::Get, "/v1/models", ok(OPENAI_MODELS, &[]));
        gateway.anthropic.on(Method::Get, "/v1/models", status(404));

        let test = block_on(probe(&gateway, "https://api.openai.com", Some(&key())));

        assert_eq!(
            test.openai,
            FormTest::Speaks {
                models: vec!["gpt-5".into(), "openai/gpt-5-mini".into()]
            }
        );
        assert_eq!(test.anthropic, FormTest::NotFound);
        assert_eq!(test.forms(), [ApiForm::OpenAi]);
        assert_eq!(gateway.urls.lock().unwrap()[0], "https://api.openai.com");
        let authorizations = gateway.authorizations.lock().unwrap().clone();
        assert!(authorizations.contains(&Some(Authorization::Bearer(KEY.into()))));
        assert!(authorizations.contains(&Some(Authorization::Header {
            name: "x-api-key".into(),
            value: KEY.into()
        })));
        let sent = gateway.openai.sent();
        assert_eq!(sent[0].path, "/v1/models");
        assert!(sent[0].headers.is_empty(), "{:?}", sent[0]);
    }

    #[test]
    fn anthropics_form_follows_every_page() {
        let gateway = Arc::new(Gateway::default());
        gateway.openai.on(Method::Get, "/v1/models", status(401));
        gateway
            .anthropic
            .on(
                Method::Get,
                "/v1/models",
                ok(
                    r#"{"data":[{"id":"claude-opus-5-5","type":"model"},{"id":"claude-sonnet-5-5","type":"model"}],"first_id":"claude-opus-5-5","has_more":true,"last_id":"claude-sonnet-5-5"}"#,
                    &[],
                ),
            )
            .on(
                Method::Get,
                "/v1/models",
                ok(
                    r#"{"data":[{"id":"claude-haiku-5-5","type":"model"}],"first_id":"claude-haiku-5-5","has_more":false,"last_id":"claude-haiku-5-5"}"#,
                    &[],
                ),
            );

        let test = block_on(probe(&gateway, "https://api.anthropic.com", Some(&key())));

        assert_eq!(
            test.anthropic,
            FormTest::Speaks {
                models: vec![
                    "claude-opus-5-5".into(),
                    "claude-sonnet-5-5".into(),
                    "claude-haiku-5-5".into()
                ]
            }
        );
        assert!(matches!(test.openai, FormTest::KeyRefused { .. }), "{:?}", test.openai);
        assert_eq!(test.forms(), [ApiForm::Anthropic]);
        let sent = gateway.anthropic.sent();
        assert_eq!(sent.len(), 2);
        for request in &sent {
            assert_eq!(
                request.headers,
                [("anthropic-version".to_owned(), ANTHROPIC_VERSION.to_owned())]
            );
        }
        assert_eq!(sent[0].query, []);
        assert_eq!(sent[1].query, [("after_id".to_owned(), "claude-sonnet-5-5".to_owned())]);
    }

    #[test]
    fn a_gateway_speaking_both_forms_keeps_their_models_apart() {
        let gateway = Arc::new(Gateway::default());
        gateway.openai.on(Method::Get, "/v1/models", ok(OPENAI_MODELS, &[]));
        gateway.anthropic.on(
            Method::Get,
            "/v1/models",
            ok(
                r#"{"data":[{"id":"claude-sonnet-5-5"}],"first_id":"claude-sonnet-5-5","has_more":false,"last_id":"claude-sonnet-5-5"}"#,
                &[],
            ),
        );

        let test = block_on(probe(&gateway, "https://litellm.example.com", Some(&key())));

        assert_eq!(
            test.openai,
            FormTest::Speaks {
                models: vec!["gpt-5".into(), "openai/gpt-5-mini".into()]
            }
        );
        assert_eq!(
            test.anthropic,
            FormTest::Speaks {
                models: vec!["claude-sonnet-5-5".into()]
            }
        );
        assert_eq!(test.forms(), [ApiForm::OpenAi, ApiForm::Anthropic]);
    }

    #[test]
    fn a_refused_key_says_so_without_repeating_it() {
        let gateway = Arc::new(Gateway::default());
        let body = format!(r#"{{"error":{{"message":"Incorrect API key provided: {KEY}"}}}}"#);
        gateway.openai.on(
            Method::Get,
            "/v1/models",
            Response {
                status: 401,
                headers: Vec::new(),
                body: body.into_bytes(),
            },
        );
        gateway.anthropic.on(
            Method::Get,
            "/v1/models",
            Response {
                status: 403,
                headers: Vec::new(),
                body: br#"{"type":"error","error":{"type":"permission_error","message":"not allowed"}}"#.to_vec(),
            },
        );

        let test = block_on(probe(&gateway, "https://api.openai.com", Some(&key())));

        let FormTest::KeyRefused { message } = &test.openai else {
            panic!("{:?}", test.openai)
        };
        assert!(
            message.contains("Incorrect API key") && !message.contains(KEY),
            "{message}"
        );
        assert!(
            matches!(test.anthropic, FormTest::KeyRefused { .. }),
            "{:?}",
            test.anthropic
        );
        assert_eq!(test.forms(), []);
        assert!(!format!("{test:?}").contains(KEY));
    }

    #[test]
    fn a_long_key_echoed_whole_or_cut_is_never_repeated() {
        let key = ApiKey::new(format!("sk-ant-api03-{}", "Ab3dE6gH9jK2mN5pQ8sT1vW4yZ7".repeat(6)));
        assert!(key.expose().len() >= 164);
        let bodies = [
            format!(
                r#"{{"error":{{"message":"Incorrect API key provided: {}","type":"invalid_request_error"}}}}"#,
                key.expose()
            ),
            format!(
                r#"{{"type":"error","error":{{"type":"authentication_error","message":"invalid x-api-key {}"}}}}"#,
                key.expose()
            ),
            format!("<html>refused: {}</html>", key.expose()),
        ];
        for body in bodies {
            let gateway = Arc::new(Gateway::default());
            for replay in [&gateway.openai, &gateway.anthropic] {
                replay.on(
                    Method::Get,
                    "/v1/models",
                    Response {
                        status: 401,
                        headers: Vec::new(),
                        body: body.clone().into_bytes(),
                    },
                );
            }
            let test = block_on(probe(&gateway, "https://llm.example.com", Some(&key)));
            for found in [&test.openai, &test.anthropic] {
                let FormTest::KeyRefused { message } = found else {
                    panic!("{found:?}")
                };
                assert!(!message.contains(&key.expose()[..12]), "{message}");
            }
        }
    }

    #[test]
    fn an_answer_of_another_shape_is_not_the_form() {
        // Ollama answers OpenAI's listing whatever the headers: it does not speak Anthropic's.
        let gateway = Arc::new(Gateway::default());
        gateway.openai.on(Method::Get, "/v1/models", ok(OPENAI_MODELS, &[]));
        gateway.anthropic.on(Method::Get, "/v1/models", ok(OPENAI_MODELS, &[]));
        let test = block_on(probe(&gateway, "http://localhost:11434", None));
        assert!(test.openai.speaks());
        assert!(
            matches!(&test.anthropic, FormTest::Unexpected { message } if message.contains("Anthropic")),
            "{:?}",
            test.anthropic
        );
        assert_eq!(
            *gateway.authorizations.lock().unwrap(),
            [None, None],
            "no key, no header"
        );

        let html = Arc::new(Gateway::default());
        html.openai
            .on(Method::Get, "/v1/models", ok("<html>sign in</html>", &[]));
        html.anthropic.on(Method::Get, "/v1/models", status(500));
        let test = block_on(probe(&html, "https://llm.example.com", None));
        assert!(matches!(test.openai, FormTest::Unexpected { .. }), "{:?}", test.openai);
        assert!(
            matches!(&test.anthropic, FormTest::Unexpected { message } if message.contains("500")),
            "{:?}",
            test.anthropic
        );
    }

    #[test]
    fn a_listing_paging_without_end_is_stopped() {
        let gateway = Arc::new(Gateway::default());
        gateway.openai.on(Method::Get, "/v1/models", status(404));
        let same = r#"{"data":[{"id":"claude-x"}],"has_more":true,"last_id":"claude-x"}"#;
        gateway
            .anthropic
            .on(Method::Get, "/v1/models", ok(same, &[]))
            .on(Method::Get, "/v1/models", ok(same, &[]));
        let test = block_on(probe(&gateway, "https://llm.example.com", None));
        assert!(
            matches!(test.anthropic, FormTest::Unexpected { .. }),
            "{:?}",
            test.anthropic
        );
    }

    #[test]
    fn an_unreachable_provider_and_a_refused_url_are_told_apart() {
        let test = block_on(probe(&Down, "https://llm.example.com", Some(&key())));
        assert!(
            matches!(&test.openai, FormTest::Unreachable { message } if message.contains("connection refused")),
            "{:?}",
            test.openai
        );
        assert!(matches!(test.anthropic, FormTest::Unreachable { .. }));

        // The app's transport refuses before sending anything: no network here.
        let test = block_on(probe(&HttpConnect, "http://llm.example.com", Some(&key())));
        assert!(
            matches!(&test.openai, FormTest::NotTried { message } if message.contains("not HTTPS")),
            "{:?}",
            test.openai
        );
        assert!(matches!(test.anthropic, FormTest::NotTried { .. }));
    }

    #[test]
    fn what_is_recorded_changes_only_with_an_answer() {
        let test = ProviderTest {
            openai: FormTest::Unreachable { message: "down".into() },
            anthropic: FormTest::NotFound,
        };
        assert_eq!(test.recorded(&[ApiForm::OpenAi, ApiForm::Anthropic]), [ApiForm::OpenAi]);
        let test = ProviderTest {
            openai: FormTest::Speaks { models: Vec::new() },
            anthropic: FormTest::RateLimited,
        };
        assert_eq!(test.recorded(&[]), [ApiForm::OpenAi]);
    }
}
