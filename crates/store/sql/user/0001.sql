-- User data, first migration. Authoritative: never wiped; later changes are new numbered files.
-- Conventions: STRICT tables; times are INTEGER Unix milliseconds (UTC); booleans 0/1; enums
-- TEXT with CHECK; JSON only where the shape belongs to one source kind or one role, checked with
-- json_valid. Item keys are the canonical text form (github:github.com/acme/widget#12). No foreign
-- keys to the cache: user data must outlive a cache wipe.

-- ----- Meta and change tracking -----

-- A handful of named values: 'revision' (bumped by every write transaction), 'cache_version'.
CREATE TABLE meta (
  name  TEXT PRIMARY KEY,
  value TEXT NOT NULL
) STRICT;

-- One row per entity touched by a commit. In-process the engine emits these as change events;
-- another process (CLI next to the desktop) reads rev > last_seen when data_version moves.
-- Pruned regularly.
CREATE TABLE changes (
  rev    INTEGER NOT NULL,
  entity TEXT    NOT NULL CHECK (entity IN ('item','item_state','feed','details','connection','view','reminder','session','plan','prompt','llm_call','price')),
  key    TEXT    NOT NULL,
  PRIMARY KEY (rev, entity, key)
) STRICT;

-- ----- What the user decided, wrote, was told -----

-- What *you* decided about an item.
CREATE TABLE item_state (
  key           TEXT PRIMARY KEY,
  done_at       INTEGER,
  done_version  INTEGER,                      -- items.updated_at when marked done: newer activity brings it back
  care          TEXT CHECK (care IN ('needs_me','later','dismissed')),   -- your correction, if any
  care_at       INTEGER,
  read_at       INTEGER,
  saved_at      INTEGER,
  muted_at      INTEGER,                      -- unsubscribed; set once the forge write succeeded
  snoozed_until INTEGER,
  rev           INTEGER NOT NULL
) STRICT;
CREATE INDEX item_state_snoozed ON item_state (snoozed_until) WHERE snoozed_until IS NOT NULL;

CREATE TABLE reminders (
  id       INTEGER PRIMARY KEY,
  key      TEXT NOT NULL,
  at       INTEGER NOT NULL,
  note     TEXT,
  fired_at INTEGER
) STRICT;
CREATE INDEX reminders_due ON reminders (at) WHERE fired_at IS NULL;

-- Saved searches shown as tabs. Workspaces themselves are defined in settings.toml.
CREATE TABLE views (
  id        INTEGER PRIMARY KEY,
  workspace TEXT,                             -- NULL: every workspace
  name      TEXT NOT NULL,
  query     TEXT NOT NULL,                    -- the search syntax: is:pr repo:acme/* reason:review_requested
  position  INTEGER NOT NULL
) STRICT;

-- Links you made by hand.
CREATE TABLE user_links (
  from_key   TEXT NOT NULL,
  to_key     TEXT NOT NULL,
  relation   TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  PRIMARY KEY (from_key, to_key, relation)
) STRICT;

-- Every forge write.
CREATE TABLE write_log (
  id         INTEGER PRIMARY KEY,
  at         INTEGER NOT NULL,
  connection TEXT NOT NULL,
  key        TEXT NOT NULL,
  action     TEXT NOT NULL,                   -- comment, review, merge, mark_done, unsubscribe…
  payload    TEXT CHECK (payload IS NULL OR json_valid(payload)),   -- text and options sent
  origin     TEXT NOT NULL CHECK (origin IN ('click','cli','follow_up','agent')),
  parent     INTEGER REFERENCES write_log (id),                     -- a follow-up's originating write
  status     TEXT NOT NULL CHECK (status IN ('pending','ok','error')),
  error      TEXT,
  link       TEXT                             -- the created comment or review
) STRICT;
CREATE INDEX write_log_key ON write_log (key, at DESC);

-- Notification dedupe, across restarts and processes.
CREATE TABLE notified (
  key     TEXT NOT NULL,
  version INTEGER NOT NULL,                   -- items.updated_at, or a session's request counter
  tier    TEXT NOT NULL CHECK (tier IN ('interrupt','badge','digest')),
  at      INTEGER NOT NULL,
  PRIMARY KEY (key, version)
) STRICT;

-- ----- Later features, reserved so their migrations stay additive -----

-- Plans: local, revisioned, undo.
CREATE TABLE plans (
  id         INTEGER PRIMARY KEY,
  title      TEXT NOT NULL,
  anchor_key TEXT,                            -- the issue/ticket the plan is about
  snapshot   TEXT NOT NULL CHECK (json_valid(snapshot)),   -- current steps
  rev        INTEGER NOT NULL
) STRICT;

CREATE TABLE plan_revisions (
  plan   INTEGER NOT NULL REFERENCES plans (id) ON DELETE CASCADE,
  number INTEGER NOT NULL,
  author TEXT NOT NULL,                       -- 'user' or a session id
  ops    TEXT NOT NULL CHECK (json_valid(ops)),
  at     INTEGER NOT NULL,
  PRIMARY KEY (plan, number)
) STRICT;

-- Review drafts and viewed files.
CREATE TABLE drafts (
  id         INTEGER PRIMARY KEY,
  key        TEXT NOT NULL,
  path       TEXT NOT NULL,
  side       TEXT CHECK (side IN ('old','new')),
  start_line INTEGER,
  end_line   INTEGER,
  body       TEXT NOT NULL,
  target     TEXT NOT NULL CHECK (target IN ('review','agent')),
  commit_sha TEXT,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
) STRICT;

CREATE TABLE viewed_files (
  key     TEXT NOT NULL,
  path    TEXT NOT NULL,
  version TEXT NOT NULL,                      -- the file's sha when viewed
  at      INTEGER NOT NULL,
  PRIMARY KEY (key, path)
) STRICT;

-- Agent sessions: the agent keeps its own transcript; we keep what the app needs.
CREATE TABLE sessions (
  id              TEXT PRIMARY KEY,           -- item:<key>, task:<id>, free:<ms>
  agent           TEXT NOT NULL,
  agent_session   TEXT,                       -- the agent's own session id (resume)
  cwd             TEXT,
  title           TEXT,
  target_key      TEXT,
  base            TEXT,                       -- fork point of the worktree
  done_at         INTEGER,
  unread          INTEGER NOT NULL DEFAULT 0 CHECK (unread IN (0,1)),
  last_message_at INTEGER,
  created_at      INTEGER NOT NULL,
  rev             INTEGER NOT NULL
) STRICT;

CREATE TABLE session_links (
  session TEXT NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
  key     TEXT NOT NULL,
  how     TEXT NOT NULL,                      -- opened, pushed, linked by hand
  PRIMARY KEY (session, key)
) STRICT;

-- ----- LLM: bring your own key, continuous improvement (all local) -----

-- Every prompt ever used, per role. Shipped defaults and what was learned here are separate layers.
CREATE TABLE prompt_versions (
  id          INTEGER PRIMARY KEY,
  role        TEXT NOT NULL CHECK (role IN ('brief','suggestion','next_prompt','proposer','judge')),
  layer       TEXT NOT NULL CHECK (layer IN ('default','learned')),
  base        INTEGER REFERENCES prompt_versions (id),   -- the default a learned layer applies to
  text        TEXT NOT NULL,
  origin      TEXT NOT NULL,                  -- 'shipped 1.2.0', 'proposed by <model>', 'edited by user'
  created_at  INTEGER NOT NULL,
  promoted_at INTEGER,
  retired_at  INTEGER
) STRICT;
CREATE UNIQUE INDEX prompt_active ON prompt_versions (role, layer)
  WHERE promoted_at IS NOT NULL AND retired_at IS NULL;   -- one active version per role and layer

-- Prices per endpoint and model, with history: a stored cost can always be explained.
-- Sources: the endpoint itself (LiteLLM /model/info carries custom company prices), the user's
-- configuration, or defaults shipped with the app. A new price is a new row, never an update.
CREATE TABLE prices (
  id                INTEGER PRIMARY KEY,
  endpoint          TEXT NOT NULL,            -- endpoint id from settings: 'anthropic', 'acme-litellm', 'ollama'
  model             TEXT NOT NULL,            -- as the endpoint names it
  input_per_mtok    INTEGER NOT NULL,         -- micro-dollars per million input tokens
  output_per_mtok   INTEGER NOT NULL,
  cached_per_mtok   INTEGER,                  -- cached input tokens, when the provider bills them apart
  source            TEXT NOT NULL CHECK (source IN ('endpoint','user','shipped')),
  valid_from        INTEGER NOT NULL
) STRICT;
CREATE INDEX prices_lookup ON prices (endpoint, model, valid_from DESC);

-- Every model call, one row per attempt, failures and retries included: nothing that costs
-- money goes unrecorded. Briefs, suggestions, next prompts, proposals, judging and evaluation runs
-- all land here.
CREATE TABLE llm_calls (
  id             INTEGER PRIMARY KEY,
  role           TEXT NOT NULL CHECK (role IN ('brief','suggestion','next_prompt','proposer','judge')),
  purpose        TEXT NOT NULL CHECK (purpose IN ('live','eval','proposal','preview','retry')),
  key            TEXT,                        -- the item, when there is one
  eval_run       INTEGER REFERENCES eval_runs (id) ON DELETE SET NULL,   -- when part of an evaluation
  prompt_version INTEGER NOT NULL REFERENCES prompt_versions (id),
  endpoint       TEXT NOT NULL,
  provider       TEXT NOT NULL,               -- anthropic, openai, gemini, openai_compatible, claude_cli…
  model          TEXT NOT NULL,
  attempt        INTEGER NOT NULL DEFAULT 1,  -- retries are separate rows with attempt > 1
  status         TEXT NOT NULL CHECK (status IN ('ok','error','invalid_output','timeout','cancelled')),
  error          TEXT,
  input_hash     TEXT NOT NULL,               -- same input + prompt + model: reuse instead of a new call
  output         TEXT CHECK (output IS NULL OR json_valid(output)),
  tokens_in      INTEGER,
  tokens_cached  INTEGER,
  tokens_out     INTEGER,
  cost_micros    INTEGER,                     -- computed once at call time, never recomputed
  cost_source    TEXT NOT NULL CHECK (cost_source IN ('provider','price','unknown')),  -- 'unknown': no price known yet, shown as such
  price          INTEGER REFERENCES prices (id),                         -- the price used, when cost_source = 'price'
  latency_ms     INTEGER,
  at             INTEGER NOT NULL
) STRICT;
CREATE INDEX llm_calls_key   ON llm_calls (key, role, at DESC);
CREATE INDEX llm_calls_spend ON llm_calls (at, role, endpoint);          -- spend per day, role, endpoint; budgets
CREATE INDEX llm_calls_reuse ON llm_calls (input_hash, prompt_version, model) WHERE status = 'ok';

-- What you did with an output.
CREATE TABLE outcomes (
  id     INTEGER PRIMARY KEY,
  call   INTEGER NOT NULL REFERENCES llm_calls (id) ON DELETE CASCADE,
  kind   TEXT NOT NULL CHECK (kind IN ('accepted','edited','ignored','corrected','thumb_up','thumb_down')),
  detail TEXT,                                -- the edited text, the corrected care, a comment
  at     INTEGER NOT NULL
) STRICT;
CREATE INDEX outcomes_call ON outcomes (call);

-- The evaluation set, built from corrections and edits. The input is frozen: the item changes,
-- the case must not.
CREATE TABLE eval_cases (
  id          INTEGER PRIMARY KEY,
  role        TEXT NOT NULL,
  input       TEXT NOT NULL CHECK (json_valid(input)),     -- the prompt's input as it was
  expected    TEXT NOT NULL CHECK (json_valid(expected)),  -- what the user said was right
  from_call   INTEGER REFERENCES llm_calls (id) ON DELETE SET NULL,
  created_at  INTEGER NOT NULL,
  active      INTEGER NOT NULL DEFAULT 1 CHECK (active IN (0,1))
) STRICT;
CREATE INDEX eval_cases_role ON eval_cases (role) WHERE active = 1;

-- One evaluation of a prompt version on the set.
CREATE TABLE eval_runs (
  id             INTEGER PRIMARY KEY,
  prompt_version INTEGER NOT NULL REFERENCES prompt_versions (id) ON DELETE CASCADE,
  provider       TEXT NOT NULL,
  model          TEXT NOT NULL,
  cases          INTEGER NOT NULL,
  agreement      REAL NOT NULL,               -- 0..1: share of cases matching the expected answer
  cost_micros    INTEGER NOT NULL,            -- sum of its llm_calls (eval_run = this id)
  at             INTEGER NOT NULL
) STRICT;

CREATE TABLE eval_results (
  run    INTEGER NOT NULL REFERENCES eval_runs (id) ON DELETE CASCADE,
  "case" INTEGER NOT NULL REFERENCES eval_cases (id) ON DELETE CASCADE,
  passed INTEGER NOT NULL CHECK (passed IN (0,1)),
  call   INTEGER REFERENCES llm_calls (id) ON DELETE SET NULL,   -- the call that produced the answer
  PRIMARY KEY (run, "case")
) STRICT;
