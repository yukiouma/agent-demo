-- The system prompt a conversation holds.
--
-- A blank prompt is not a state the domain has: it means "unset", and the
-- server resolves it to the default. The literal here is the same one as
-- `DEFAULT_SYSTEM_PROMPT` in `server/src/routes/conversations.rs`; the server
-- always sends the prompt explicitly, so this default is the safety net for
-- rows written by anything other than the API.

ALTER TABLE conversations
    ALTER COLUMN system_prompt SET DEFAULT 'You are a helpful assistant';

-- Conversations created before the default existed hold a blank prompt. Give
-- them the default too, so every conversation has one. The turns keep the
-- snapshot they were made with: those turns really were run without one.
UPDATE conversations
    SET system_prompt = 'You are a helpful assistant'
    WHERE system_prompt = '';
