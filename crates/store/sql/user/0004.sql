-- User data, fourth migration: what the user's prompts held beyond their text. Builds on the
-- third (sessions and their transcripts).

-- A user's prompt's blocks, in order, when it held more than one text block: its message entry
-- keeps its text blocks joined, and these rows each block. Images, audio and embedded resources
-- are described here (MIME type, size, URI) without their payload, so reading a transcript or a
-- window of it never reads one: a payload is read on demand, block by block.
CREATE TABLE session_prompt_blocks (
  session     INTEGER NOT NULL,
  seq         INTEGER NOT NULL,                -- the message entry
  idx         INTEGER NOT NULL CHECK (idx >= 0),  -- its place in the prompt, from 0
  kind        TEXT NOT NULL CHECK (kind IN ('text','resource_link','image','audio','resource')),
  text        TEXT,                            -- a text block, whole
  uri         TEXT,                            -- a link's, a resource's, an image's when it has one
  name        TEXT,                            -- a link's
  title       TEXT,                            -- a link's
  description TEXT,                            -- a link's
  mime_type   TEXT,
  size        INTEGER CHECK (size IS NULL OR size >= 0),  -- a link's size, as given
  resource    TEXT CHECK (resource IN ('text','blob')),   -- what an embedded resource holds
  payload     INTEGER REFERENCES prompt_payloads (id),    -- an image's, audio's or resource's bytes
  bytes       INTEGER CHECK (bytes IS NULL OR bytes >= 0),  -- the payload's size
  PRIMARY KEY (session, seq, idx),
  FOREIGN KEY (session, seq) REFERENCES session_entries (session, seq) ON DELETE CASCADE,
  CHECK ((kind = 'text') = (text IS NOT NULL)),
  CHECK ((kind IN ('image','audio','resource')) = (payload IS NOT NULL AND bytes IS NOT NULL)),
  CHECK ((kind = 'resource') = (resource IS NOT NULL)),
  CHECK (kind NOT IN ('image','audio') OR mime_type IS NOT NULL),
  CHECK (kind NOT IN ('resource_link','resource') OR uri IS NOT NULL),
  CHECK ((kind = 'resource_link') = (name IS NOT NULL))
) STRICT;
-- Whether a payload is still used, when a block goes.
CREATE INDEX session_prompt_blocks_payload ON session_prompt_blocks (payload) WHERE payload IS NOT NULL;

-- The payloads of prompts' blocks, by content: the same image pasted twice, in one session or
-- several, is stored once. Gone with the last block using it.
CREATE TABLE prompt_payloads (
  id   INTEGER PRIMARY KEY,
  hash BLOB NOT NULL UNIQUE CHECK (length(hash) = 32),  -- SHA-256 of data
  data BLOB NOT NULL
) STRICT;

-- A block deleted (its session deleted: entries and blocks cascade) frees its payload once no
-- other block uses it.
CREATE TRIGGER prompt_payloads_unused AFTER DELETE ON session_prompt_blocks
WHEN old.payload IS NOT NULL
 AND NOT EXISTS (SELECT 1 FROM session_prompt_blocks WHERE payload = old.payload)
BEGIN
  DELETE FROM prompt_payloads WHERE id = old.payload;
END;
