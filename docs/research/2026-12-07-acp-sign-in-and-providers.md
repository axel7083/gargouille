# Agents: signing in, accounts and LLM providers over ACP

Date: 2026-12-07. Research for the agents' settings (#178), before any design: what exists,
not what Gargouille decided.

Each finding says how it was checked: **code** (read in source, or the installed package),
**run** (seen in the spike below), **docs** (the ACP site or a project's docs), or **inferred**.

## Signing in, in ACP

From `agent-client-protocol-schema` 1.22.0 and the
[v2 authentication page](https://agentclientprotocol.com/protocol/v2/authentication) (code, docs):

- Two kinds of method: `agent` (the agent signs in itself when asked) and `terminal` (the
  client runs the agent's own program with the method's `args` and `env` in a terminal; exit 0
  is success). A client receives `terminal` methods only if it advertises `auth.terminal`.
- No API-key method: there is no environment-variable kind.
- v1 has `authenticate` and `logout`; v2 renames them `auth/login` and `auth/logout`, and
  `auth/login` may wait while the user follows a URL.
- An agent that needs a sign-in fails a request with `-32000`.
- Gargouille does not advertise `auth.terminal` today (`crates/agent`). So claude-agent-acp,
  whose methods are all `terminal`, offers none (code, run: `authMethods: []`).

## `auth/status`: the agent's sign-in state

- Stage: Preview since 2026-11-20 ([RFD](https://agentclientprotocol.com/rfds/get-auth-state.md),
  [updates](https://agentclientprotocol.com/rfds/updates.md)); unstable in the schema
  (`unstable_auth_status`) (docs, code).
- After `initialize`, the client asks; the answer is `authenticated` (credentials configured,
  not necessarily valid), `unauthenticated`, `not_required` or `unknown`, and `accounts`: label,
  description, name, email, organisation, `active`. Display only: not an identifier, not to be
  logged or sent elsewhere, no secrets. The agent then sends `auth/status_update` when it changes;
  it is connection-wide, not per session (docs, code).
- The RFD's use: a "Sign in" before any session is created, instead of guessing from a
  `session/new` error.

| Agent | `auth/status` | Checked |
|---|---|---|
| claude-agent-acp 0.114.0 | Yes | code, run |
| codex-acp 2.13.0 | Yes, since 2.9.0 ([code](https://github.com/agentclientprotocol/codex-acp/blob/c2fa0a4225df83c690daeff03b7834e93af54914/src/AcpAgentRouter.ts#L235)) | code |
| Mistral Vibe | Its own `_auth/status`, another shape ([code](https://github.com/mistralai/mistral-vibe/blob/0634fdb8368ad71b1f52597c2ad82339f5163d87/vibe/acp/agent.py#L1516)) | code |
| OpenCode, Gemini CLI, goose, Qwen Code, Kilo, Kimi, Cline, fast-agent, Auggie | No | code |
| Copilot CLI, Junie, Cursor | Not checked (their packages only download a binary) | — |

Clients: Zed uses it ([code](https://github.com/zed-industries/zed/blob/278361180c07efbbe137a99321888c3c5a014aa4/crates/agent_servers/src/acp/auth_status.rs));
JetBrains Air shows the agent's accounts in an account menu (seen in the product; inferred to
come from `auth/status`).

## `providers/*`: the client supplies the agent's LLM endpoint

- Stage: Draft since 2026-03-27 ([RFD](https://agentclientprotocol.com/rfds/custom-llm-endpoint.md));
  unstable in the schema (`unstable_llm_providers`) (docs, code).
- `providers/list`: the agent's providers, each with the API types it accepts (`anthropic`,
  `openai`, `azure`, `vertex`, `bedrock`), whether it can be disabled, and its current API type
  and base URL; never the headers. `providers/set`: replaces a provider's API type, base URL and
  whole header map (the key goes in a header). `providers/disable` (code).
- "Provider configuration is process-scoped and SHOULD NOT be persisted to disk": the client
  sets it again each time it starts the agent, after `initialize`, before sessions (docs).
- The RFD's uses: proxies, enterprise gateways, self-hosted models (docs).

| Agent | `providers/*` | Checked |
|---|---|---|
| claude-agent-acp 0.114.0 | Yes: provider `main`, `anthropic`, `bedrock`, `vertex` | code, run |
| codex-acp 2.13.0 | Yes: provider `openai`, v1 and v2 ([code](https://github.com/agentclientprotocol/codex-acp/blob/c2fa0a4225df83c690daeff03b7834e93af54914/src/AcpAgentRouter.ts#L236-L238)) | code |
| goose, Qwen Code | Their own methods (`_goose/unstable/providers/*`, `qwen/providers/*`), not these | code |
| Mistral Vibe, fast-agent | Refused on purpose | code |
| OpenCode, Gemini CLI, Kilo, Kimi, Cline, Auggie | No | code |

Clients: JetBrains Air routes agents through its own gateway with it (inferred from the
adapters' changelogs and comments); Zed does not use it (code).

How claude-agent-acp applies a provider (code, `dist/providers.js`): it clears the routing and
credential variables (`ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN`, `CLAUDE_CODE_OAUTH_TOKEN`…),
then for `anthropic` sets `ANTHROPIC_BASE_URL`, the headers as `ANTHROPIC_CUSTOM_HEADERS`, and a
placeholder token so Claude Code skips its own login. It lists the gateway's models
(`GET /v1/models`, paged) during `providers/set`, and the listing decides three outcomes:

- a network error, a status other than 2xx or 4xx, a body that is not a listing, or the 10 s
  timeout fails `providers/set`;
- a 4xx answer is taken as "this gateway has no listing": `providers/set` succeeds and the model
  picker is not narrowed;
- a listing is kept, and at `session/new` the picker is narrowed to the Claude models it names;
  when it names none, `session/new` fails ("The selected provider offers no compatible Claude
  models").

## Spike: claude-agent-acp through a gateway

Run on 2026-12-07: claude-agent-acp 0.114.0 over ACP v1, a throwaway home and Claude config (no
login), against a local mock of Anthropic's API that logs each request.

- `initialize` advertised `providers: {}` and `auth: { status, logout }`, and `authMethods: []`.
- `providers/list` gave `main` on `https://api.anthropic.com`; `providers/set` to the mock with
  `x-api-key` and `Authorization` headers succeeded; `providers/list` then showed the mock's URL.
- The agent listed the mock's models with the key, `session/new` succeeded, and the prompt was
  answered by the mock, the key on every request.
- **Models:** the picker offers only the Claude models the gateway lists, as aliases. Listing
  `claude-opus-5-5`, `claude-sonnet-5-5`, `claude-haiku-5-5`, `openai/gpt-5`… gave
  `default, opus, sonnet, haiku`; OpenRouter-style ids (`anthropic/claude-sonnet-5.5`,
  `anthropic/claude-haiku-5.5`, `openai/gpt-5`, `google/gemini-3-pro`) gave `sonnet, haiku`.
  Other models are never offered; a gateway without Claude models fails the session.
- **Model name upstream:** the request named `claude-sonnet-5-5`, not the gateway's
  `anthropic/claude-sonnet-5.5`. Whether OpenRouter accepts that is not checked (needs a key).
- **Sign-in state:** `auth/status` stayed `unauthenticated` while every request went through the
  provider. The two RFDs leave how they combine open.
- The adapter also sends vendor duplicates (`_auth/status_update`, `_meta.authStatus`).

## How each built-in agent signs in

- **claude-agent-acp:** `terminal` methods (subscription, console) (code); `ANTHROPIC_API_KEY`
  or Bedrock/Vertex variables in its environment (inferred from Claude Code's behaviour).
- **codex-acp:** `agent` methods: API key (from `_meta`, or `CODEX_API_KEY` / `OPENAI_API_KEY`
  in its environment), ChatGPT login, device code (with URL elicitation) (code).
- **OpenCode:** ACP v1 only; one method, `opencode-login`, `terminal` when allowed, otherwise an
  `agent` method that does nothing; providers through its own `auth login` and config (code;
  providers inferred).

Upstream, in OpenCode's issues (searched 2026-12-07):

- `auth/status`: requested in
  [anomalyco/opencode#66745](https://github.com/anomalyco/opencode/issues/66745) (open, 2026-11-27,
  with fork-before-message and per-session system prompts), the reporter offering a PR. OpenCode's
  bot confirmed `initialize` advertises no auth-status capability; which implementation to target
  (TypeScript or Rust) and whether to support unstable parts are left to the maintainers. No reply
  from them yet.
- `providers/*`: no issue or pull request found.

## The ACP registry

[`registry.json`](https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json)
([schema](https://github.com/agentclientprotocol/registry/blob/main/agent.schema.json),
Apache-2.0) listed 47 agents: id, name, version, description, repository, licence (some
proprietary), icon, and how to install (a binary per platform, or `npx` / `uvx`). Claude,
Codex and OpenCode are in it. Zed and JetBrains install agents from it. Its CI admits agents
with at least one `agent` or `terminal` sign-in method (docs).

## Briefs are not agent sessions

Checked 2026-12-07 in the MVP's code (code). Briefs (headline, summary, care, why, group),
suggested actions (a comment draft, an approval draft, dismiss, a prompt for a session) and the
next prompts after a session's turn are **not** made over ACP:

- Rules first; otherwise **one model call with no tools and structured output** (a JSON schema),
  then checks in code on what came back (the input is anyone's text: it may try to steer the
  model).
- Backends: the `claude` CLI in print mode with every tool and MCP server off and no session
  saved (the user's own subscription); Anthropic's Messages API with a JSON-schema output format
  (an API key); an OpenAI-compatible chat endpoint with a strict JSON-schema `response_format`
  (Ollama, vLLM, LiteLLM…).
- Not ACP, on purpose: an ACP agent has tools and the user's credentials, and ACP has no
  structured output or way to turn tools off.

Gargouille plans the same split: [#40](https://github.com/gargouille-dev/gargouille/issues/40) (LLM
providers, bring your own key, OpenAI-compatible endpoints such as LiteLLM, a `claude` CLI
backend) and [#41](https://github.com/gargouille-dev/gargouille/issues/41) (briefs on it). So one
provider configured in Gargouille can serve two paths: briefs through #40 directly, and agent
sessions through `providers/set` when the agent supports it.

A company's LiteLLM behind claude-agent-acp, run on 2026-12-07 (run):

- The same `GET /v1/models` answers by the request's form. OpenAI's form
  (`Authorization: Bearer <key>`) lists 31 models and no Claude. Anthropic's form (`x-api-key`,
  `anthropic-version`) lists 13 models in Anthropic's shape (`first_id`, `has_more`, `last_id`),
  Claude among them. `POST /v1/messages` takes `x-api-key` and refuses a bearer key (401).
- `providers/set` with `{"x-api-key": <key>}` (the adapter adds `Authorization: Bearer
  acp-proxy`; the gateway accepts both): the adapter listed the 13 models, the picker offered
  `default, opus, sonnet, haiku`, and a prompt was answered through the gateway.
- Against the mock, a listing without Claude models let `providers/set` succeed and failed
  `session/new`, as the code above says.
- So one endpoint can serve both forms, with other models and another auth header in each: the
  header goes with the form (`x-api-key` for Anthropic's, a bearer key for OpenAI's), not with
  the endpoint, and each form has its own listing.

## What follows

What to do with these findings is tracked in issues: LLM providers
([#40](https://github.com/gargouille-dev/gargouille/issues/40)), briefs
([#41](https://github.com/gargouille-dev/gargouille/issues/41)) and the agents' settings
([#178](https://github.com/gargouille-dev/gargouille/issues/178)).
