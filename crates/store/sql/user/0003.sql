-- User data, third migration: sessions with coding agents and their transcripts. Gargouille keeps
-- them itself: nothing depends on an agent replaying a session.

-- `changes` gains 'transcript' (a session's entries); 'session' is a session's row. SQLite cannot
-- change a CHECK in place: the table is rebuilt, its rows kept. A transcript's change says from
-- which entry on its entries changed (`from_seq`), so an open transcript reads only those again.
CREATE TABLE changes_0003 (
  rev      INTEGER NOT NULL,
  entity   TEXT    NOT NULL CHECK (entity IN ('item','item_state','feed','details','connection','view','reminder','session','transcript','plan','prompt','llm_call','price')),
  key      TEXT    NOT NULL,
  from_seq INTEGER CHECK (from_seq IS NULL OR entity = 'transcript'),  -- the first entry changed; NULL: none did
  PRIMARY KEY (rev, entity, key)
) STRICT;
INSERT INTO changes_0003 (rev, entity, key) SELECT rev, entity, key FROM changes;
DROP TABLE changes;
ALTER TABLE changes_0003 RENAME TO changes;

-- A session with an agent. Lists filter and sort on its columns.
CREATE TABLE sessions (
  id                     INTEGER PRIMARY KEY AUTOINCREMENT,  -- never reused: a deleted session's id stays its own
  agent                  TEXT NOT NULL,                      -- its id in agents.toml
  agent_session          TEXT NOT NULL,                      -- the agent's ACP session id
  folder                 TEXT NOT NULL,                      -- absolute
  additional_directories TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(additional_directories) AND json_type(additional_directories) = 'array'),  -- absolute paths, in order
  about_kind             TEXT CHECK (about_kind IN ('item')),  -- room for tasks
  about                  TEXT,                               -- an item key
  title                  TEXT,                               -- the user's, when renamed
  agent_title            TEXT,                               -- the agent's (session_info_update, session/list)
  created_at             INTEGER NOT NULL,
  updated_at             INTEGER NOT NULL,
  last_message_at        INTEGER,
  done_at                INTEGER,
  unread                 INTEGER NOT NULL DEFAULT 0 CHECK (unread IN (0,1)),
  system_prompt          TEXT CHECK (system_prompt IS NULL OR trim(system_prompt) <> ''),
  system_prompt_sent     TEXT CHECK (system_prompt_sent IN ('acp','prompt')),  -- how it reached the agent, once it did
  status                 TEXT NOT NULL CHECK (status IN ('open','detached','closed')),
  -- The latest of what the agent tells about the session, not its history.
  usage_used             INTEGER,
  usage_size             INTEGER,
  cost_amount            REAL,
  cost_currency          TEXT,
  config_options         TEXT CHECK (config_options IS NULL OR json_valid(config_options)),
  commands               TEXT CHECK (commands IS NULL OR json_valid(commands)),
  rev                    INTEGER NOT NULL,
  UNIQUE (agent, agent_session),
  CHECK ((about_kind IS NULL) = (about IS NULL)),
  CHECK ((usage_used IS NULL) = (usage_size IS NULL)),
  CHECK ((cost_amount IS NULL) = (cost_currency IS NULL))
) STRICT;
-- Lists sort by both, newest first: no sort step.
CREATE INDEX sessions_updated ON sessions (updated_at DESC, id DESC);
CREATE INDEX sessions_about   ON sessions (about) WHERE about IS NOT NULL;

-- A session's transcript, in order: its updates folded into entries. A message is one entry
-- growing with its chunks; a tool call, a plan, a compaction one entry patched; a permission
-- request or a question one entry, with its answer and how it closed: a permission keeps its tool
-- call's id and only what it asked beyond the tool call's entry, joined back when read. A tool
-- call's content and raw input, possibly large, are its body (`session_tool_bodies`).
CREATE TABLE session_entries (
  session    INTEGER NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
  seq        INTEGER NOT NULL,                 -- its place in the session, from 1
  kind       TEXT NOT NULL CHECK (kind IN ('message','tool_call','plan','permission','question','notice','compaction')),
  ref        TEXT,                             -- what later updates name: a message, tool call, plan, request or compaction id
  role       TEXT CHECK (role IN ('user','agent','thought')),
  text       TEXT,                             -- a message's text
  content    TEXT CHECK (content IS NULL OR json_valid(content)),  -- any other entry, whole (JSON)
  at         INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  waiting    INTEGER NOT NULL DEFAULT 0 CHECK (waiting IN (0,1)),  -- a request not closed yet
  PRIMARY KEY (session, seq),
  CHECK ((kind = 'message') = (role IS NOT NULL AND text IS NOT NULL AND content IS NULL)),
  CHECK (kind = 'message' OR content IS NOT NULL),
  CHECK (waiting = 0 OR kind IN ('permission','question'))
) STRICT;
-- The latest entry named `ref` (a tool call, a plan, a request patched): found without a sort.
CREATE INDEX session_entries_ref ON session_entries (session, kind, ref, seq DESC);
-- The last message (a chunk continuing it), whatever came since.
CREATE INDEX session_entries_kind ON session_entries (session, kind, seq DESC);
-- Requests still waiting, closed on start: never a scan of every transcript.
CREATE INDEX session_entries_waiting ON session_entries (session, seq) WHERE waiting = 1;

-- A tool call's body: what it produced or proposes and its raw input, possibly large. Lists and
-- windows read the entry without it (its size only); a patch that does not change it leaves it.
CREATE TABLE session_tool_bodies (
  session   INTEGER NOT NULL,
  seq       INTEGER NOT NULL,
  bytes     INTEGER GENERATED ALWAYS AS (coalesce(octet_length(content), 0) + coalesce(octet_length(raw_input), 0)) STORED,
  content   TEXT CHECK (content IS NULL OR json_valid(content)),  -- JSON, replaced whole
  raw_input TEXT,                                                 -- compact JSON text, replaced whole
  PRIMARY KEY (session, seq),
  FOREIGN KEY (session, seq) REFERENCES session_entries (session, seq) ON DELETE CASCADE
) STRICT;
