-- User data, fourteenth migration: the comments the user folded or opened, per item, each known
-- by its source's id. Without a row, a bot's comment starts folded, anyone else's open. A row
-- goes with its comment: when the item's details no longer have it.

-- `changes` gains 'discussion' (how the user left an item's comments; key: its item key).
-- SQLite cannot change a CHECK in place: the table is rebuilt, its rows kept.
CREATE TABLE changes_0014 (
  rev      INTEGER NOT NULL,
  entity   TEXT    NOT NULL CHECK (entity IN ('item','item_state','feed','details','connection','view','reminder','session','transcript','plan','prompt','llm_call','price','review','discussion')),
  key      TEXT    NOT NULL,
  from_seq INTEGER CHECK (from_seq IS NULL OR entity = 'transcript'),  -- the first entry changed; NULL: none did
  PRIMARY KEY (rev, entity, key)
) STRICT;
INSERT INTO changes_0014 (rev, entity, key, from_seq) SELECT rev, entity, key, from_seq FROM changes;
DROP TABLE changes;
ALTER TABLE changes_0014 RENAME TO changes;

CREATE TABLE comment_folds (
  item    TEXT    NOT NULL,                       -- the item's key (the cache may be rebuilt: no reference)
  comment TEXT    NOT NULL,                       -- the comment's id at its source
  folded  INTEGER NOT NULL CHECK (folded IN (0, 1)),
  PRIMARY KEY (item, comment)
) STRICT;
