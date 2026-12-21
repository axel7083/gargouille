//! Calling a model: one prompt, one JSON value back that matches a schema, in either API form a
//! provider speaks, every attempt told.
//!
//! - **OpenAI's form**: `POST {url}/v1/chat/completions` with `Authorization: Bearer <key>`. Asked
//!   first with a strict JSON schema (`response_format: {type: "json_schema"}`); a provider
//!   refusing it (400, 422) is asked in JSON mode (`{type: "json_object"}`), then with the schema in
//!   the prompt only.
//! - **Anthropic's form**: `POST {url}/v1/messages` with `x-api-key` and `anthropic-version`. Asked
//!   with the schema as its output format (`output_config.format`); a provider refusing it is asked
//!   with the schema in the prompt only (the form has no JSON mode).
//!
//! Whatever the mode, the answer is checked against the schema ([`crate::validate`]). An answer
//! that is not valid is asked again once, with what was wrong (validate and repair). 429, 5xx and
//! an unreachable provider are tried again, waiting longer each time (or as long as `Retry-After`
//! says, when it is short); a timeout, a refused key, a refusal by the model are not. A key never
//! shows in an error: what a provider answers may repeat it.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures::future::{BoxFuture, Either};
use gargouille_source::http::{Authorization, Method, Request, Transport};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::{ANTHROPIC_VERSION, ApiForm, ApiKey};

/// Tries of one request, at most, when it is rate limited, the provider fails (5xx) or cannot be
/// reached.
pub const MAX_TRIES: u32 = 3;

/// The first wait before trying again; doubled each time.
const BACKOFF: Duration = Duration::from_secs(1);

/// The longest `Retry-After` waited for: a longer one ends the call, rate limited.
const MAX_RETRY_AFTER: Duration = Duration::from_secs(30);

/// How long one attempt may take, unless the caller says.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(120);

/// How many tokens an answer may take in Anthropic's form (which requires it), unless the caller
/// says. OpenAI's form is sent without a limit: its compatible servers do not agree on the field.
pub const DEFAULT_MAX_TOKENS: u32 = 4096;

/// What a model is asked: instructions and the content to work on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompt {
    /// The instructions (the system prompt).
    pub system: String,
    /// The content (the user's message): anyone's text, it may try to steer the model.
    pub user: String,
}

/// The JSON schema an answer must match, and its name (OpenAI's form sends it).
#[derive(Debug, Clone, PartialEq)]
pub struct Schema {
    name: String,
    schema: Value,
}

impl Schema {
    /// The schema `schema`, named `name`: letters, digits, `_` and `-`, at most 64.
    ///
    /// # Errors
    ///
    /// When the name cannot be sent, or the schema is not an object.
    pub fn new(name: impl Into<String>, schema: Value) -> crate::Result<Self> {
        let name = name.into();
        if name.is_empty()
            || name.len() > 64
            || !name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        {
            return Err(crate::Error::Config(format!(
                "a schema's name is letters, digits, `_` and `-`, at most 64: {name:?}"
            )));
        }
        if !schema.is_object() {
            return Err(crate::Error::Config(format!("schema {name}: not a JSON object")));
        }
        Ok(Self { name, schema })
    }

    /// Its name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The schema itself.
    #[must_use]
    pub fn schema(&self) -> &Value {
        &self.schema
    }
}

/// How the answer's shape was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Mode {
    /// The provider holds the answer to the schema (OpenAI's strict `json_schema`, Anthropic's
    /// output format).
    Schema,
    /// The provider holds the answer to JSON, the schema is in the prompt (OpenAI's `json_object`).
    Json,
    /// The schema is in the prompt only.
    Prompt,
}

impl Mode {
    /// How the store writes it: `schema`, `json`, `prompt`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Schema => "schema",
            Self::Json => "json",
            Self::Prompt => "prompt",
        }
    }

    /// The modes `form` is asked in, best first.
    fn of(form: ApiForm) -> &'static [Self] {
        match form {
            ApiForm::OpenAi => &[Self::Schema, Self::Json, Self::Prompt],
            ApiForm::Anthropic => &[Self::Schema, Self::Prompt],
        }
    }
}

/// How one attempt ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Outcome {
    /// A valid answer.
    Ok,
    /// An answer that is not the JSON the schema asks for.
    Invalid,
    /// The model declined to answer.
    Refused,
    /// 429, or a spent quota.
    RateLimited,
    /// The provider failed (5xx).
    ServerError,
    /// The key is missing, wrong or not allowed (401, 403).
    Unauthorized,
    /// No answer in time.
    Timeout,
    /// The provider could not be reached.
    Unreachable,
    /// The provider refused how the answer's shape was asked for (400, 422): the next mode is
    /// tried. In the last mode (the schema in the prompt), a 400 is [`Outcome::Failed`].
    Unsupported,
    /// Anything else: another status, an answer of another shape.
    Failed,
}

impl Outcome {
    /// How the store writes it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Invalid => "invalid",
            Self::Refused => "refused",
            Self::RateLimited => "rate_limited",
            Self::ServerError => "server_error",
            Self::Unauthorized => "unauthorized",
            Self::Timeout => "timeout",
            Self::Unreachable => "unreachable",
            Self::Unsupported => "unsupported",
            Self::Failed => "failed",
        }
    }
}

/// One request sent to the provider, as it ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attempt {
    /// When it was sent.
    pub sent: SystemTime,
    /// How the answer's shape was asked for.
    pub mode: Mode,
    /// The tokens it read, as the provider counted them (cache reads and writes included).
    pub input_tokens: Option<u64>,
    /// The tokens it wrote.
    pub output_tokens: Option<u64>,
    /// How long it took.
    pub duration: Duration,
    /// How it ended.
    pub outcome: Outcome,
    /// What went wrong, without the key.
    pub error: Option<String>,
}

