//! A model call against a real provider, with a real key: **opt-in only**, never run by
//! `cargo test` nor CI. It costs a few tokens. The key is read from standard input (one line, empty
//! for a provider taking none), never from an argument or the environment. See `docs/testing.md`
//! (Model calls):
//!
//! ```sh
//! cargo run -p gargouille-llm --example live -- https://api.anthropic.com anthropic claude-haiku-5-5
//! ```

use std::time::Duration;

use futures::future::BoxFuture;
use gargouille_llm::{
    ApiForm, ApiKey, Call, Clock, Connect, DEFAULT_MAX_TOKENS, DEFAULT_TIMEOUT, HttpConnect, Prompt, Schema,
    authorization, complete,
};
use serde_json::json;

struct Tokio;

impl Clock for Tokio {
    fn sleep(&self, duration: Duration) -> BoxFuture<'static, ()> {
        Box::pin(tokio::time::sleep(duration))
    }
}

fn main() -> Result<(), String> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [url, form, model] = arguments.as_slice() else {
        return Err("usage: live <url> <openai|anthropic> <model>, the key on standard input".to_owned());
    };
    let form = ApiForm::parse(form).ok_or("the form is openai or anthropic")?;
    let url = gargouille_llm::normalize_url(url).map_err(|error| error.to_string())?;
    eprintln!("The provider's key (empty for none):");
    let mut key = String::new();
    std::io::stdin()
        .read_line(&mut key)
        .map_err(|error| error.to_string())?;
    let key = Some(key.trim().to_owned())
        .filter(|key| !key.is_empty())
        .map(ApiKey::new);
    let transport = HttpConnect
        .connect(&url, key.as_ref().map(|key| authorization(form, key)))
        .map_err(|error| error.to_string())?;
    let prompt = Prompt {
        system: "Summarise the issue in one short headline.".into(),
        user: "The CI of acme/widget fails on main since the last dependency update.".into(),
    };
    let schema = Schema::new(
        "headline",
        json!({
            "type": "object",
            "properties": {"headline": {"type": "string"}},
            "required": ["headline"],
            "additionalProperties": false
        }),
    )
    .map_err(|error| error.to_string())?;
    let call = Call {
        form,
        model,
        prompt: &prompt,
        schema: &schema,
        max_tokens: DEFAULT_MAX_TOKENS,
        timeout: DEFAULT_TIMEOUT,
    };
    let called = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?
        .block_on(complete(transport.as_ref(), key.as_ref(), &Tokio, &call));
    for attempt in &called.attempts {
        eprintln!(
            "{} {} in {:?}: {:?} tokens in, {:?} out{}",
            attempt.mode.as_str(),
            attempt.outcome.as_str(),
            attempt.duration,
            attempt.input_tokens,
            attempt.output_tokens,
            attempt
                .error
                .as_deref()
                .map_or_else(String::new, |error| format!(": {error}")),
        );
    }
    let completion = called.result.map_err(|error| error.to_string())?;
    println!("{}", completion.value);
    Ok(())
}
