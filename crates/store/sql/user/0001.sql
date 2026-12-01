-- User data, first migration. Authoritative: never wiped; later changes are new numbered files.
-- A table arrives with the feature that uses it, in its own migration.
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