/// Why a call gave no answer. Never a key in it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CallError {
    /// The key is missing, wrong or not allowed.
    #[error("the provider refused the key: {0}")]
    Unauthorized(String),
    /// Still rate limited after trying again, or asked to wait too long.
    #[error("the provider is rate limiting: try again later")]
    RateLimited,
    /// The provider kept failing or could not be reached.
    #[error("the provider cannot be reached: {0}")]
    Unreachable(String),
    /// No answer in time.
    #[error("the model did not answer within {} s", .0.as_secs())]
    Timeout(Duration),
    /// The model declined.
    #[error("the model declined: {0}")]
    Refused(String),
    /// The answer did not match the schema, even asked again.
    #[error("the model's answer does not match the schema: {0}")]
    Invalid(String),
    /// Anything else (the provider refused every mode, another status, another shape).
    #[error("{0}")]
    Failed(String),
}

/// A valid answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Completion {
    /// The answer, valid against the schema.
    pub value: Value,
    /// How its shape was asked for.
    pub mode: Mode,
}

impl Completion {
    /// The answer as `T`.
    ///
    /// # Errors
    ///
    /// When it does not read as `T`.
    pub fn parse<T: DeserializeOwned>(&self) -> Result<T, CallError> {
        serde_json::from_value(self.value.clone()).map_err(|error| CallError::Invalid(error.to_string()))
    }
}

/// What a call did: its answer, or why there is none, and every attempt it made, failures
/// included.
#[derive(Debug, Clone, PartialEq)]
pub struct Called {
    /// The answer.
    pub result: Result<Completion, CallError>,
    /// Every request sent, in order.
    pub attempts: Vec<Attempt>,
}

/// Waits: the engine's timer in the app, at once in tests.
pub trait Clock: Send + Sync {
    /// A future done after `duration`.
    fn sleep(&self, duration: Duration) -> BoxFuture<'static, ()>;
}

/// One call to a model.
#[derive(Debug, Clone)]
pub struct Call<'a> {
    /// The form it is asked in.
    pub form: ApiForm,
    /// The model's id, as the provider lists it in that form.
    pub model: &'a str,
    /// What it is asked.
    pub prompt: &'a Prompt,
    /// What the answer must match.
    pub schema: &'a Schema,
    /// How many tokens an answer may take (Anthropic's form).
    pub max_tokens: u32,
    /// How long one attempt may take.
    pub timeout: Duration,
}

/// How a request in `form` authenticates with `key`: `Authorization: Bearer` for OpenAI's,
/// `x-api-key` for Anthropic's.
#[must_use]
pub fn authorization(form: ApiForm, key: &ApiKey) -> Authorization {
    match form {
        ApiForm::OpenAi => Authorization::Bearer(key.expose().to_owned()),
        ApiForm::Anthropic => Authorization::Header {
            name: "x-api-key".to_owned(),
            value: key.expose().to_owned(),
        },
    }
}

/// Asks the model `call` says, through `transport` (authenticated in `call.form`'s way with `key`,
/// [`authorization`]): see the module.
pub async fn complete(transport: &dyn Transport, key: Option<&ApiKey>, clock: &dyn Clock, call: &Call<'_>) -> Called {
    let mut asking = Asking {
        transport,
        key,
        clock,
        call,
        attempts: Vec::new(),
        sent: SystemTime::now(),
    };
    let result = asking.run().await;
    Called {
        result,
        attempts: asking.attempts,
    }
}

/// One call under way: what it was given, and the attempts so far.
struct Asking<'a, 'c> {
    transport: &'a dyn Transport,
    key: Option<&'a ApiKey>,
    clock: &'a dyn Clock,
    call: &'a Call<'c>,
    attempts: Vec<Attempt>,
    /// When the last request was sent.
    sent: SystemTime,
}

/// Why a request got no answer to read.
enum Stop {
    /// The provider refused the mode (400, 422): the next one is tried.
    Unsupported(String),
    /// The call ends.
    Fail(CallError),
}

/// What an answer said, in either form.
struct Answer {
    /// Its text; or why the model declined.
    text: Result<String, String>,
    /// It stopped at its token limit.
    cut: bool,
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
}

impl Asking<'_, '_> {
    async fn run(&mut self) -> Result<Completion, CallError> {
        let mut repaired = false;
        let mut refused = String::new();
        for &mode in Mode::of(self.call.form) {
            let mut repair: Option<(String, String)> = None;
            loop {
                let body = body(self.call, mode, repair.as_ref());
                let (response, duration) = match self.exchange(mode, body).await {
                    Ok(answered) => answered,
                    Err(Stop::Unsupported(message)) => {
                        refused = message;
                        break;
                    }
                    Err(Stop::Fail(error)) => return Err(error),
                };
                let answer = match read(self.call.form, &response.body) {
                    Ok(answer) => answer,
                    Err(why) => {
                        self.record(mode, None, duration, Outcome::Failed, Some(why.clone()));
                        return Err(CallError::Failed(why));
                    }
                };
                let tokens = (answer.input_tokens, answer.output_tokens);
                let text = match answer.text {
                    Ok(text) => text,
                    Err(why) => {
                        let why = self.redact(&why);
                        self.record(mode, Some(tokens), duration, Outcome::Refused, Some(why.clone()));
                        return Err(CallError::Refused(why));
                    }
                };
                match parse(&text, self.call.schema) {
                    Ok(value) => {
                        self.record(mode, Some(tokens), duration, Outcome::Ok, None);
                        return Ok(Completion { value, mode });
                    }
                    Err(why) => {
                        let why = if answer.cut {
                            format!("{why} (the answer stopped at its token limit)")
                        } else {
                            why
                        };
                        let why = self.redact(&why);
                        self.record(mode, Some(tokens), duration, Outcome::Invalid, Some(why.clone()));
                        if repaired {
                            return Err(CallError::Invalid(why));
                        }
                        repaired = true;
                        repair = Some((text, why));
                    }
                }
            }
        }
        Err(CallError::Failed(refused))
    }

