# AI features: one-click setup, and the user's subscription

Date: 2026-12-19. Research before any design: how a user could turn the AI features (briefs,
suggestions, next prompts) on in one or two clicks, and whether the subscription they already pay
for (Claude, ChatGPT, Gemini) can serve them. Not a decision.

Each finding says how it was checked: **code** (this repository), **docs** (the vendor's own
pages), **press** (secondary sources, not confirmed by the vendor), or **inferred**.

## Where things stand

- Agent sessions work with whatever the agent is signed in to (Claude Code, Gemini CLI,
  OpenCode…): Gargouille never touches those credentials (code, see
  [the ACP research](2026-12-07-acp-sign-in-and-providers.md)).
- Gargouille's own calls go through `gargouille-llm`, to a provider in `providers.toml`, with
  its key in the keychain (`provider/<id>`) (code). Adding one is a free-form dialog with a name,
  a URL and a key. The user has to know the URL, find a key, then choose a model in
  `[models].default` (code: `settings/providers.rs`, `docs/configuration/providers.md`).
- URLs are stored without `/v1`, and every request adds `/v1/...`
  (`normalize_url`, `call.rs`, `probe.rs`) (code). That fits OpenAI, Anthropic, OpenRouter
  (`https://openrouter.ai/api`), Ollama and LiteLLM. **It does not fit Gemini**: its
  OpenAI-compatible base is `https://generativelanguage.googleapis.com/v1beta/openai/` (docs),
  so `/v1/chat/completions` cannot be appended.

## 1. Presets instead of a free form

A gallery on Settings → AI providers (and on the empty state of the briefs), one card per known
provider. Each preset fills in the id, name, URL and form, and opens the page where the key is
made. The user pastes the key once. Gargouille then tests the provider and, when
`[models].default` is empty, writes a sensible cheap default the test found:

| Preset | URL stored | Form | Key page | One-click? |
|---|---|---|---|---|
| OpenRouter | `https://openrouter.ai/api` | openai | OAuth (below) | **Yes**: OAuth with PKCE |
| Anthropic | `https://api.anthropic.com` | anthropic | `console.anthropic.com/settings/keys` | Paste |
| OpenAI | `https://api.openai.com` | openai | `platform.openai.com/api-keys` | Paste (later: Sign in with ChatGPT, §3) |
| Google Gemini | `https://generativelanguage.googleapis.com/v1beta/openai` | openai | `aistudio.google.com/apikey` | Paste; **needs the URL change below** |
| Ollama / LM Studio | `http://localhost:11434` / `:1234` | openai | none | Yes: detected, no key |
| Custom | free form, as today | tested | — | — |

The free form stays as the "Custom" card, so LiteLLM and company gateways are unchanged.

### What the code needs

- **A versioned path.** Stop assuming `/v1`. One option: store the API base as written
  (`.../v1`, `.../v1beta/openai`) and append `/models`, `/chat/completions` and `/messages`.
  That changes `providers.toml`'s meaning, so it needs a migration: version 2, or reading a
  version-1 `url` as `url + "/v1"`. A smaller option: an optional `api_path = "/v1beta/openai"`
  per provider, defaulting to `/v1`, which keeps version 1 additive.
- **A default model per preset**, chosen from what the test lists rather than hard-coded, with
  a hard-coded preference order (a "flash" or "haiku" class model first). A model that has gone
  is simply not in the listing.
- **Detection**, offered and never applied silently:
  - Keys in the login shell's environment: `ANTHROPIC_API_KEY`, `OPENROUTER_API_KEY`,
    `GEMINI_API_KEY` / `GOOGLE_API_KEY`, `OPENAI_API_KEY`. A desktop launch does not see
    `.bashrc`, but `gargouille-platform` already asks the login shell for its `PATH`
    (`programs.rs`), and the same mechanism could read these. The key goes to the keychain only
    when the user clicks "Use it".
  - A local Ollama or LM Studio answering on loopback: the only free, private option.

## 2. OpenRouter: a real one-click sign-in (OAuth PKCE)

OpenRouter documents an OAuth flow that gives a third-party app a **user-controlled API key**.
It is the "get a token correctly, no CLI" path (docs):

1. Gargouille makes a PKCE verifier and its S256 challenge, and listens once on
   `127.0.0.1:<free port>`. Localhost callbacks are accepted on any port.
2. It opens `https://openrouter.ai/auth?callback_url=http://localhost:<port>/callback&code_challenge=<c>&code_challenge_method=S256`
   in the browser. The user signs in and approves. OpenRouter's page lets them set a credit
   limit for the key.
3. The browser comes back with `?code=…`. Gargouille calls `POST https://openrouter.ai/api/v1/auth/keys`
   with `code` and `code_verifier`, gets `{ key }`, and stores it as `provider/openrouter` in the
   keychain. No client registration is needed. With a localhost callback, the app gets a fixed
   title and no ranking attribution (docs).

One key then reaches Claude, Gemini, GPT and the open models, billed to the user's OpenRouter
credits. Behind claude-agent-acp's `providers/set`, the same key could also serve agent
sessions, with the model-name caveat in the ACP research.

Cost in code: a one-shot loopback listener, `sha2` and `base64` (both already in `Cargo.lock`
through other crates, so they would become direct dependencies), and `open` for the browser,
which is also already in the lockfile. If the browser cannot reach loopback (a remote box), the
docs' fallback is to omit `callback_url` and paste the code.

