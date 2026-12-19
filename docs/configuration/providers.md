# `providers.toml`

```toml
version = 1

[[provider]]
id = "company"                        # names its key in the keychain too
name = "Company LiteLLM"
url = "https://litellm.example.com"   # without /v1: given with it, it is taken off
forms = ["openai", "anthropic"]       # what the last test found
```

A provider's key is in the system keychain (account `provider/<id>`), never in the file; a
provider without a key (a local Ollama) is fine. Its URL is given with or without a trailing `/v1`
(and `/`), and stored without: requests add `/v1/models`. A key goes over HTTPS only, or to this
machine (`localhost`, `127.0.0.1`, `::1`); a provider without a key may be plain HTTP anywhere.

## Signing in instead of pasting a key

```toml
[[provider]]
id = "openrouter"
name = "OpenRouter"
url = "https://openrouter.ai/api"
forms = ["openai"]
sign_in = "openrouter"   # its key came from signing in to this known provider
```

Gargouille knows some providers by name (`gargouille-llm`'s `KNOWN`: today OpenRouter): where each
is, the forms it speaks, its mark, and how a user signs in to it. Settings → AI providers offers a
"Sign in with …" button, with the provider's mark, for each one that has a sign-in and no key from
one yet. It runs on this machine only: no client is registered, and no server of Gargouille's sees
the key.

OpenRouter's is its OAuth flow with PKCE, which gives an app a key the user controls:

1. Gargouille makes a verifier (32 random bytes), its S256 challenge and a `state`, and listens on
   the loopback interface (`127.0.0.1` and, where the machine has it, `[::1]`), any free port, for
   this one sign-in.
2. It opens `https://openrouter.ai/auth` in the browser, with `callback_url=http://localhost:<port>/callback`,
   the challenge, the `state` and `key_label=Gargouille`. The user signs in and approves; they may
   set the key's credit limit and expiry on that page.
3. The browser comes back with a code. Only a request to `/callback` carrying this sign-in's
   `state` is taken; anything else is answered 404. The code and the verifier are exchanged for
   the key (`POST https://openrouter.ai/api/v1/auth/keys`).
4. The key goes to the keychain as the provider's (`provider/openrouter`), and the provider to
   `providers.toml` with `sign_in`. A provider already at that URL keeps its id and name, and its
   key is replaced; an `openrouter` id naming something else is left alone (the new one is
   `openrouter-2`).

OpenRouter does not send a user who refuses back: the wait ends with Cancel, or after ten
minutes, as long as a code lives; the listener closes with it. Once a code came, the exchange and
the storing run to their end even if the sign-in is given up meanwhile: a key OpenRouter minted is
stored rather than lost half-way. Nothing is stored unless the exchange gave a key. The model of Gargouille's own calls is still chosen below, in the Model
select.

A provider with `sign_in` is shown as signed in: its row has the provider's mark, its dialog edits
its name only (its URL and key are the sign-in's), and its menu has "Sign in again…" (a new key
replaces the old one in the keychain) and "Manage the key at …" in place of "Replace key…".
`sign_in` is an additive key of version 1: an older Gargouille leaves it out with a warning. It is
kept only while it names a known provider with a sign-in at the provider's URL, and it is taken
off when a key is typed over the sign-in's, removed, or the URL changed.

Removing the provider removes its key from the keychain, as for any other. It does not revoke the
key at OpenRouter, which only its owner can do: "Manage the key at OpenRouter…" opens the key's
page there (`https://openrouter.ai/keys/<SHA-256 of the key>`; the key itself is never in a URL),
and the removal's dialog says so. The same holds for the key a second sign-in replaced.

## The forms and the test

The forms are not chosen: a test asks the provider for its models in each form, and the forms it
answers are recorded. OpenAI's form is `GET {url}/v1/models` with `Authorization: Bearer <key>`;
Anthropic's is the same URL with `x-api-key: <key>` and `anthropic-version: 2023-06-01`, every
page followed. One URL may answer both with other models in each (a company LiteLLM), so the two
are kept apart. A form the test could not ask (the provider unreachable, rate limited) stays as it
was recorded. The models are not in the file: they are what the test answers.

Keys and forms this version does not know are logged and left out. A file without a `version`
stops the app from starting, as the other files do.

## `[models]`: the model of Gargouille's own calls

```toml
[models]
default = { provider = "company", model = "claude-haiku-5-5", form = "anthropic" }
brief = { provider = "ollama", model = "qwen3:8b", max_tokens = 2000 }   # optional, per role
```

Gargouille calls a model for its own work: an item's `brief`, a `suggestion` of what to do, the
`next_prompt` offered after an agent's turn. Each role takes its own model, or `default`; a role
with neither has its calls off, and so are all of them without `[models]`: Gargouille works
without, and agent sessions never depend on it (they reach their model by their own sign-in or
their `provider`). An optional table of version 1: a file without it reads as before, and an older
Gargouille leaves it out with a warning. It is in `providers.toml` rather than a file of its own
because a model is always a provider's: the two are read and checked together (a model naming a
provider the file does not have is logged and its calls are off, so removing a provider never stops
the file from loading). A role whose own model is left out (an unknown provider or form) is off:
its calls never go to `default` instead, which may be another provider (a paid one, for a role
kept on this machine).

