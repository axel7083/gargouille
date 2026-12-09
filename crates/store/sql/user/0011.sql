-- User data, eleventh migration: code review. The line comments the user is writing on a pull or
-- merge request, kept until the review is submitted or discarded, and the files they marked
-- viewed.

-- `changes` gains 'review' (a pull or merge request's drafts or viewed files; key: its item key).
-- SQLite cannot change a CHECK in place: the table is rebuilt, its rows kept.
CREATE TABLE changes_0011 (
  rev      INTEGER NOT NULL,
  entity   TEXT    NOT NULL CHECK (entity IN ('item','item_state','feed','details','connection','view','reminder','session','transcript','plan','prompt','llm_call','price','review')),
  key      TEXT    NOT NULL,
  from_seq INTEGER CHECK (from_seq IS NULL OR entity = 'transcript'),  -- the first entry changed; NULL: none did
  PRIMARY KEY (rev, entity, key)
) STRICT;
INSERT INTO changes_0011 (rev, entity, key, from_seq) SELECT rev, entity, key, from_seq FROM changes;
DROP TABLE changes;
ALTER TABLE changes_0011 RENAME TO changes;

-- A line comment not sent yet: part of the review the user is writing.
CREATE TABLE review_drafts (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,            -- never reused: a deleted draft's id stays its own
  item       TEXT NOT NULL,                                -- the item's key (the cache may be rebuilt: no reference)
  path       TEXT NOT NULL,                                -- the file
  side       TEXT NOT NULL CHECK (side IN ('old','new')),  -- which side of the diff
  start_line INTEGER CHECK (start_line IS NULL OR (start_line >= 1 AND start_line <= line)),  -- the first line, when it spans several
  line       INTEGER NOT NULL CHECK (line >= 1),           -- the last (or only) line, from 1
  body       TEXT NOT NULL,
  created_at INTEGER NOT NULL,                             -- Unix ms
  updated_at INTEGER NOT NULL
) STRICT;
CREATE INDEX review_drafts_item ON review_drafts (item, id);

-- A file the user marked viewed, in the version they saw: once its change differs, it is not.
CREATE TABLE review_viewed (
  item    TEXT NOT NULL,
  path    TEXT NOT NULL,
  version TEXT NOT NULL,                                   -- what identifies the change seen (its patch's fingerprint)
  at      INTEGER NOT NULL,
  PRIMARY KEY (item, path)
) STRICT;
