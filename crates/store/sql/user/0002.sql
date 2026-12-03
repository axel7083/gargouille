-- User data, second migration: what the user chose for a coding agent's sessions.

-- A config option of an agent's sessions (its model, effort…) as the user last set it, applied to
-- each new session of that agent while the agent still offers it. Kept when the agent no longer
-- does: it may again.
CREATE TABLE agent_choices (
  agent     TEXT NOT NULL,                    -- its id in agents.toml
  config_id TEXT NOT NULL,                    -- the option's id, as the agent names it
  type      TEXT NOT NULL CHECK (type IN ('id','boolean')),
  value     TEXT NOT NULL,                    -- a value id; 'true' or 'false' for a boolean
  at        INTEGER NOT NULL,
  PRIMARY KEY (agent, config_id),
  CHECK (type = 'id' OR value IN ('true','false'))
) STRICT;