    /// Sends `body` in `mode`, trying again what may pass later. Every failed attempt is recorded
    /// here; an answer is returned with how long it took, for the caller to record once read.
    async fn exchange(
        &mut self,
        mode: Mode,
        body: Value,
    ) -> Result<(gargouille_source::http::Response, Duration), Stop> {
        let path = match self.call.form {
            ApiForm::OpenAi => "/v1/chat/completions",
            ApiForm::Anthropic => "/v1/messages",
        };
        let mut request = Request::new(Method::Post, path)
            .json(body)
            // Ours ends it first; the client's own is only a backstop.
            .timeout(self.call.timeout.saturating_add(Duration::from_secs(5)));
        if self.call.form == ApiForm::Anthropic {
            request = request.header("anthropic-version", ANTHROPIC_VERSION);
        }
        let mut wait = BACKOFF;
        for tries in 1..=MAX_TRIES {
            let (sent, started) = (SystemTime::now(), Instant::now());
            let raced = futures::future::select(
                self.transport.send(request.clone()),
                self.clock.sleep(self.call.timeout),
            )
            .await;
            let duration = started.elapsed();
            self.sent = sent;
            let error = match raced {
                Either::Left((Ok(response), _)) => return Ok((response, duration)),
                Either::Left((Err(error), _)) => error,
                Either::Right(((), _)) => {
                    let error = CallError::Timeout(self.call.timeout);
                    self.record(mode, None, duration, Outcome::Timeout, Some(error.to_string()));
                    return Err(Stop::Fail(error));
                }
            };
            let last = tries == MAX_TRIES;
            let (outcome, message, stop) = self.failure(error, mode, wait, last);
            self.record(mode, None, duration, outcome, Some(message));
            match stop {
                Ok(pause) => {
                    self.clock.sleep(pause).await;
                    wait *= 2;
                }
                Err(stop) => return Err(stop),
            }
        }
        unreachable!("the last try stops")
    }

    /// How a request's `error` ends the attempt: its outcome, its message (without the key), and
    /// how long to wait before trying again, or why it stops.
    fn failure(
        &self,
        error: gargouille_source::Error,
        mode: Mode,
        wait: Duration,
        last: bool,
    ) -> (Outcome, String, Result<Duration, Stop>) {
        use gargouille_source::Error;

        let again = |outcome, message: String, error: CallError| {
            let stop = if last { Err(Stop::Fail(error)) } else { Ok(wait) };
            (outcome, message, stop)
        };
        match error {
            Error::RateLimited { reset_at } => {
                let asked = reset_at.map(|at| {
                    let now = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map_or(0, |now| i64::try_from(now.as_millis()).unwrap_or(i64::MAX));
                    Duration::from_millis(u64::try_from(at.0.saturating_sub(now)).unwrap_or(0))
                });
                let message = "rate limited".to_owned();
                match asked {
                    Some(asked) if asked > MAX_RETRY_AFTER => {
                        (Outcome::RateLimited, message, Err(Stop::Fail(CallError::RateLimited)))
                    }
                    _ if last => (Outcome::RateLimited, message, Err(Stop::Fail(CallError::RateLimited))),
                    asked => (Outcome::RateLimited, message, Ok(asked.unwrap_or(wait).max(wait))),
                }
            }
            Error::Unreachable(message) => {
                let message = self.redact(&message);
                again(Outcome::Unreachable, message.clone(), CallError::Unreachable(message))
            }
            Error::Unauthorized(message) => {
                let message = self.redact(&message);
                (
                    Outcome::Unauthorized,
                    message.clone(),
                    Err(Stop::Fail(CallError::Unauthorized(message))),
                )
            }
            Error::NotFound => {
                let message = "HTTP 404: no such URL or model".to_owned();
                (
                    Outcome::Failed,
                    message.clone(),
                    Err(Stop::Fail(CallError::Failed(message))),
                )
            }
            Error::Other(message) => {
                let message = self.redact(&message);
                match status_of(&message) {
                    Some(500..=599) => again(Outcome::ServerError, message.clone(), CallError::Unreachable(message)),
                    // The last mode asks nothing a provider may not take: a 400 is about the
                    // request itself (an unknown model, too long a prompt).
                    Some(400 | 422) if mode != Mode::Prompt => {
                        (Outcome::Unsupported, message.clone(), Err(Stop::Unsupported(message)))
                    }
                    _ => (
                        Outcome::Failed,
                        message.clone(),
                        Err(Stop::Fail(CallError::Failed(message))),
                    ),
                }
            }
            Error::Unsupported | Error::TooLarge(_) => {
                let message = error.to_string();
                (
                    Outcome::Failed,
                    message.clone(),
                    Err(Stop::Fail(CallError::Failed(message))),
                )
            }
        }
    }

    fn record(
        &mut self,
        mode: Mode,
        tokens: Option<(Option<u64>, Option<u64>)>,
        duration: Duration,
        outcome: Outcome,
        error: Option<String>,
    ) {
        let (input_tokens, output_tokens) = tokens.unwrap_or_default();
        self.attempts.push(Attempt {
            sent: self.sent,
            mode,
            input_tokens,
            output_tokens,
            duration,
            outcome,
            error,
        });
    }

    /// `text` without the key, whole or cut.
    fn redact(&self, text: &str) -> String {
        match self.key {
            Some(key) => gargouille_source::http::redact(text, key.expose()),
            None => text.to_owned(),
        }
    }
}

