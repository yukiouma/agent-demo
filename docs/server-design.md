# Server Design: Conversations on a Turn Tree

A portable specification of the conversation server's data model, use cases, and
behaviour. It is written to be handed to an agent building the same kind of
feature in another project.

**Scope.** This covers `models`, `conversations`, `turns`, `parts` and
`summaries`. The other project is assumed to already have user management and
authentication; where this document mentions a user, it means the authenticated
principal, and `owner_id` should be pointed at that project's own users table.

---

## 1. The idea in one paragraph

A conversation is not a list of messages. It is a **tree of turns**, rooted at a
system turn that holds the conversation's system prompt. Each turn holds an
ordered list of **parts** — the text, reasoning, tool calls and tool results it
consists of. A conversation points at exactly one leaf turn, and that pointer
names the **active branch**: the root-to-leaf path that new messages continue
from and that the agent is shown. Forking adds a **sibling** turn to an existing
turn, creating a second branch that shares everything above it. When a branch
outgrows the model's context window, the **agent's view** of that branch is
shortened by replacing its older turns with a **summary** — the turns
themselves are never touched.

---

## 2. Data model

### 2.1 Entities

| Entity | What it is |
|---|---|
| **Conversation** | A named, owned thread of turns. One entry in the sidebar. |
| **Turn** | One node in the conversation's tree: the system prompt, a single user input, or one complete agent reply. |
| **Part** | An ordered component of a turn — reasoning, text, a tool call, or a tool result. A turn is read as a whole set of parts. |
| **Summary** | The agent's account of the turns below a point on a branch, given to it in place of those turns. Derived from those turns, not one of them. |
| **Model** | An entry in the catalogue of models the app offers. |

### 2.2 Relationships

```
conversation ──< turn ──< part
     │            ▲ │
     │            │ └── parent_turn_id  (self-reference; the tree)
     │            └─── model_id
     ├── current_leaf_turn_id ──┘        (the active branch)
     ├──< summary ── upto_turn_id ──┘     (covers a prefix of a branch)
     └── model_id
```

- A conversation owns a tree of turns. Every turn has one `parent_turn_id`
  except the system turn, which has none.
- A turn owns an ordered list of parts.
- A conversation points at the leaf of its active branch.
- A summary covers a prefix of a branch and is keyed by the last turn of that
  prefix.

### 2.3 The tree

```
system (the prompt)
├── user
│   └── agent
│       ├── user          ← fork: a second user turn, sibling of the first
│       │   └── agent
│       └── user
└── user
```

Rules:

- **The system turn is the root.** Every conversation has exactly one turn of
  role `system`, holding the prompt as its single text part. Every other turn
  hangs off it.
- **Roles alternate strictly** `user → agent → user → agent`. A fork creates
  the new user turn as a **sibling** of the turn it forks from, so it shares
  everything above it, and the forked turn and its reply leave the branch.
- **The first message cannot be forked.** Its branch point would be the system
  turn, which is a setting rather than something shown in the transcript, so
  there would be no way back to the branch the user left.
- **Exactly one branch is active at a time**, named by the conversation's
  `current_leaf_turn_id`.

### 2.4 Summary validity

A summary covers a *prefix* of a branch, and a prefix is named by its last
turn — every turn has one parent, so a turn and the path to it are the same
thing. Therefore:

- A summary is valid for every branch that **passes through** the turn it
  covers, and for no other.
- A fork made **below** a summary's cut inherits the summary.
- A fork made **above** it does not.

---

## 3. Database schema

Postgres. Apply with `sqlx::migrate!` at startup, or the equivalent. The
migrations create **tables only** — the database itself is assumed to exist.

### 3.1 The effective schema