## 3. Can the user's subscription be used?

### Claude (Pro / Max / Team): no for Gargouille's own calls, but there is a legitimate route

- Anthropic's Claude Code legal page says OAuth tokens from consumer plans are for Claude Code
  and Claude.ai only, and that products built on the Agent SDK should authenticate with API keys
  (docs). Third-party developers may not offer claude.ai login or its rate limits in their
  products unless Anthropic approves (docs, Agent SDK support article). Enforcement against
  third-party harnesses started in January 2026, and the documentation was updated in February
  (press).
- So reading `~/.claude/.credentials.json`, or running our own OAuth with Claude Code's client
  id, and calling the API with that token **is a ToS violation**. Don't.
- What is allowed and already done: running the user's own Claude Code as an ACP agent, where the
  agent signs itself in. Using it for briefs (`claude -p`, or a long-lived ACP session with every
  tool refused) would draw on the subscription, and Anthropic's support article lists that usage.
  But it is a CLI per call, and it is close to the "product offering claude.ai login" line.
  Not recommended.
- **The legitimate route:** since 2026-10-07, Max, Ultra and Team plans include monthly API
  credits for the Claude API, used with an API key from a Console organization linked to the plan
  (docs, support article). For those users, the Anthropic preset's "Get a key" is their
  subscription. The preset's help text should say so.

### ChatGPT (Plus / Pro / Business): yes, officially, but gated

- OpenAI's **Sign in with ChatGPT** is an OAuth flow (authorization code with PKCE, no client
  secret in the open-source flow). With extra Responses API scopes, an app's requests draw on the
  user's plan. Users can cap each app's usage weekly (docs, press). OpenCode is a launch partner
  (press).
- It is offered to selected partners through an interest form. Once accepted, the client is
  registered in the OpenAI Platform and goes through review (docs). Gargouille would have to apply.
- Code: plan usage goes through the **Responses API** (docs). Whether chat completions are also
  accepted with these tokens is not checked. If not, that is a third request shape in
  `gargouille-llm` (decision 0007 expects one when needed).
- Of the three, this is the only subscription Gargouille could use "properly", with its own
  token, refreshed by OAuth, and no CLI. Worth applying for.

### Gemini (Google AI Pro / Ultra, Gemini CLI login): no

- Reusing Gemini CLI's or Antigravity's OAuth login in another tool is treated as a ToS violation.
  Accounts were restricted for it (OpenClaw, CLIProxyAPI). Google's answer on its forum is to use
  an AI Studio API key or Gemini Enterprise instead (press: forum threads, not a policy page).
  Even wrapping the unmodified CLI in a third-party app with a personal login was described as
  against the Antigravity terms (forum, author's role unclear).
- **But the AI Studio key has a free tier** (rate-limited). It is the closest thing to "free AI
  features" without Gargouille paying for anything. Caveat to show in the preset: on the free
  tier, Google may use the prompts to improve its products (inferred from the Gemini API terms'
  free/paid split, worth re-checking). Briefs send issue and PR text from work repositories, so
  the preset must say this before the key is saved.

## Summary

| | Path | One-click | ToS | Work |
|---|---|---|---|---|
| OpenRouter | OAuth PKCE → API key | Yes | Designed for it | Loopback listener, PKCE |
| Anthropic | Pasted key (covered by Max/Ultra/Team credits) | Paste | OK | Preset |
| Claude subscription token | Reuse Claude Code's OAuth | — | **No** | — |
| ChatGPT plan | Sign in with ChatGPT | Yes | OK once Gargouille is accepted | Apply; maybe a Responses API form |
| Gemini | AI Studio key, free tier | Paste | OK | Preset + the URL-path change |
| Gemini CLI / Antigravity login | Reuse its OAuth | — | **No** (accounts restricted) | — |
| Ollama / LM Studio | Detected on loopback | Yes | OK | Detection |

A suggested order: presets with key links and an automatic default model (small, no new risk),
then the API-path change for Gemini, then OpenRouter's OAuth, then the Sign in with ChatGPT
application, which runs on OpenAI's schedule.

## Sources

- OpenRouter OAuth PKCE: <https://openrouter.ai/docs/guides/overview/auth/oauth>,
  <https://openrouter.ai/docs/api/api-reference/oauth/exchange-authorization-code-for-api-key>
- Claude Code legal and compliance: <https://code.claude.com/docs/en/legal-and-compliance>
- Agent SDK with a Claude plan: <https://support.claude.com/en/articles/15036540-use-the-claude-agent-sdk-with-your-claude-plan>
- The Register, Feb 2026: <https://www.theregister.com/2026/02/20/anthropic_clarifies_ban_third_party_claude_access>
- Sign in with ChatGPT: <https://developers.openai.com/siwc/quickstart>,
  <https://developers.openai.com/siwc/request-client-id.md>,
  <https://developers.openai.com/siwc/token-sharing-open-source/sign-in>,
  <https://thenewstack.io/sign-in-with-chatgpt/>
- Gemini OpenAI compatibility: <https://ai.google.dev/gemini-api/docs/openai>
- Gemini third-party OAuth: <https://discuss.ai.google.dev/t/urgent-mass-403-tos-bans-on-gemini-api-antigravity-for-open-source-cli-users-paid-tier/124508>,
  <https://discuss.ai.google.dev/t/can-a-third-party-desktop-app-run-the-official-antigravity-cli-with-the-user-s-own-google-ai-pro-ultra-subscription/190447>
