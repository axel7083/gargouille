# Model calls

Gargouille's own model calls (`gargouille-llm`'s `complete`) are tested in both API forms on
recorded responses (`crates/llm/src/call.rs`, `gargouille-source`'s `Replay`, a timer answering at
once): the request each form sends, an answer and its tokens, a strict schema refused and the next
mode asked (JSON mode, then the prompt), an answer not valid asked again once with what was wrong
then refused, 429 and 5xx tried again with longer waits (a short `Retry-After` waited for, a long
one ending the call), a refused key (401) not tried again, a model declining, an answer of another
shape, no answer in time, and a key, whole or cut, never in an error. The schema check
(`crates/llm/src/schema.rs`), `[models]` (`crates/llm/src/models.rs`), the store's `llm_calls` and
`prices` (`crates/store/src/tests/llm_calls.rs`: one row per attempt, a cost computed once, spend
per day at an offset) and the engine's calls (`crates/engine/src/tests/models.rs`: the role's model,
its key, every attempt stored) have their own tests.

A live run against a real provider with a real key is **opt-in only**: an example,
`crates/llm/examples/live.rs`, that no test and no CI job runs. It costs a few tokens. The key is
read from standard input (empty for a provider taking none, a local Ollama), never from an argument
or the environment:

```sh
cargo run -p gargouille-llm --example live -- https://api.anthropic.com anthropic claude-haiku-5-5
```

The arguments are the provider's URL, the form (`openai` or `anthropic`) and the model. It prints
each attempt's mode, outcome and tokens, then the answer.
