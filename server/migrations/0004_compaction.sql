-- Compaction: what the agent sees when a branch no longer fits the model's
-- context window.
--
-- The context window is how many tokens a model can hold at once — its prompt
-- plus its answer. Nothing in the stack knows it: the provider's model list
-- carries ids only, and rig's catalogue knows the Claude models and a few
-- Ollama ones but not the model this app talks to. So the catalogue carries
-- it, and the desktop app asks the server for it.
ALTER TABLE models ADD COLUMN context_window INT;

-- A summary is what the agent is given in place of the turns it covers.
--
-- It is derived from those turns rather than being one of them: the turns
-- stay in the tree, and the summary is only the agent's view of them. The
-- transcript is unchanged by it.
--
-- `upto_turn_id` is the last turn the summary covers. A summary covers a
-- prefix of a branch, and a prefix is named by its last turn — every turn
-- has one parent, so a turn and the path to it are the same thing. A summary
-- is therefore valid for every branch that passes through that turn, and for
-- no other.
CREATE TABLE summaries (
    id              TEXT PRIMARY KEY,
    conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    upto_turn_id    TEXT NOT NULL REFERENCES turns(id) ON DELETE CASCADE,
    text            TEXT NOT NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (conversation_id, upto_turn_id)
);

CREATE INDEX summaries_conversation_idx ON summaries (conversation_id);

-- The windows of the models the catalogue ships with. A model added later
-- carries no window until it is given one, and the app then assumes a
-- conservative one rather than none.
--
-- The last of these is the model this deployment serves; its window was
-- measured against it rather than looked up.
UPDATE models SET context_window = 131072 WHERE id = 'gpt-oss:20b';
UPDATE models SET context_window = 32768  WHERE id = 'qwen3:32b';
UPDATE models SET context_window = 262144 WHERE id = 'qwen3.8-27b-02';
