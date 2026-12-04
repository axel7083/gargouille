-- User data, fifth migration: sub-agents' sessions, and messages between sessions. Builds on the
-- third and fourth (sessions, their transcripts and prompts). Run with foreign keys off (the
-- transcript's table is rebuilt), checked before it commits.

-- A sub-agent's session is a session with a parent: the session that announced it, for good. It
-- goes with its parent (deleted with it); lists show sessions without one. Its row keeps the latest
-- of what its parent says about it, not its history. Its folder and additional directories are
-- the effective ones: those its parent told (`subagent_cwd`, `subagent_directories`), else its
-- parent's.
ALTER TABLE sessions ADD COLUMN parent INTEGER REFERENCES sessions (id) ON DELETE CASCADE;
ALTER TABLE sessions ADD COLUMN subagent_title TEXT;                 -- the parent's name for it
ALTER TABLE sessions ADD COLUMN subagent_description TEXT;           -- the parent's description of its role
ALTER TABLE sessions ADD COLUMN subagent_cwd TEXT;                   -- as told; NULL: its parent's
ALTER TABLE sessions ADD COLUMN subagent_directories TEXT CHECK (subagent_directories IS NULL OR (json_valid(subagent_directories) AND json_type(subagent_directories) = 'array'));  -- as told; NULL: its parent's
ALTER TABLE sessions ADD COLUMN subagent_cancel INTEGER CHECK (subagent_cancel IN (0,1) AND (parent IS NULL) = (subagent_cancel IS NULL));  -- it may be cancelled, as last told
ALTER TABLE sessions ADD COLUMN subagent_state TEXT CHECK (subagent_state IS NULL OR json_valid(subagent_state));  -- its work state (JSON); NULL: never told

-- Lists show sessions without a parent, newest first: no sort, no sub-agent read.
DROP INDEX sessions_updated;
CREATE INDEX sessions_updated ON sessions (updated_at DESC, id DESC) WHERE parent IS NULL;
-- A session's children, in the order they were announced; deleting a session finds its children
-- (the foreign key's cascade) without a scan.
CREATE INDEX sessions_parent ON sessions (parent, id) WHERE parent IS NOT NULL;

-- `session_entries.kind` gains 'session_message' (a message to or from another session). SQLite
-- cannot change a CHECK in place: the table is rebuilt, its rows kept, and its indexes made again.
-- The tables naming it (tool bodies, prompt blocks) name the new one once it is renamed.
CREATE TABLE session_entries_0005 (
  session    INTEGER NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
  seq        INTEGER NOT NULL,                 -- its place in the session, from 1
  kind       TEXT NOT NULL CHECK (kind IN ('message','tool_call','plan','permission','question','notice','compaction','session_message')),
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
INSERT INTO session_entries_0005 (session, seq, kind, ref, role, text, content, at, updated_at, waiting)
  SELECT session, seq, kind, ref, role, text, content, at, updated_at, waiting FROM session_entries;
DROP TABLE session_entries;
ALTER TABLE session_entries_0005 RENAME TO session_entries;
CREATE INDEX session_entries_ref ON session_entries (session, kind, ref, seq DESC);
CREATE INDEX session_entries_kind ON session_entries (session, kind, seq DESC);
CREATE INDEX session_entries_waiting ON session_entries (session, seq) WHERE waiting = 1;
