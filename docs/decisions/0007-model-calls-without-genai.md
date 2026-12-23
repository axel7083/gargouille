# 0007. Model calls in our own small client, not `genai`

Date: 2026-12-09. Status: accepted.

## Context

Gargouille calls a model for its own work (briefs, suggested actions, next prompts:
[#41](https://github.com/gargouille-dev/gargouille/issues/41)): one prompt, one JSON value back matching
a schema. [#40](https://github.com/gargouille-dev/gargouille/issues/40) decided that these calls go to
model APIs in the two forms a provider speaks (OpenAI-compatible chat completions, Anthropic's
Messages), generic wire formats only, nothing vendor-specific beyond them, and accepted `genai` as
an exception to the dependency rules ([dependencies](../dependencies.md)) if it was worth it.

Every request to a provider already goes through `gargouille-source`'s HTTP client: the system's
trust store (internal certificate authorities), the system proxy, credentials only to the
provider's own origin, a key over HTTPS or to this machine only, and the key redacted from what a
provider answers. Its `Transport` is what the tests replace with recorded responses.

## Options

| | Wire formats | HTTP client | Structured output | Tests |
|---|---|---|---|---|
| `genai` | An adapter per vendor (more than the two forms) | Its own setup: our proxy, trust store, origin and redaction rules to carry over | Per adapter | Against its client, or a server on the loopback |
| Our own client in `gargouille-llm` | The two forms only: one request and one answer shape each | `gargouille-source`'s `Transport`, as the providers' test already uses | Ours: strict schema, then JSON mode, then the prompt, the answer checked in code either way | Recorded responses, as every source kind |

## Decision

Our own small client, in `gargouille-llm` (`complete`), over `gargouille-source`'s `Transport`.
The two forms are a few hundred lines with their fallbacks; `genai` would save little of that, and
would bring the vendor-specific adapters #40 decided against and a second way of reaching the
network to keep in line with the first.

## Consequences

- No new dependency: `docs/dependencies.md` gains no row.
- A third API form (Gemini's own, say) is code of ours; OpenAI-compatible endpoints (LiteLLM,
  Ollama, vLLM, OpenRouter…) need none.
- What a provider answers is checked against the schema here, whatever it promises: a small check
  of the subset structured outputs take (`gargouille_llm::validate`).