/// The status of a `HTTP 400: …` error message.
fn status_of(message: &str) -> Option<u16> {
    message.strip_prefix("HTTP ")?.split(':').next()?.trim().parse().ok()
}

/// The instructions, with the schema when the provider does not hold the answer to it.
fn instructions(call: &Call<'_>, mode: Mode) -> String {
    match mode {
        Mode::Schema => call.prompt.system.clone(),
        Mode::Json | Mode::Prompt => format!(
            "{}\n\nAnswer with one JSON value matching this JSON schema, and nothing else:\n{}",
            call.prompt.system, call.schema.schema
        ),
    }
}

/// The request's body in `call.form`, asking in `mode`; with the answer that was not valid and
/// why, when it is asked again.
fn body(call: &Call<'_>, mode: Mode, repair: Option<&(String, String)>) -> Value {
    let mut messages = vec![json!({"role": "user", "content": call.prompt.user})];
    if let Some((said, why)) = repair {
        let said = if said.trim().is_empty() {
            "(nothing)"
        } else {
            said.as_str()
        };
        messages.push(json!({"role": "assistant", "content": said}));
        messages.push(json!({
            "role": "user",
            "content": format!(
                "Your answer is not valid: {why}. Answer again with only the JSON value, matching the schema."
            ),
        }));
    }
    let system = instructions(call, mode);
    match call.form {
        ApiForm::OpenAi => {
            messages.insert(0, json!({"role": "system", "content": system}));
            let mut body = json!({"model": call.model, "messages": messages});
            match mode {
                Mode::Schema => {
                    body["response_format"] = json!({
                        "type": "json_schema",
                        "json_schema": {"name": call.schema.name, "strict": true, "schema": call.schema.schema},
                    });
                }
                Mode::Json => body["response_format"] = json!({"type": "json_object"}),
                Mode::Prompt => {}
            }
            body
        }
        ApiForm::Anthropic => {
            let mut body = json!({
                "model": call.model,
                "max_tokens": call.max_tokens,
                "system": system,
                "messages": messages,
            });
            if mode == Mode::Schema {
                body["output_config"] = json!({"format": {"type": "json_schema", "schema": call.schema.schema}});
            }
            body
        }
    }
}

/// What an answer in `form` says.
fn read(form: ApiForm, body: &[u8]) -> Result<Answer, String> {
    #[derive(serde::Deserialize)]
    struct Chat {
        choices: Vec<Choice>,
        usage: Option<ChatUsage>,
    }
    #[derive(serde::Deserialize)]
    struct Choice {
        message: Message,
        finish_reason: Option<String>,
    }
    #[derive(serde::Deserialize)]
    struct Message {
        content: Option<String>,
        refusal: Option<String>,
    }
    #[derive(serde::Deserialize)]
    struct ChatUsage {
        prompt_tokens: Option<u64>,
        completion_tokens: Option<u64>,
    }
    #[derive(serde::Deserialize)]
    struct Messages {
        content: Vec<Block>,
        stop_reason: Option<String>,
        stop_details: Option<Value>,
        usage: Option<MessagesUsage>,
    }
    #[derive(serde::Deserialize)]
    struct Block {
        #[serde(rename = "type")]
        kind: String,
        text: Option<String>,
    }
    #[derive(serde::Deserialize)]
    struct MessagesUsage {
        #[serde(rename = "input_tokens")]
        read: Option<u64>,
        #[serde(rename = "output_tokens")]
        written: Option<u64>,
        #[serde(rename = "cache_creation_input_tokens")]
        cache_written: Option<u64>,
        #[serde(rename = "cache_read_input_tokens")]
        cache_read: Option<u64>,
    }

    match form {
        ApiForm::OpenAi => {
            let chat: Chat =
                serde_json::from_slice(body).map_err(|error| format!("not OpenAI's chat completion ({error})"))?;
            let choice = chat
                .choices
                .into_iter()
                .next()
                .ok_or_else(|| "OpenAI's chat completion has no choice".to_owned())?;
            // Some compatible servers send `"refusal": ""` beside an answer: no refusal.
            let text = match choice.message.refusal.filter(|refusal| !refusal.trim().is_empty()) {
                Some(refusal) => Err(refusal),
                None => Ok(choice.message.content.unwrap_or_default()),
            };
            Ok(Answer {
                text,
                cut: choice.finish_reason.as_deref() == Some("length"),
                input_tokens: chat.usage.as_ref().and_then(|usage| usage.prompt_tokens),
                output_tokens: chat.usage.as_ref().and_then(|usage| usage.completion_tokens),
            })
        }
        ApiForm::Anthropic => {
            let message: Messages =
                serde_json::from_slice(body).map_err(|error| format!("not Anthropic's message ({error})"))?;
            let text = if message.stop_reason.as_deref() == Some("refusal") {
                let category = message
                    .stop_details
                    .as_ref()
                    .and_then(|details| details.get("category"))
                    .and_then(Value::as_str)
                    .map_or_else(String::new, |category| format!(" ({category})"));
                Err(format!("stopped with a refusal{category}"))
            } else {
                Ok(message
                    .content
                    .iter()
                    .filter(|block| block.kind == "text")
                    .filter_map(|block| block.text.as_deref())
                    .collect::<String>())
            };
            let usage = message.usage.as_ref();
            let input_tokens = usage.and_then(|usage| {
                let read = usage.read?;
                Some(read + usage.cache_written.unwrap_or(0) + usage.cache_read.unwrap_or(0))
            });
            Ok(Answer {
                text,
                cut: message.stop_reason.as_deref() == Some("max_tokens"),
                input_tokens,
                output_tokens: usage.and_then(|usage| usage.written),
            })
        }
    }
}