```sql
CREATE TABLE users (                    -- NOT part of this spec; adapt to the host project
    id          TEXT PRIMARY KEY,
    username    TEXT NOT NULL UNIQUE,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE models (
    id             TEXT PRIMARY KEY,        -- the id sent to the LLM endpoint, e.g. 'gpt-oss:20b'
    display_name   TEXT NOT NULL,
    context_window INT,                     -- tokens the model holds at once; NULL = unknown
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE conversations (
    id                   TEXT PRIMARY KEY,
    owner_id             TEXT NOT NULL REFERENCES users(id),
    title                TEXT NOT NULL DEFAULT 'New conversation',
    model_id             TEXT NOT NULL REFERENCES models(id),
    current_leaf_turn_id TEXT,              -- the active branch (FK added after `turns` exists)
    created_at           TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at           TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE turns (
    id              TEXT PRIMARY KEY,
    conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    parent_turn_id  TEXT REFERENCES turns(id),
    role            TEXT NOT NULL CHECK (role IN ('user', 'agent', 'system')),
    model_id        TEXT NOT NULL REFERENCES models(id),
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE parts (
    id        TEXT PRIMARY KEY,
    turn_id   TEXT NOT NULL REFERENCES turns(id) ON DELETE CASCADE,
    ordinal   INT  NOT NULL,
    kind      TEXT NOT NULL CHECK (kind IN ('text','reasoning','tool_call','tool_result','error')),
    text      TEXT,                       -- prose kinds
    data      JSONB,                      -- structured kinds
    UNIQUE (turn_id, ordinal)
);

CREATE TABLE summaries (
    id              TEXT PRIMARY KEY,
    conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    upto_turn_id    TEXT NOT NULL REFERENCES turns(id) ON DELETE CASCADE,
    text            TEXT NOT NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (conversation_id, upto_turn_id)
);

ALTER TABLE conversations
    ADD CONSTRAINT conversations_current_leaf_fk
    FOREIGN KEY (current_leaf_turn_id) REFERENCES turns(id);

CREATE INDEX turns_conversation_idx    ON turns (conversation_id);
CREATE INDEX turns_parent_idx          ON turns (parent_turn_id);
CREATE INDEX parts_turn_idx            ON parts (turn_id, ordinal);
CREATE INDEX summaries_conversation_idx ON summaries (conversation_id);
```

### 3.2 Schema decisions, and why

- **Ids are `TEXT`, not `UUID`.** The UI owns the id of the message it renders
  optimistically and passes it down, so the rendered message and the persisted
  turn are one row. UUID columns would force a second identity and a
  reconciliation step.
- **No position column on `turns`.** Ordering comes from the tree: a path is
  reconstructed by walking up `parent_turn_id` from the leaf. `parts.ordinal`
  *does* exist, because parts are written in a second insert and their order
  must be a fact of the data, not of the query plan.
- **The system prompt is stored once, in the tree.** It is the system turn's
  text part — not a column on the conversation, and not a snapshot on every
  turn. It lives in the place the model reads it from.
- **`turns.model_id` is a snapshot** of the model that answered, taken when
  the turn was made. Changing a conversation's model does not rewrite its
  earlier turns.
- **`context_window` lives on the model row.** Nothing else in the stack knows
  the number — the provider's model list carries ids only — so the catalogue
  carries it. Nullable, because a model added later has no window until one is
  measured; the app then assumes a conservative one rather than none.
- **A summary is a table beside the tree, not a turn within it.** A summary
  node would break the `system → user → agent → …` alternation the model's
  history depends on.

### 3.3 What the schema enforces

- A part's `kind` is one of the five known kinds.
- A turn's `role` is one of `user`, `agent`, `system`.
- Every `model_id`, `owner_id` and `parent_turn_id` points at an existing row.
- A part's `ordinal` is unique within its turn.
- A summary is unique per (conversation, cut point).
- Deleting a conversation **cascades** to its turns, their parts, and its
  summaries.
- Deleting a turn that has children is **refused** (`parent_turn_id` has no
  cascade). Deleting a user who owns conversations is **refused**.

### 3.4 What the application must enforce

The schema is looser than the domain here. The server checks these in its
handlers:

- Every conversation has exactly one system turn, and it is the tree's root.
- **A turn's parent belongs to the same conversation.** The database accepts a
  cross-conversation parent; do not rely on it.
- A fork starts from a **user** turn, and hangs off that turn's parent, which
  must not be the system turn.
- The system prompt is never blank. A blank prompt means "unset" and resolves
  to a default; there is no "no preamble" state.
- The active-branch pointer names a turn in the conversation.
- Exactly one of a part's `text` and `data` is populated — `text` for prose
  kinds, `data` for `tool_call`, `tool_result` and `error`.

### 3.5 Append-only

No operation edits or deletes a turn or a part, with **one exception**: the system
turn's prompt text is a setting rather than something that was said, so
changing the prompt rewrites it. The only other mutations are
`current_leaf_turn_id`, the conversation's own settings, and inserting new
turns and summaries.

---

## 4. Use cases

These fix the *behaviour* the API must have. They deliberately stop short of
naming routes, methods or payload shapes: the shape of the API is the
implementer's to design, and should follow from the use cases rather than
precede them.

