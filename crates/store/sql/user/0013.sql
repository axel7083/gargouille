-- User data, thirteenth migration: how many calls for a brief failed in a row (no answer), asked
-- from the same; the engine waits longer before each new try. 0 once the model answered.

ALTER TABLE briefs ADD COLUMN call_failures INTEGER NOT NULL DEFAULT 0 CHECK (call_failures >= 0);