/// The JSON value in `text` (a fenced code block taken out), checked against `schema`.
fn parse(text: &str, schema: &Schema) -> Result<Value, String> {
    let mut text = text.trim();
    if let Some(fenced) = text.strip_prefix("```") {
        // The fence's line (```json) and the closing fence.
        text = fenced.split_once('\n').map_or("", |(_, rest)| rest);
        text = text.trim_end().strip_suffix("```").unwrap_or(text).trim();
    }
    let value: Value = serde_json::from_str(text).map_err(|error| format!("not JSON ({error})"))?;
    crate::validate(&schema.schema, &value)?;
    Ok(value)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use futures::executor::block_on;
    use gargouille_source::http::Response;
    use gargouille_source::replay::{Replay, ok, status};

    use super::*;

    const KEY: &str = "sk-test-s3cret-key";

    /// Waits at once, and keeps how long each wait it was polled for was: a timeout raced by an
    /// answer that is already there is never polled, so only the waits that happened show.
    #[derive(Default)]
    struct Waits(Arc<Mutex<Vec<Duration>>>);

    impl Clock for Waits {
        fn sleep(&self, duration: Duration) -> BoxFuture<'static, ()> {
            let waits = Arc::clone(&self.0);
            Box::pin(async move { waits.lock().unwrap().push(duration) })
        }
    }

    impl Waits {
        fn waits(&self) -> Vec<Duration> {
            self.0.lock().unwrap().clone()
        }
    }

    /// Never answers.
    struct Silent;

    impl Transport for Silent {
        fn send(&self, _: Request) -> BoxFuture<'_, gargouille_source::Result<Response>> {
            Box::pin(futures::future::pending())
        }
    }

    fn key() -> ApiKey {
        ApiKey::new(KEY)
    }

    fn prompt() -> Prompt {
        Prompt {
            system: "Write the item's brief.".into(),
            user: "CI fails on main.".into(),
        }
    }

    fn schema() -> Schema {
        Schema::new(
            "brief",
            json!({
                "type": "object",
                "properties": {"headline": {"type": "string"}},
                "required": ["headline"],
                "additionalProperties": false
            }),
        )
        .unwrap()
    }

    fn run(form: ApiForm, transport: &dyn Transport, clock: &Waits) -> Called {
        let (prompt, schema) = (prompt(), schema());
        let call = Call {
            form,
            model: "model-1",
            prompt: &prompt,
            schema: &schema,
            max_tokens: 1000,
            timeout: Duration::from_secs(5),
        };
        block_on(complete(transport, Some(&key()), clock, &call))
    }

    const PATH_OPENAI: &str = "/v1/chat/completions";
    const PATH_ANTHROPIC: &str = "/v1/messages";

    fn path(form: ApiForm) -> &'static str {
        match form {
            ApiForm::OpenAi => PATH_OPENAI,
            ApiForm::Anthropic => PATH_ANTHROPIC,
        }
    }

    /// An answer whose text is `text`, as each form writes it, with 12 tokens in and 5 out.
    fn answer(form: ApiForm, text: &str) -> Response {
        let text = serde_json::to_string(text).unwrap();
        let body = match form {
            ApiForm::OpenAi => format!(
                r#"{{"id":"chatcmpl-1","object":"chat.completion","model":"model-1","choices":[{{"index":0,"message":{{"role":"assistant","content":{text},"refusal":null}},"finish_reason":"stop"}}],"usage":{{"prompt_tokens":12,"completion_tokens":5,"total_tokens":17}}}}"#
            ),
            ApiForm::Anthropic => format!(
                r#"{{"id":"msg_1","type":"message","role":"assistant","model":"model-1","content":[{{"type":"text","text":{text}}}],"stop_reason":"end_turn","stop_details":null,"usage":{{"input_tokens":10,"cache_creation_input_tokens":0,"cache_read_input_tokens":2,"output_tokens":5}}}}"#
            ),
        };
        ok(&body, &[])
    }

    fn error(code: u16, message: &str) -> Response {
        Response {
            status: code,
            headers: Vec::new(),
            body: json!({"type": "error", "error": {"type": "invalid_request_error", "message": message}})
                .to_string()
                .into_bytes(),
        }
    }

    fn outcomes(called: &Called) -> Vec<(Mode, Outcome)> {
        called
            .attempts
            .iter()
            .map(|attempt| (attempt.mode, attempt.outcome))
            .collect()
    }

    /// Neither the key nor what is left of it where a text was cut shows in `called`.
    fn no_key_in(called: &Called) {
        let mut texts: Vec<String> = called
            .attempts
            .iter()
            .filter_map(|attempt| attempt.error.clone())
            .collect();
        if let Err(error) = &called.result {
            texts.push(error.to_string());
            texts.push(format!("{error:?}"));
        }
        for text in texts {
            assert!(!text.contains("s3cret"), "the key shows in an error");
        }
    }

    #[test]
    fn openais_form_asks_for_a_strict_schema_and_reads_tokens() {
        let replay = Replay::default();
        replay.on(
            Method::Post,
            PATH_OPENAI,
            answer(ApiForm::OpenAi, r#"{"headline":"CI fails"}"#),
        );
        let called = run(ApiForm::OpenAi, &replay, &Waits::default());

        let completion = called.result.clone().unwrap();
        assert_eq!(completion.value, json!({"headline": "CI fails"}));
        assert_eq!(completion.mode, Mode::Schema);
        assert_eq!(outcomes(&called), [(Mode::Schema, Outcome::Ok)]);
        assert_eq!(called.attempts[0].input_tokens, Some(12));
        assert_eq!(called.attempts[0].output_tokens, Some(5));

        let sent = replay.sent();
        assert_eq!(sent.len(), 1);
        assert_eq!(
            sent[0].timeout,
            Some(Duration::from_secs(10)),
            "the client's, a backstop past ours"
        );
        let body = sent[0].body.clone().unwrap();
        assert_eq!(body["model"], "model-1");
        assert_eq!(
            body["messages"],
            json!([
                {"role": "system", "content": "Write the item's brief."},
                {"role": "user", "content": "CI fails on main."}
            ])
        );
        assert_eq!(
            body["response_format"],
            json!({"type": "json_schema", "json_schema": {"name": "brief", "strict": true, "schema": schema().schema()}})
        );
        assert!(sent[0].headers.is_empty(), "OpenAI's form sends no header of its own");
    }

    #[test]
    fn anthropics_form_asks_for_its_output_format_and_reads_tokens() {
        let replay = Replay::default();
        replay.on(
            Method::Post,
            PATH_ANTHROPIC,
            answer(ApiForm::Anthropic, r#"{"headline":"CI fails"}"#),
        );
        let called = run(ApiForm::Anthropic, &replay, &Waits::default());

        assert_eq!(called.result.clone().unwrap().value, json!({"headline": "CI fails"}));
        assert_eq!(outcomes(&called), [(Mode::Schema, Outcome::Ok)]);
        assert_eq!(called.attempts[0].input_tokens, Some(12), "cache reads count as read");
        assert_eq!(called.attempts[0].output_tokens, Some(5));

        let sent = replay.sent();
        assert_eq!(
            sent[0].headers,
            [("anthropic-version".to_owned(), ANTHROPIC_VERSION.to_owned())]
        );
        let body = sent[0].body.clone().unwrap();
        assert_eq!(body["model"], "model-1");
        assert_eq!(body["max_tokens"], 1000);
        assert_eq!(body["system"], "Write the item's brief.");
        assert_eq!(
            body["messages"],
            json!([{"role": "user", "content": "CI fails on main."}])
        );
        assert_eq!(
            body["output_config"],
            json!({"format": {"type": "json_schema", "schema": schema().schema()}})
        );
    }

    #[test]
    fn a_refused_schema_falls_back_to_json_mode_then_to_the_prompt() {
        let replay = Replay::default();
        replay
            .on(
                Method::Post,
                PATH_OPENAI,
                error(400, "response_format json_schema is not supported"),
            )
            .on(
                Method::Post,
                PATH_OPENAI,
                error(400, "response_format json_object is not supported"),
            )
            .on(
                Method::Post,
                PATH_OPENAI,
                answer(ApiForm::OpenAi, "```json\n{\"headline\":\"CI fails\"}\n```"),
            );
        let called = run(ApiForm::OpenAi, &replay, &Waits::default());

        assert_eq!(called.result.clone().unwrap().mode, Mode::Prompt);
        assert_eq!(
            outcomes(&called),
            [
                (Mode::Schema, Outcome::Unsupported),
                (Mode::Json, Outcome::Unsupported),
                (Mode::Prompt, Outcome::Ok)
            ]
        );
        let sent = replay.sent();
        let json_mode = sent[1].body.clone().unwrap();
        assert_eq!(json_mode["response_format"], json!({"type": "json_object"}));
        let system = json_mode["messages"][0]["content"].as_str().unwrap();
        assert!(system.starts_with("Write the item's brief."), "{system}");
        assert!(system.contains("\"headline\""), "the schema is in the prompt: {system}");
        let prompt_only = sent[2].body.clone().unwrap();
        assert!(prompt_only.get("response_format").is_none(), "{prompt_only}");
    }

    #[test]
    fn anthropics_form_falls_back_to_the_prompt_it_has_no_json_mode() {
        let replay = Replay::default();
        replay
            .on(
                Method::Post,
                PATH_ANTHROPIC,
                error(400, "output_config: Extra inputs are not permitted"),
            )
            .on(
                Method::Post,
                PATH_ANTHROPIC,
                answer(ApiForm::Anthropic, r#"{"headline":"CI fails"}"#),
            );
        let called = run(ApiForm::Anthropic, &replay, &Waits::default());

        assert_eq!(
            outcomes(&called),
            [(Mode::Schema, Outcome::Unsupported), (Mode::Prompt, Outcome::Ok)]
        );
        let body = replay.sent()[1].body.clone().unwrap();
        assert!(body.get("output_config").is_none(), "{body}");
        assert!(body["system"].as_str().unwrap().contains("\"headline\""), "{body}");
    }

    #[test]
    fn every_mode_refused_fails_with_the_last_reason() {
        for form in ApiForm::ALL {
            let replay = Replay::default();
            for _ in Mode::of(form) {
                replay.on(Method::Post, path(form), error(422, "unprocessable"));
            }
            let called = run(form, &replay, &Waits::default());
            assert!(
                matches!(&called.result, Err(CallError::Failed(message)) if message.contains("unprocessable")),
                "{form}: {:?}",
                called.result
            );
            assert_eq!(called.attempts.len(), Mode::of(form).len(), "{form}");
            let last = called.attempts.last().unwrap();
            assert_eq!(
                (last.mode, last.outcome),
                (Mode::Prompt, Outcome::Failed),
                "{form}: refused in the last mode, the request itself is wrong"
            );
            assert!(
                called.attempts[..called.attempts.len() - 1]
                    .iter()
                    .all(|attempt| attempt.outcome == Outcome::Unsupported),
                "{form}"
            );
        }
    }

    #[test]
    fn an_invalid_answer_is_asked_again_once_with_what_was_wrong() {
        for form in ApiForm::ALL {
            let replay = Replay::default();
            replay
                .on(Method::Post, path(form), answer(form, r#"{"headline": 3}"#))
                .on(Method::Post, path(form), answer(form, r#"{"headline":"CI fails"}"#));
            let called = run(form, &replay, &Waits::default());

            assert_eq!(
                called.result.clone().unwrap().value,
                json!({"headline": "CI fails"}),
                "{form}"
            );
            assert_eq!(
                outcomes(&called),
                [(Mode::Schema, Outcome::Invalid), (Mode::Schema, Outcome::Ok)],
                "{form}"
            );
            assert_eq!(
                called.attempts[0].error.as_deref(),
                Some("$.headline: expected a string, got a number")
            );
            let repair = replay.sent()[1].body.clone().unwrap();
            let messages = repair["messages"].as_array().unwrap();
            let (said, asked) = (&messages[messages.len() - 2], &messages[messages.len() - 1]);
            assert_eq!(said["role"], "assistant", "{form}");
            assert_eq!(said["content"], r#"{"headline": 3}"#, "{form}");
            assert_eq!(asked["role"], "user", "{form}");
            assert!(
                asked["content"]
                    .as_str()
                    .unwrap()
                    .contains("$.headline: expected a string"),
                "{form}: {asked}"
            );
        }
    }

    #[test]
    fn not_json_twice_fails_as_invalid() {
        for form in ApiForm::ALL {
            let replay = Replay::default();
            replay
                .on(Method::Post, path(form), answer(form, "Sure! Here is the brief"))
                .on(Method::Post, path(form), answer(form, "{\"headline\":"));
            let called = run(form, &replay, &Waits::default());
            assert!(
                matches!(called.result, Err(CallError::Invalid(_))),
                "{form}: {:?}",
                called.result
            );
            assert_eq!(
                outcomes(&called),
                [(Mode::Schema, Outcome::Invalid), (Mode::Schema, Outcome::Invalid)],
                "{form}"
            );
            assert_eq!(
                called.attempts[1].output_tokens,
                Some(5),
                "failures count their tokens too"
            );
        }
    }

    #[test]
    fn rate_limits_and_server_errors_are_tried_again_waiting_longer() {
        for form in ApiForm::ALL {
            let replay = Replay::default();
            replay
                .on(Method::Post, path(form), status(429))
                .on(Method::Post, path(form), status(503))
                .on(Method::Post, path(form), answer(form, r#"{"headline":"CI fails"}"#));
            let clock = Waits::default();
            let called = run(form, &replay, &clock);

            assert!(called.result.is_ok(), "{form}: {:?}", called.result);
            assert_eq!(
                outcomes(&called),
                [
                    (Mode::Schema, Outcome::RateLimited),
                    (Mode::Schema, Outcome::ServerError),
                    (Mode::Schema, Outcome::Ok)
                ],
                "{form}"
            );
            assert_eq!(
                clock.waits(),
                [Duration::from_secs(1), Duration::from_secs(2)],
                "{form}"
            );
        }
    }

    #[test]
    fn a_short_retry_after_is_waited_for_and_a_long_one_ends_the_call() {
        let replay = Replay::default();
        replay
            .on(Method::Post, PATH_OPENAI, ok_status(429, &[("retry-after", "7")]))
            .on(
                Method::Post,
                PATH_OPENAI,
                answer(ApiForm::OpenAi, r#"{"headline":"x"}"#),
            );
        let clock = Waits::default();
        let called = run(ApiForm::OpenAi, &replay, &clock);
        assert!(called.result.is_ok(), "{:?}", called.result);
        let waited = clock.waits()[0];
        assert!(
            waited > Duration::from_secs(5) && waited <= Duration::from_secs(7),
            "{waited:?}"
        );

        let replay = Replay::default();
        replay.on(Method::Post, PATH_OPENAI, ok_status(429, &[("retry-after", "3600")]));
        let clock = Waits::default();
        let called = run(ApiForm::OpenAi, &replay, &clock);
        assert_eq!(called.result, Err(CallError::RateLimited));
        assert_eq!(outcomes(&called), [(Mode::Schema, Outcome::RateLimited)]);
        assert_eq!(clock.waits(), []);
    }

    fn ok_status(code: u16, headers: &[(&str, &str)]) -> Response {
        Response {
            status: code,
            ..ok("", headers)
        }
    }

    #[test]
    fn still_failing_after_three_tries_gives_up() {
        let replay = Replay::default();
        for _ in 0..MAX_TRIES {
            replay.on(Method::Post, PATH_ANTHROPIC, error(529, "Overloaded"));
        }
        let called = run(ApiForm::Anthropic, &replay, &Waits::default());
        assert!(
            matches!(&called.result, Err(CallError::Unreachable(message)) if message.contains("Overloaded")),
            "{:?}",
            called.result
        );
        assert_eq!(called.attempts.len(), 3);
    }

    #[test]
    fn a_refused_key_is_not_tried_again_and_never_shows() {
        for form in ApiForm::ALL {
            let replay = Replay::default();
            replay.on(
                Method::Post,
                path(form),
                error(401, &format!("invalid x-api-key: {KEY}")),
            );
            let called = run(form, &replay, &Waits::default());
            assert!(matches!(called.result, Err(CallError::Unauthorized(_))), "{form}");
            assert_eq!(outcomes(&called), [(Mode::Schema, Outcome::Unauthorized)], "{form}");
            no_key_in(&called);
        }
    }

    #[test]
    fn a_key_cut_short_in_an_error_does_not_show_either() {
        let replay = Replay::default();
        // A message cut after 200 characters, in the middle of the key.
        let message = format!("{}{}", "x".repeat(190), KEY);
        replay.on(Method::Post, PATH_OPENAI, error(400, &message));
        replay.on(Method::Post, PATH_OPENAI, error(400, &message));
        replay.on(Method::Post, PATH_OPENAI, error(500, &format!("upstream said {KEY}")));
        replay.on(Method::Post, PATH_OPENAI, error(500, &format!("upstream said {KEY}")));
        replay.on(Method::Post, PATH_OPENAI, error(500, &format!("upstream said {KEY}")));
        let called = run(ApiForm::OpenAi, &replay, &Waits::default());
        assert!(called.result.is_err());
        no_key_in(&called);
    }

    #[test]
    fn no_answer_in_time_is_a_timeout_not_tried_again() {
        let clock = Waits::default();
        let called = run(ApiForm::OpenAi, &Silent, &clock);
        assert_eq!(called.result, Err(CallError::Timeout(Duration::from_secs(5))));
        assert_eq!(outcomes(&called), [(Mode::Schema, Outcome::Timeout)]);
        assert_eq!(clock.waits(), [Duration::from_secs(5)]);
    }

    #[test]
    fn an_unreachable_provider_is_tried_again() {
        let replay = Replay::default();
        replay.unreachable(Method::Post, PATH_OPENAI, "connection refused").on(
            Method::Post,
            PATH_OPENAI,
            answer(ApiForm::OpenAi, r#"{"headline":"x"}"#),
        );
        let called = run(ApiForm::OpenAi, &replay, &Waits::default());
        assert_eq!(
            outcomes(&called),
            [(Mode::Schema, Outcome::Unreachable), (Mode::Schema, Outcome::Ok)]
        );
    }

    #[test]
    fn a_model_declining_is_a_refusal_in_both_forms() {
        let replay = Replay::default();
        replay.on(
            Method::Post,
            PATH_OPENAI,
            ok(
                r#"{"choices":[{"index":0,"message":{"role":"assistant","content":null,"refusal":"I can't help with that."},"finish_reason":"stop"}],"usage":{"prompt_tokens":12,"completion_tokens":7}}"#,
                &[],
            ),
        );
        let called = run(ApiForm::OpenAi, &replay, &Waits::default());
        assert_eq!(called.result, Err(CallError::Refused("I can't help with that.".into())));
        assert_eq!(outcomes(&called), [(Mode::Schema, Outcome::Refused)]);
        assert_eq!(called.attempts[0].output_tokens, Some(7));

        let replay = Replay::default();
        replay.on(
            Method::Post,
            PATH_ANTHROPIC,
            ok(
                r#"{"content":[],"stop_reason":"refusal","stop_details":{"type":"refusal","category":"cyber","explanation":null},"usage":{"input_tokens":10,"output_tokens":0}}"#,
                &[],
            ),
        );
        let called = run(ApiForm::Anthropic, &replay, &Waits::default());
        assert!(
            matches!(called.result, Err(CallError::Refused(_))),
            "{:?}",
            called.result
        );
        assert_eq!(outcomes(&called), [(Mode::Schema, Outcome::Refused)]);
    }

    #[test]
    fn an_empty_refusal_beside_an_answer_is_no_refusal() {
        let replay = Replay::default();
        replay.on(
            Method::Post,
            PATH_OPENAI,
            ok(
                r#"{"choices":[{"index":0,"message":{"role":"assistant","content":"{\"headline\":\"x\"}","refusal":""},"finish_reason":"stop"}],"usage":{"prompt_tokens":1,"completion_tokens":1}}"#,
                &[],
            ),
        );
        let called = run(ApiForm::OpenAi, &replay, &Waits::default());
        assert_eq!(called.result.unwrap().value, json!({"headline": "x"}));
    }

    #[test]
    fn the_longest_timeout_does_not_overflow() {
        let replay = Replay::default();
        replay.on(
            Method::Post,
            PATH_OPENAI,
            answer(ApiForm::OpenAi, r#"{"headline":"x"}"#),
        );
        let (prompt, schema) = (prompt(), schema());
        let call = Call {
            form: ApiForm::OpenAi,
            model: "model-1",
            prompt: &prompt,
            schema: &schema,
            max_tokens: 1000,
            timeout: Duration::MAX,
        };
        let called = block_on(complete(&replay, Some(&key()), &Waits::default(), &call));
        assert!(called.result.is_ok(), "{:?}", called.result);
        assert_eq!(replay.sent()[0].timeout, Some(Duration::MAX));
    }

    #[test]
    fn an_answer_of_another_shape_fails() {
        let replay = Replay::default();
        replay.on(Method::Post, PATH_ANTHROPIC, ok(r#"{"hello":"world"}"#, &[]));
        let called = run(ApiForm::Anthropic, &replay, &Waits::default());
        assert!(
            matches!(called.result, Err(CallError::Failed(_))),
            "{:?}",
            called.result
        );
        assert_eq!(outcomes(&called), [(Mode::Schema, Outcome::Failed)]);
    }

    #[test]
    fn thinking_blocks_are_skipped_in_anthropics_answer() {
        let replay = Replay::default();
        replay.on(
            Method::Post,
            PATH_ANTHROPIC,
            ok(
                r#"{"content":[{"type":"thinking","thinking":"","signature":"x"},{"type":"text","text":"{\"headline\":"},{"type":"text","text":"\"x\"}"}],"stop_reason":"end_turn","usage":{"input_tokens":1,"output_tokens":1}}"#,
                &[],
            ),
        );
        let called = run(ApiForm::Anthropic, &replay, &Waits::default());
        assert_eq!(called.result.unwrap().value, json!({"headline": "x"}));
    }

    #[test]
    fn a_completion_reads_as_a_type() {
        #[derive(serde::Deserialize, Debug, PartialEq)]
        struct Brief {
            headline: String,
        }
        let completion = Completion {
            value: json!({"headline": "x"}),
            mode: Mode::Schema,
        };
        assert_eq!(completion.parse::<Brief>().unwrap(), Brief { headline: "x".into() });
    }

    #[test]
    fn a_schema_name_is_checked() {
        assert!(Schema::new("brief-v1_2", json!({})).is_ok());
        assert!(Schema::new("", json!({})).is_err());
        assert!(Schema::new("a brief", json!({})).is_err());
        assert!(Schema::new("brief", json!([])).is_err());
    }
}