Settings → AI providers writes `default` (its Model select, among the models each tested provider
lists; None removes it), in place: the rest of the file stays, and the briefs and the inbox's
sorting follow at once, without a restart. A role's own entry is only written by hand, and the page
says when the briefs take it rather than `default`. Removing a provider in Settings removes the
`[models]` entries naming it too (the dialog says when the briefs and suggestions go off with it),
so that a provider added later under the same id does not take them on.

With a `brief` model, the open items that need you get a brief: what it is about now, why it is
yours, the actions worth a click (only what the item's source offers: never a comment or a review
in your name), and where it belongs. The item's text goes to that model, with what its users wrote
marked as data rather than instructions. An item is briefed again only when it changes, at most 4
a round and 200 a day; without a `brief` model (nor `default`), the rules alone say why an item is
there, and nothing is sent. With briefs, the inbox is sorted by the agent: Needs you, For your
information, Dismissed (what a brief says needs nothing of you, and what Gargouille's rules ruled
out: subscribed threads, bots, closed items; an (i) beside the group says how many the rules put
there), Done; an item you move by hand stays where you put it.

An entry names its `provider` (an id above) and its `model` (as the provider lists it in that
form). `form` (`"openai"` or `"anthropic"`) says which of the provider's forms to ask in; without
it, the first one recorded (OpenAI's when it speaks both: say `form` for a model only one form
lists). `max_tokens` bounds an answer in Anthropic's form (4096 when not said; OpenAI's form is
sent without one, as its compatible servers do not agree on the field). A role, a key or a form
this version does not know is logged and left out; an entry without a provider or a model, or with
a `max_tokens` that is not a positive number, stops the file from loading.

A call asks for one JSON value matching a schema, and checks what comes back against it. In
OpenAI's form (`POST {url}/v1/chat/completions`, a bearer key) it asks with a strict JSON schema
(`response_format`), then in JSON mode, then with the schema in the prompt, each time the provider
refuses the former (400, 422); in Anthropic's (`POST {url}/v1/messages`, `x-api-key`,
`anthropic-version: 2023-06-01`), with the schema as the output format (`output_config.format`),
then in the prompt. A 400 in that last mode is the request's own error (an unknown model, too
long a prompt): the call fails. An answer that does not match is asked again once, with what was wrong. A rate
limit (429), a provider failing (5xx) or out of reach is tried again (three tries, waiting 1 s then
2 s, or what `Retry-After` asks up to 30 s); an attempt taking more than 120 s, a key refused, a
model declining are not. Every attempt is recorded in the database with its tokens, how it ended
and its cost, computed once from the model's price known then (none known: no cost); the key is
never in an error nor in the database.