Three things are already fixed:

- **Every operation is scoped to the authenticated principal.** The server
  resolves the principal and uses it as `owner_id`. A conversation belonging to
  someone else is *not found*, not forbidden — the server does not confirm
  that it exists.
- **The server is the only writer.** The client never touches the database.
- **Failures are distinguishable by kind**: a bad request (an unknown model, a
  fork that does not start from a user turn, a fork of the first message), a
  missing conversation, an unauthenticated caller, and an unexpected failure.
  How those map onto status codes and error bodies is the implementer's
  choice, but they must not be collapsed into one another.

### 4.1 List conversations

1. Resolve the caller.
2. Read the caller's conversations, ordered by `updated_at` descending.
3. For each, join the leaf turn to learn its role, and compute a **preview**:
   walk up from the leaf to the root, take the most recent `text` part on a
   non-system turn, and truncate it to ~80 characters. The system turn is
   never the preview — it holds a setting, not something that was said.

### 4.2 Create a conversation

1. Resolve the model: the request's `model_id`, or the catalogue's default.
   An unknown model is rejected.
2. Resolve the prompt: the request's `system_prompt`, or the default when it is
   absent **or blank**.
3. Insert the conversation row.
4. Insert the **system turn** — `role = 'system'`, no parent — and its single
   `text` part holding the prompt.
5. Set `current_leaf_turn_id` to the system turn. A conversation with no
   messages yet has the system turn as its leaf, so the first message
   continues from it.
6. Title defaults to `"New conversation"`; it is renamed from the first
   message.

### 4.3 Read a conversation

1. Load the conversation **scoped to the caller** — a conversation belonging to
   someone else is *not found*, not forbidden.
2. Load every turn in the conversation, and every part.
3. Compute the **active path** by walking up `parent_turn_id` from
   `current_leaf_turn_id`, then reversing it.
4. Load the conversation's summaries, and keep only those whose
   `upto_turn_id` is on the path. Order them by depth on the path, shallowest
   cut first.

The whole tree is returned, not just the active path, because the client needs
to show the other branches so the user can switch back to one.

### 4.4 Send a message

1. Load the conversation, scoped to the caller.
2. If the client supplied a `turn_id` and that turn already exists, return it
   — a repeated id is a retry, not a conflict.
3. Insert a `user` turn parented on `current_leaf_turn_id`, with one `text`
   part holding the content.
4. Advance `current_leaf_turn_id` to the new turn.
5. If this is the first message (the previous leaf was the system turn), name
   the conversation after it — the content truncated to ~60 characters.
6. The client then runs the agent, and persists the reply: an operation that
   inserts the agent turn and all its parts in one transaction.

### 4.5 Run the agent and record the reply

1. The client reads the conversation, takes the active path, and turns it into
   the model's history:
   - the **system turn** becomes the preamble, and is not replayed as a
     message;
   - a `user` turn becomes one user message;
   - an `agent` turn becomes a **sequence**: accumulate consecutive `text` and
     `tool_call` parts into one assistant message, close it when a
     `tool_result` part appears, emit the tool result as the next message, and
     continue accumulating.
2. `reasoning` parts are **shown but not replayed** — they are not sent back to
   the model, which keeps prior thinking out of the context.
3. The run streams text and tool calls to the client as they arrive.
4. When the run finishes, the client writes the reply: one operation that
   inserts the agent turn and all its parts, in one transaction. The turn's
   parent is the user turn it answers.
5. On failure or cancellation the turn is **still written**, with whatever
   parts arrived plus an `error` part.

### 4.6 Fork

1. Load the turn being forked. It must belong to the conversation, and its
   role must be `user` — a fork starts from something the user said.
2. The new turn's parent is **the forked turn's parent**, not the forked turn.
   The fork takes the place of the turn it forks from: the two share
   everything above, and the forked turn and its reply leave the branch.
3. If that parent is the system turn, refuse: the first message of a
   conversation cannot be forked, because there would be no way back to the
   branch the user left.
4. Insert the new `user` turn with one `text` part.
5. Advance `current_leaf_turn_id` to the new turn.

Deriving the parent from the forked turn — rather than trusting the client to
send the right one — puts the rule in one place.

### 4.7 Switch branch

1. Check that the leaf turn belongs to the conversation.
2. Set `current_leaf_turn_id` to it. Nothing is created.

### 4.8 Change the system prompt

1. A blank prompt resolves to the default; an absent prompt leaves the stored
   one alone.
