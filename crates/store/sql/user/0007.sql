-- User data, seventh migration: sessions working in git. Builds on the third (sessions).

-- Where a session works in git: a worktree Gargouille created for it (removed with it: never the
-- user's clone), or a clone itself (left alone). Deleted with its session.
CREATE TABLE session_worktrees (
  session    INTEGER PRIMARY KEY REFERENCES sessions (id) ON DELETE CASCADE,
  path       TEXT NOT NULL,                                -- where the session works, absolute: its folder
  clone      TEXT NOT NULL,                                -- the clone it is a worktree of, absolute
  branch     TEXT,                                         -- the branch Gargouille created for it
  created    INTEGER NOT NULL CHECK (created IN (0,1)),    -- Gargouille created the worktree
  connection TEXT NOT NULL,                                -- whose token Gargouille's git uses, whose source looks up and opens changes
  repository TEXT NOT NULL,                                -- at the source: acme/widget
  CHECK ((created = 1) = (path <> clone))
) STRICT;

-- Pull and merge requests linked to a session, or offered for linking at the end of a turn: never
-- linked without the user. One dismissed is not offered again. Deleted with its session.
CREATE TABLE session_links (
  session INTEGER NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
  item    TEXT NOT NULL,                                                          -- an item key
  state   TEXT NOT NULL CHECK (state IN ('suggested','linked','dismissed')),
  found   TEXT NOT NULL CHECK (found IN ('tool_call','pushed','opened','user')),  -- how it came
  at      INTEGER NOT NULL,                                                       -- when it was found, or linked by the user
  PRIMARY KEY (session, item)
) STRICT, WITHOUT ROWID;
