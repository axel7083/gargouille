-- User data, eighteenth migration: which item events the agent was told. Builds on the
-- seventeenth (what the user did on an item, an entry of the sessions about it).
--
-- An item event (`session_entries.kind = 'item_event'`) is told to the session's agent with the
-- user's next prompt, and counts as told once the agent took that prompt: `told` 0 until then,
-- 1 after. A prompt that failed, or that the agent refused, leaves it to tell with the next one,
-- also after a restart. NULL for every other entry, which has nothing to tell.
ALTER TABLE session_entries ADD COLUMN told INTEGER
  CHECK (told IS NULL OR (kind = 'item_event' AND told IN (0, 1)));

-- Until now an event counted as told once a user's message followed it: kept so.
UPDATE session_entries SET told = (seq < coalesce((
    SELECT max(seq) FROM session_entries AS message
    WHERE message.session = session_entries.session AND message.kind = 'message' AND message.role = 'user'), 0))
  WHERE kind = 'item_event';

-- The events still to tell, without reading those told.
CREATE INDEX session_entries_untold ON session_entries (session, seq) WHERE told = 0;
