//! The fake agent's sign-in state and LLM providers (ACP's unstable `auth/status` and
//! `providers/*`), answered in v1's words, which v2's are the same as (`v2.rs` passes them on):
//! - `auth/status` answers [`Auth::status`] (`--auth-status <json>`), advertised as `auth.status`;
//!   the prompt `sign-in-changed` tells [`Auth::status_update`] (`auth/status_update`,
//!   `--auth-status-update <json>`) and says `told`;
//! - `providers/list` answers the providers of [`Auth::providers`] (`--providers <json>`, the
//!   list), advertised as `providers`; `providers/set` sets one's current form and base URL (its
//!   headers kept, never told back): an id it does not list, or a form the provider does not take,
//!   is refused `-32602`; with [`Auth::set_fails`] (`--fail-provider-set <message>`), it fails
//!   with the message, followed by the request's headers' values, as a careless agent might;
//! - with [`Auth::unadvertised`] (`--unadvertised`), it answers them without advertising them: a
//!   client never asks;
//! - [`Auth::asked`] records each of these requests, method and params, in-process;
//!   [`Auth::asked_file`] (`--asked <file>`) appends each to `file`, a JSON object per line, so
//!   that a test sees what every process of the agent was asked;
//! - with [`Auth::set_hangs`] (`--hang-provider-set`), `providers/set` is never answered.

use std::sync::{Arc, Mutex};

use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::{Client, Responder, UntypedMessage};
use serde_json::{Value as Json, json};

use super::lock;

/// The requests received, method and params, in order.
pub type Recorded = Arc<Mutex<Vec<(String, Json)>>>;

/// What the fake agent says of its sign-in and providers.
#[derive(Debug, Clone, Default)]
pub struct Auth {
    /// `auth/status`'s answer: advertised when set.
    pub status: Option<Json>,
    /// What the prompt `sign-in-changed` tells (`auth/status_update`'s params).
    pub status_update: Option<Json>,
    /// The providers `providers/list` answers (a JSON list): advertised when set.
    pub providers: Option<Json>,
    /// `providers/set` fails with this message, as an agent that cannot list the gateway's
    /// models.
    pub set_fails: Option<String>,
    /// The error code `providers/set` fails with (`-32603` when `None`).
    pub set_fails_code: Option<i32>,
    /// It answers the methods above without advertising them.
    pub unadvertised: bool,
    /// The requests above it received, method and params, in order.
    pub asked: Option<Recorded>,
    /// The file each request above is appended to, `{"method": …, "params": …}` on a line.
    pub asked_file: Option<std::path::PathBuf>,
    /// `providers/set` is never answered.
    pub set_hangs: bool,
}

/// The methods answered here.
const METHODS: &[&str] = &["auth/status", "providers/list", "providers/set", "providers/disable"];

impl Auth {
    /// It advertises `auth.status`.
    pub fn advertises_status(&self) -> bool {
        self.status.is_some() && !self.unadvertised
    }

    /// It advertises `providers`.
    pub fn advertises_providers(&self) -> bool {
        self.providers.is_some() && !self.unadvertised
    }

    /// Whether `method` is one answered here.
    pub fn answers(method: &str) -> bool {
        METHODS.contains(&method)
    }

    fn answered(&self, method: &str, params: &Json) -> agent_client_protocol::Result<Json> {
        let not_found = agent_client_protocol::Error::method_not_found;
        match method {
            "auth/status" => self.status.clone().ok_or_else(not_found),
            "providers/list" => Ok(json!({ "providers": self.providers.clone().ok_or_else(not_found)? })),
            "providers/set" => self.set(params),
            _ => Err(not_found()),
        }
    }

    fn set(&self, params: &Json) -> agent_client_protocol::Result<Json> {
        let providers = self
            .providers
            .as_ref()
            .ok_or_else(agent_client_protocol::Error::method_not_found)?;
        let invalid = |what: &str| agent_client_protocol::Error::invalid_params().data(what.to_owned());
        let provider = providers
            .as_array()
            .into_iter()
            .flatten()
            .find(|provider| provider["providerId"] == params["providerId"])
            .ok_or_else(|| invalid("no such provider"))?;
        let form = &params["apiType"];
        if !provider["supported"]
            .as_array()
            .is_some_and(|forms| forms.contains(form))
        {
            return Err(invalid("an API type the provider does not take"));
        }
        if let Some(message) = &self.set_fails {
            let values: Vec<&str> = params["headers"]
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(_, value)| value.as_str())
                .collect();
            let error = match self.set_fails_code {
                Some(code) => agent_client_protocol::Error::new(code, "providers/set failed"),
                None => agent_client_protocol::Error::internal_error(),
            };
            return Err(error.data(format!("{message} (sent with {})", values.join(", "))));
        }
        Ok(json!({}))
    }

    /// `providers/list` answers the provider set: its current form and base URL.
    pub fn after_set(&mut self, params: &Json) {
        let Some(providers) = self.providers.as_mut().and_then(Json::as_array_mut) else {
            return;
        };
        for provider in providers {
            if provider["providerId"] == params["providerId"] {
                provider["current"] = json!({ "apiType": params["apiType"], "baseUrl": params["baseUrl"] });
            }
        }
    }

    /// Tells [`Auth::status_update`] (`auth/status_update`), if any: whether it did.
    pub fn tell_update(&self, cx: &ConnectionTo<Client>) -> agent_client_protocol::Result<bool> {
        let Some(update) = &self.status_update else {
            return Ok(false);
        };
        cx.send_notification(UntypedMessage::new("auth/status_update", update.clone())?)?;
        Ok(true)
    }
}

/// The fake agent's [`Auth`], shared by its handlers: `providers/set` changes it.
#[derive(Debug, Default)]
pub struct Shared(Mutex<Auth>);

impl Shared {
    pub fn new(auth: Auth) -> Arc<Self> {
        Arc::new(Self(Mutex::new(auth)))
    }

    pub fn get(&self) -> Auth {
        lock(&self.0).clone()
    }

    /// Answers `method` with `params`, recorded first; a provider set is listed so from then on.
    pub fn answer(&self, method: &str, params: &Json, responder: Responder<Json>) -> agent_client_protocol::Result<()> {
        let answer = {
            let mut auth = lock(&self.0);
            if let Some(asked) = &auth.asked {
                lock(asked).push((method.to_owned(), params.clone()));
            }
            if let Some(file) = &auth.asked_file {
                use std::io::Write as _;
                let line = json!({ "method": method, "params": params });
                let appended = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(file)
                    .and_then(|mut file| writeln!(file, "{line}"));
                if let Err(error) = appended {
                    eprintln!("fake-agent: cannot write {}: {error}", file.display());
                }
            }
            if method == "providers/set" && auth.set_hangs {
                // Never answered: the client's own timeout is what ends the wait.
                std::mem::forget(responder);
                return Ok(());
            }
            let answer = auth.answered(method, params);
            if method == "providers/set" && answer.is_ok() {
                auth.after_set(params);
            }
            answer
        };
        responder.respond_with_result(answer)
    }
}
