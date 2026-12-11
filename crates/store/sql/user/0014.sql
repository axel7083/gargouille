-- User data, fourteenth migration: the comments the user folded or opened, per item. A comment
-- has no id of its own across sources: it is known by who wrote it and when. Without a row, a
-- bot's comment starts folded, anyone else's open.

CREATE TABLE comment_folds (
  item   TEXT    NOT NULL,                       -- the item's key (the cache may be rebuilt: no reference)
  author TEXT    NOT NULL,                       -- who wrote the comment
  at     INTEGER NOT NULL,                       -- when it was written, Unix ms
  folded INTEGER NOT NULL CHECK (folded IN (0, 1)),
  PRIMARY KEY (item, author, at)
) STRICT;
