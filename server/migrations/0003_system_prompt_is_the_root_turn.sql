-- The system prompt is the root of the conversation's tree.
--
-- The prompt moves out of the conversation row and into a turn of role
-- 'system', and every other turn hangs off it, directly or through the turns
-- above. The prompt is stored once, in the place the model reads it from.

-- The role constraint gains 'system'.
ALTER TABLE turns DROP CONSTRAINT turns_role_check;
ALTER TABLE turns
    ADD CONSTRAINT turns_role_check CHECK (role IN ('user', 'agent', 'system'));

-- Every conversation gets its system turn, holding the prompt the
-- conversation row used to hold. The turn still has the prompt column at
-- this point, so it is filled from the conversation and dropped below.
INSERT INTO turns (id, conversation_id, parent_turn_id, role, system_prompt, model_id, created_at)
SELECT gen_random_uuid()::text, c.id, NULL, 'system', c.system_prompt, c.model_id, c.created_at
FROM conversations c;

INSERT INTO parts (id, turn_id, ordinal, kind, text, data)
SELECT gen_random_uuid()::text, t.id, 0, 'text', c.system_prompt, NULL
FROM conversations c
JOIN turns t ON t.conversation_id = c.id AND t.role = 'system';

-- The conversation's turns, which used to be roots of their own, now hang
-- off the system turn.
UPDATE turns t SET parent_turn_id = s.id
FROM turns s
WHERE s.conversation_id = t.conversation_id
  AND s.role = 'system'
  AND t.parent_turn_id IS NULL
  AND t.role <> 'system';

-- A conversation with no messages yet has the system turn as its leaf, so
-- that the first message continues from it.
UPDATE conversations c SET current_leaf_turn_id = s.id
FROM turns s
WHERE s.conversation_id = c.id
  AND s.role = 'system'
  AND c.current_leaf_turn_id IS NULL;

-- The prompt now lives in the tree, and nowhere else.
ALTER TABLE conversations DROP COLUMN system_prompt;
ALTER TABLE turns DROP COLUMN system_prompt;
