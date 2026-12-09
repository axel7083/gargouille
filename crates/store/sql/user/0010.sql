-- User data, tenth migration: briefs (what the rules found of an item that needs the user, and
-- what the `brief` role's model wrote of it) and what the user did with them. Append-only: a new
-- brief of an item is added when it changes, the earlier ones stay (with their outcomes).

CREATE TABLE briefs (
  id             INTEGER PRIMARY KEY,
  item           TEXT NOT NULL,                  -- the item's key (the cache may be rebuilt: no reference)
  version        INTEGER NOT NULL,               -- the item's update time it was written for (Unix ms)
  fingerprint    TEXT NOT NULL,                  -- of what it was asked from: the same, no new brief
  rule           TEXT,                           -- what the rules found; NULL: nothing
  grp            TEXT CHECK (grp IN ('needs_you','handled','fyi')), -- where it puts the item; NULL: no say
  actions        TEXT NOT NULL,                  -- JSON: the suggested actions, as the source offered them
  title          TEXT,                           -- the model's, once guarded; NULL: the rules' alone
  body           TEXT,
  why            TEXT,
  prompt_version TEXT,                           -- what the model was asked with
  provider       TEXT,                           -- its id in providers.toml
  model          TEXT,
  call           INTEGER,                        -- llm_calls.call: what it cost
  failure        TEXT CHECK (failure IN ('guard','call','budget')), -- why the model's text is not here
  rejected       TEXT,                           -- what the guard or the call said, never a key
  at             INTEGER NOT NULL                -- when it was written (Unix ms)
) STRICT;
CREATE INDEX briefs_item ON briefs (item, id);

-- What the user did with a brief: clicked a suggested action, rated it, moved its item elsewhere,
-- or let it be until a newer one replaced it.
CREATE TABLE outcomes (
  id     INTEGER PRIMARY KEY,
  brief  INTEGER NOT NULL REFERENCES briefs (id),
  kind   TEXT NOT NULL CHECK (kind IN ('accepted','edited','ignored','corrected','up','down')),
  detail TEXT,                                   -- the action, the group moved to
  at     INTEGER NOT NULL
) STRICT;
CREATE INDEX outcomes_brief ON outcomes (brief);