2. Rewrite the text part of the conversation's **system turn** — the one turn
   that is not append-only.

Because the prompt is not snapshotted onto the turns, it is read fresh for
every run: editing it affects the turns made after the edit, and only those.

### 4.9 Change the model

Set the conversation's `model_id`. Existing turns keep the model that answered
them. The system turn keeps the model it was created with.

### 4.10 Compact the agent's view

The context window is finite, so a branch that has outgrown it cannot be sent
whole. The **agent's view** is shortened; the conversation is not.

1. Measure the branch. The provider reports `usage.input_tokens` on every
   response, so the size of the previous request is known exactly; what that
   leaves over — the tool schemas and the tokeniser's slack — is measured once
   and carried forward.
2. If the branch fits, send it whole.
3. Otherwise use the **least compaction that fits**: the shallowest summary
   whose remainder fits alongside the summary standing in for the turns it
   covers.
4. If no existing summary is enough, seal the oldest turns until what remains
   fits alongside the summary that will stand in for them. The cut always
   lands between whole turns, so a tool call is never orphaned from its
   result.
5. Write the summary with the conversation's own model, as a second system
   message, so it rides with the preamble in the provider's `system` array.
   Persist it against the conversation, keyed by the turn it covers through.
6. The provider's own refusal ("maximum context length is N tokens") is the
   net underneath all of this: a request that turns out to be too long is
   caught, compacted, and retried. **The retry only happens when no tool has
   run yet** — the tool would run again, and anything it started would run
   twice.

Rules that matter:

- A conversation that cannot be summarised in one piece cannot be compacted:
  the material the summariser would be given does not fit the summariser's own
  room. That is reported, not attempted.
- A summary that cannot be written **fails the run**, rather than the run
  continuing with a history that quietly lost its oldest turns. The failure is
  recorded as an agent turn, like any other.
- The user is told while the view is being shortened, not only afterwards — a
  summary takes seconds to write and the silence would read as a hang. The
  notice names what is being shortened: the agent's view, **not** the
  conversation.

### 4.11 Delete a conversation

1. Load the conversation, scoped to the caller.
2. In one transaction: set `current_leaf_turn_id` to null, then delete the
   conversation. The cascades remove the turns, their parts, and the
   summaries. Clearing the pointer first means the cascade does not have to
   reason about the foreign key that references it.
3. The client stops any run in flight before deleting — the reply would have
   nowhere to go.

---

## 5. Things an implementer must not get wrong

1. **A fork creates a sibling, not a child.** The new turn's parent is the
   forked turn's parent. Making it a child leaves the original question on
   screen beside its replacement, and puts two consecutive user turns in the
   model's history.
2. **The prompt lives in the tree, once.** Not on the conversation row, not
   snapshotted per turn.
3. **A blank prompt means "unset", not "none".** It resolves to the default.
   There is no state in which the agent has no preamble.
4. **The system turn is not a message.** The transcript skips it; the
   settings panel shows it. A conversation starts with what was said, not with
   how the agent was told to behave.
5. **The active branch is the server's branch.** The client may hold a list of
   its own that does not know a fork abandoned a branch. The transcript is
   built from the server's active branch plus the turns the server has not
   seen yet.
6. **A summary is not a turn and does not shorten the transcript.** The
   transcript and the agent's view can disagree, and a marker on the turn the
   summary covers through says so.
7. **The model id on a turn is a snapshot**, not a pointer to the
   conversation's current model.
8. **Reasoning parts are stored but not replayed.**
9. **The preview skips the system turn.**
10. **A repeated client-supplied turn id is a retry**, and returns the
    existing turn rather than failing.
11. **A conversation belonging to someone else is *not found*, not forbidden.**
    The server does not confirm that it exists.
12. **Every turn's parent must be in the same conversation** — the database
    will not stop you.

---

## 6. Out of scope

- **User management and authentication** — the host project has these. The
  only requirement here is that the server resolves the authenticated
  principal and scopes every conversation read and write to it.
- **Background tasks.** In this design they run in the desktop app's
  in-memory registry; a task's *result* survives because it is recorded as a
  part of the agent's turn, but the task itself does not. If the host project
  wants durable tasks, the registry moves behind the server's API without
  changing the tool contract the agent sees.
- **Files and attachments.** There is none.
- **Token accounting.** Measured per run and kept in the client's memory for
  the next run; not persisted.
- **The LLM credential.** It lives in the client, never in the server.
