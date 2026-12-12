-- User data, seventeenth migration: what the user did on an item, kept in the sessions about it.
-- Builds on the third to sixth (sessions and their transcripts) and the seventh (their links). Run
-- with foreign keys off (the transcript's table is rebuilt), checked before it commits.

-- `session_entries.kind` gains 'item_event' (the user approved, merged, commented… an item the
-- session is about or links: told to its agent with the user's next prompt). SQLite cannot change
-- a CHECK in place: the table is rebuilt, its rows kept, and its indexes made again. The tables
-- naming it (tool bodies, prompt blocks, terminal output) name the new one once it is renamed.
CREATE TABLE session_entries_0017 (
  session    INTEGER NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
  seq        INTEGER NOT NULL,                 -- its place in the session, from 1
  kind       TEXT NOT NULL CHECK (kind IN ('message','tool_call','plan','permission','question','notice','compaction','session_message','terminal','item_event')),
  ref        TEXT,                             -- what later updates name: a message, tool call, plan, request, compaction or terminal id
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
INSERT INTO session_entries_0017 (session, seq, kind, ref, role, text, content, at, updated_at, waiting)
  SELECT session, seq, kind, ref, role, text, content, at, updated_at, waiting FROM session_entries;
DROP TABLE session_entries;
ALTER TABLE session_entries_0017 RENAME TO session_entries;
CREATE INDEX session_entries_ref ON session_entries (session, kind, ref, seq DESC);
CREATE INDEX session_entries_kind ON session_entries (session, kind, seq DESC);
CREATE INDEX session_entries_waiting ON session_entries (session, seq) WHERE waiting = 1;

-- The sessions linking an item, found without a scan: those told what the user did on it.
CREATE INDEX session_links_item ON session_links (item, session) WHERE state = 'linked';
