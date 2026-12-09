-- User data, ninth migration: Gargouille's own model calls (briefs, suggestions, next prompts)
-- and what they cost. Append-only: a call, once recorded, is never changed.

-- What a model costs on a provider, as it was known from `at` on: a price is never changed, a new
-- one is added. A call names the price it was costed with, so its cost is computed once.
CREATE TABLE prices (
  id       INTEGER PRIMARY KEY,
  provider TEXT NOT NULL,                       -- its id in providers.toml
  model    TEXT NOT NULL,                       -- as the provider lists it
  input    INTEGER NOT NULL CHECK (input >= 0), -- micro-dollars per million tokens read ($4/MTok: 4000000)
  output   INTEGER NOT NULL CHECK (output >= 0),-- micro-dollars per million tokens written
  source   TEXT NOT NULL CHECK (source IN ('user','provider')),
  at       INTEGER NOT NULL                     -- from when (Unix ms)
) STRICT;
CREATE INDEX prices_model ON prices (provider, model, at);

-- Every request sent to a model, one row per attempt: failures and retries included. The attempts
-- of one call share `call` (its first attempt's id).
CREATE TABLE llm_calls (
  id            INTEGER PRIMARY KEY,
  call          INTEGER NOT NULL,                -- the call's first attempt
  attempt       INTEGER NOT NULL CHECK (attempt >= 1),
  at            INTEGER NOT NULL,                -- when it was sent (Unix ms)
  role          TEXT NOT NULL,                   -- brief, suggestion, next_prompt…
  provider      TEXT NOT NULL,                   -- its id in providers.toml
  form          TEXT NOT NULL CHECK (form IN ('openai','anthropic')),
  model         TEXT NOT NULL,
  mode          TEXT NOT NULL CHECK (mode IN ('schema','json','prompt')),
  input_tokens  INTEGER CHECK (input_tokens >= 0),
  output_tokens INTEGER CHECK (output_tokens >= 0),
  price         INTEGER REFERENCES prices (id),  -- the price its cost was computed with; NULL: no cost
  cost          INTEGER CHECK (cost >= 0),       -- nano-dollars; NULL: no price or no tokens
  duration      INTEGER NOT NULL CHECK (duration >= 0), -- ms
  outcome       TEXT NOT NULL CHECK (outcome IN ('ok','invalid','refused','rate_limited','server_error','unauthorized','timeout','unreachable','unsupported','failed')),
  error         TEXT                             -- what went wrong, never a key
) STRICT;
CREATE INDEX llm_calls_at ON llm_calls (at);
