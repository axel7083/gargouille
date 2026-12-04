-- User data, sixth migration: background work (ACP v2). Builds on the third to fifth (sessions,
-- their transcripts, prompts and sub-agents). Run with foreign keys off (the transcript's table
-- is rebuilt), checked before it commits.

-- The work a session runs independently of its foreground work, as its agent last listed it: the
-- latest list only, not its history. NULL: not reported (or not known any more: its activity was
-- forgotten), which never says that nothing runs; '[]': nothing runs.
ALTER TABLE sessions ADD COLUMN background TEXT CHECK (background IS NULL OR (json_valid(background) AND json_type(background) = 'array'));

-- `session_entries.kind` gains 'terminal' (a terminal of the agent's, its output kept apart).
-- SQLite cannot change a CHECK in place: the table is rebuilt, its rows kept, and its indexes
-- made again. The tables naming it (tool bodies, prompt blocks) name the new one once it is
-- renamed.
CREATE TABLE session_entries_0006 (
  session    INTEGER NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
  seq        INTEGER NOT NULL,                 -- its place in the session, from 1
  kind       TEXT NOT NULL CHECK (kind IN ('message','tool_call','plan','permission','question','notice','compaction','session_message','terminal')),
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
INSERT INTO session_entries_0006 (session, seq, kind, ref, role, text, content, at, updated_at, waiting)
  SELECT session, seq, kind, ref, role, text, content, at, updated_at, waiting FROM session_entries;
DROP TABLE session_entries;
ALTER TABLE session_entries_0006 RENAME TO session_entries;
CREATE INDEX session_entries_ref ON session_entries (session, kind, ref, seq DESC);
CREATE INDEX session_entries_kind ON session_entries (session, kind, seq DESC);
CREATE INDEX session_entries_waiting ON session_entries (session, seq) WHERE waiting = 1;

-- A terminal's output: its last bytes only (the store keeps a bounded tail, dropping the oldest),
-- in pieces appended in order, each what one write appended. Lists and windows never read it: the
-- terminal's entry says how much is kept and how much was dropped; it is read on demand.
CREATE TABLE session_terminal_output (
  session INTEGER NOT NULL,
  seq     INTEGER NOT NULL,                    -- the terminal's entry
  idx     INTEGER NOT NULL CHECK (idx >= 0),   -- its place in the output, increasing
  data    BLOB NOT NULL,                       -- bytes, as the process wrote them
  PRIMARY KEY (session, seq, idx),
  FOREIGN KEY (session, seq) REFERENCES session_entries (session, seq) ON DELETE CASCADE
) STRICT;
