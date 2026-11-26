-- Schema for the demo agent.
--
-- The `agent_demo` database already exists and is used as-is; this migration
-- creates tables only.

CREATE TABLE users (
    id          TEXT PRIMARY KEY,
    username    TEXT NOT NULL UNIQUE,
    password    TEXT NOT NULL,               -- plain text on purpose (demo)
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE models (
    id            TEXT PRIMARY KEY,          -- 'gpt-oss:20b'
    display_name  TEXT NOT NULL,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE conversations (
    id                    TEXT PRIMARY KEY,
    owner_id              TEXT NOT NULL REFERENCES users(id),
    title                 TEXT NOT NULL DEFAULT 'New conversation',
    system_prompt         TEXT NOT NULL DEFAULT '',
    model_id              TEXT NOT NULL REFERENCES models(id),
    current_leaf_turn_id  TEXT,               -- the active branch (FK added below)
    created_at            TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at            TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE turns (
    id              TEXT PRIMARY KEY,
    conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    parent_turn_id  TEXT REFERENCES turns(id),
    role            TEXT NOT NULL CHECK (role IN ('user', 'agent')),
    system_prompt   TEXT NOT NULL,           -- snapshot taken when the turn was made
    model_id        TEXT NOT NULL REFERENCES models(id),
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE parts (
    id        TEXT PRIMARY KEY,
    turn_id   TEXT NOT NULL REFERENCES turns(id) ON DELETE CASCADE,
    ordinal   INT  NOT NULL,
    kind      TEXT NOT NULL CHECK (kind IN ('text', 'reasoning', 'tool_call', 'tool_result', 'error')),
    text      TEXT,                          -- prose kinds
    data      JSONB,                         -- structured kinds
    UNIQUE (turn_id, ordinal)
);

-- Added after `turns` exists, since it references it.
ALTER TABLE conversations
    ADD CONSTRAINT conversations_current_leaf_fk
    FOREIGN KEY (current_leaf_turn_id) REFERENCES turns(id);

CREATE INDEX turns_conversation_idx ON turns (conversation_id);
CREATE INDEX turns_parent_idx       ON turns (parent_turn_id);
CREATE INDEX parts_turn_idx         ON parts (turn_id, ordinal);

-- Seed data.

INSERT INTO users (id, username, password)
VALUES ('user-demo', 'demo', '000000')
ON CONFLICT (id) DO NOTHING;

INSERT INTO models (id, display_name)
VALUES ('gpt-oss:20b', 'GPT-OSS 20B'),
       ('qwen3:32b', 'Qwen3 32B')
ON CONFLICT (id) DO NOTHING;
