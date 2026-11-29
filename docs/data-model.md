# The Server's Data Model

The axum server owns the Postgres database; the desktop app never touches it
(ADR 0003). This is the authoritative description of what the server stores,
how the pieces relate, and which rules the schema enforces versus which the
application enforces.

The plan-time version of this is `docs/PLAN.md` §2. That one is written from
the migration files; this one is written from the migrations *and* from the
running `agent_demo` database, and it records where the two disagree.

For a portable spec of the same model — data model, HTTP contract and use
cases, framed for a project that has its own users and auth — see
[server-design.md](./server-design.md).

---

## At a glance

Six tables. A **conversation** owns a tree of **turns**; a **turn** owns an
ordered list of **parts**; a **summary** covers a prefix of a branch. **Users**
own conversations; **models** are the catalogue both conversations and turns
point at.

```
users ──────< conversations >────── models
                  │  │  ▲                ▲
                  │  │  │                │
                  │  │  └─── current_leaf_turn_id
                  │  │
                  │  └──────< summaries >────┐
                  │             upto_turn_id  │
                  │                          │
                  └──────< turns ────────────┘
                            │  │
                            │  └── parent_turn_id (self-reference)
                            │
                            └──────< parts
```

Read it as: the tree is the shape of a conversation, the pointer on the
conversation says which branch is live, and the parts are what each turn
actually said.

---

## The tables

### `users`

Who owns conversations. One row per account.

| Column | Type | Notes |
|---|---|---|
| `id` | `TEXT` PK | Application-generated, stable |
| `username` | `TEXT` UNIQUE NOT NULL | The login name |
| `password` | `TEXT` NOT NULL | **Plain text, deliberately** — this is a demo |
| `created_at` | `TIMESTAMPTZ` NOT NULL DEFAULT `now()` | |

### `models`

The catalogue of models the app offers. It lives in the database rather than
in the app so the catalogue can be extended without shipping a new build
(ADR 0005).

| Column | Type | Notes |
|---|---|---|
| `id` | `TEXT` PK | The id sent to the LLM endpoint, e.g. `gpt-oss:20b` |
| `display_name` | `TEXT` NOT NULL | What the picker shows |
| `context_window` | `INT` NULL | How many tokens the model holds at once — prompt plus answer |
| `created_at` | `TIMESTAMPTZ` NOT NULL DEFAULT `now()` | |

`context_window` is nullable on purpose: a model added later carries no window
until one is measured, and the app then assumes a conservative one rather than
none. Nothing else in the stack knows the number — the provider's model list
carries ids only, and rig's catalogue knows the Claude models and a few Ollama
ones but not the model this app talks to — so the catalogue carries it.

### `conversations`

A named, owned thread of turns. The unit the user browses in the sidebar.

| Column | Type | Notes |
|---|---|---|
| `id` | `TEXT` PK | |
| `owner_id` | `TEXT` NOT NULL → `users(id)` | No cascade; see *Deletion* |
| `title` | `TEXT` NOT NULL DEFAULT `'New conversation'` | Replaced by the first message's text, truncated to 60 characters |
| `model_id` | `TEXT` NOT NULL → `models(id)` | The conversation's **current** model |
| `current_leaf_turn_id` | `TEXT` NULL → `turns(id)` | The active branch. Added as an FK after `turns` existed |
| `created_at` | `TIMESTAMPTZ` NOT NULL DEFAULT `now()` | |
| `updated_at` | `TIMESTAMPTZ` NOT NULL DEFAULT `now()` | Bumped by the API on every mutation |

`current_leaf_turn_id` is the single pointer that makes a tree into a
conversation with a history: it says which branch a new message continues, and
which branch the agent's view is built from. It is null only between the
`INSERT` and the `UPDATE` that creates the conversation's system turn.

**The conversation row does not hold the system prompt.** The prompt lives in
the tree, in the system turn, so it is stored once, in the place the model
reads it from.

### `turns`

One node in a conversation's tree: the conversation's system prompt, a single
user input, or one complete agent reply.

| Column | Type | Notes |
|---|---|---|
| `id` | `TEXT` PK | |
| `conversation_id` | `TEXT` NOT NULL → `conversations(id)` `ON DELETE CASCADE` | |
| `parent_turn_id` | `TEXT` NULL → `turns(id)` | Self-reference. Null only for the system turn |
| `role` | `TEXT` NOT NULL, `CHECK IN ('user','agent','system')` | |
| `model_id` | `TEXT` NOT NULL → `models(id)` | A snapshot of the model the turn was made with |
| `created_at` | `TIMESTAMPTZ` NOT NULL DEFAULT `now()` | |

`turns.model_id` is a snapshot taken when the turn was made, so a conversation
whose model is changed mid-thread keeps the earlier turns attributed to the
model that answered them. The system turn keeps the model it was created with;
changing the conversation's model does not rewrite it.

### `parts`

An ordered component of a turn — reasoning, text, a tool call, or a tool
result. A turn is read as a whole set of parts.

| Column | Type | Notes |
|---|---|---|
| `id` | `TEXT` PK | |
| `turn_id` | `TEXT` NOT NULL → `turns(id)` `ON DELETE CASCADE` | |
| `ordinal` | `INT` NOT NULL | Position within the turn. `UNIQUE (turn_id, ordinal)` |
| `kind` | `TEXT` NOT NULL, `CHECK IN ('text','reasoning','tool_call','tool_result','error')` | |
| `text` | `TEXT` NULL | The prose kinds |
| `data` | `JSONB` NULL | The structured kinds |

`ordinal` exists because parts are written in a second insert, after the turn:
their order has to be a fact of the data, not of the query plan.

Exactly one of `text` and `data` is populated per part — `text` for prose
kinds, `data` for `tool_call`, `tool_result` and `error`. This is not
constrained by the schema; it holds by convention across every row in the
deployed database.

### `summaries`

The agent's account of the turns below a point on a branch, given to it in
place of those turns when the branch no longer fits the model's context window
(ADR 0005).

| Column | Type | Notes |
|---|---|---|
| `id` | `TEXT` PK | |
| `conversation_id` | `TEXT` NOT NULL → `conversations(id)` `ON DELETE CASCADE` | |
| `upto_turn_id` | `TEXT` NOT NULL → `turns(id)` `ON DELETE CASCADE` | The last turn the summary covers |
| `text` | `TEXT` NOT NULL | The summary itself |
| `created_at` | `TIMESTAMPTZ` NOT NULL DEFAULT `now()` | |

`UNIQUE (conversation_id, upto_turn_id)`: one summary per cut point.

A summary is **derived from** the turns it covers rather than being one of
them. The turns stay in the tree; the summary is only the agent's view of
them, and the transcript is unchanged by it. That is why it is a table beside
the tree and not a turn within it: a summary node would break the
`system → user → agent → …` alternation the model's history depends on.

A summary covers a *prefix* of a branch, and a prefix is named by its last
turn — every turn has one parent, so a turn and the path to it are the same
thing. A summary is therefore valid for every branch that passes through the
turn it covers, and for no other. A fork made below a summary's cut inherits
it; a fork made above it does not.

---

## The tree

```
system (the prompt)
├── user
│   └── agent
│       ├── user          ← fork: a second user turn, sibling of the first
│       │   └── agent
│       └── user
└── user
```

- **The system turn is the root.** Every conversation has exactly one turn of
  role `system`, holding the prompt as its single text part. Every other turn
  hangs off it, directly or through the turns above.
- **Roles alternate strictly** `user → agent → user`. A fork creates the new
  user turn as a *sibling* of the turn it forks from, so it shares everything
  above it and the forked turn and its reply leave the branch. The
  alternative — making the new turn a child of the forked one — was rejected
  because it leaves the original question on screen beside its replacement
  and puts two consecutive user turns in the model's history.
- **The first message cannot be forked.** Its branch point would be the system
  turn, which is a setting rather than something shown in the transcript, so
  there would be no way back to the branch the user left.
- **Exactly one branch is active at a time**, named by `current_leaf_turn_id`.

Ordering comes from the tree, not from a position column. A path is
reconstructed by walking up `parent_turn_id` from the leaf — in SQL for the
sidebar preview (a recursive CTE), and in Rust for the conversation payload.

---

## Identifiers

Ids are `TEXT`, not `UUID`. The MUI runtime owns the id of the user message it
optimistically renders, and the frontend passes that id down so the rendered
message and the persisted turn are the same row. UUID columns would force a
second identity and a reconciliation step.

---

## What the schema enforces

These are database constraints; the database refuses the write.

- A part's `kind` is one of the five known kinds.
- A turn's `role` is one of `user`, `agent`, `system`.
- A turn's `parent_turn_id` points at an existing turn.
- A turn's and a conversation's `model_id` points at a catalogue entry.
- A conversation's `owner_id` points at a user.
- A part's `ordinal` is unique within its turn.
- A summary is unique per (conversation, cut point).
- Deleting a conversation cascades to its turns, their parts, and its
  summaries.

## What the application enforces

These are rules the server checks in its handlers; the database would happily
accept the write.

- Every conversation has exactly one system turn, and it is the tree's root.
- A turn's parent belongs to the same conversation. *The schema does not check
  this — a cross-conversation parent is accepted by the database — but no such
  row exists in the deployed data, and the fork handler derives the parent
  from the turn it forks from rather than trusting the client.*
- The forked turn is a user turn, and the fork hangs off its parent.
- A fork's parent is not the system turn.
- The system prompt is never blank: a blank prompt means "unset" and resolves
  to the default.
- The active-branch pointer names a turn in the conversation.

## Append-only

No route edits or deletes a turn or a part, with exactly one exception: the
system turn's text is a setting rather than something that was said, so
changing the prompt rewrites it. The only other mutations are
`current_leaf_turn_id`, the conversation's own settings, and inserting new
turns and summaries.

## Deletion

| Deleting | Result |
|---|---|
| A conversation | Cascades to its turns, their parts, and its summaries. The active-branch pointer is cleared first, so the cascade does not have to reason about the FK that references it |
| A turn that has children | **Refused** — `turns.parent_turn_id` has no cascade |
| A user who owns conversations | **Refused** — `conversations.owner_id` has no cascade |
| A summary | Cascades the other way: deleting the turn it covers removes it |

---

## The API, mapped onto the tables

Every route except the login requires HTTP Basic auth; the user in the
credential owns the conversation.

| Route | Tables touched |
|---|---|
| `POST /auth/login` | reads `users` |
| `GET /models` | reads `models` |
| `GET /conversations` | `conversations` LEFT JOIN `turns` (the leaf's role), plus a recursive CTE over `turns`/`parts` for the preview |
| `POST /conversations` | inserts `conversations`; inserts the `system` turn and its prompt part; sets `current_leaf_turn_id` |
| `GET /conversations/:id` | reads `conversations`, `turns`, `parts`, `summaries`; the active path and the branch-relevant summaries are computed in Rust from what comes back |
| `PATCH /conversations/:id` | updates `conversations` (title, model, `updated_at`); rewrites the system turn's prompt part |
| `DELETE /conversations/:id` | clears `current_leaf_turn_id`, then deletes `conversations`; the cascades do the rest |
| `POST /conversations/:id/messages` | inserts the `user` turn and its text part; advances the leaf; names the conversation after its first message |
| `POST /conversations/:id/fork` | inserts the `user` turn as a *sibling* of the forked turn; advances the leaf |
| `POST /conversations/:id/branch` | moves `current_leaf_turn_id` and nothing else |
| `POST /conversations/:id/turns` | inserts an `agent` turn and all its parts in one transaction; advances the leaf |
| `POST /conversations/:id/summaries` | upserts on `(conversation_id, upto_turn_id)` |

The client may supply the id of a user turn it has already rendered, so the
persisted turn and the rendered message are the same row. A repeated id on
that route is treated as a retry and returns the existing turn.

---

## What is deliberately not stored

- **The LLM credential** stays in the desktop app. The server never sees it.
- **Background tasks** run in the desktop app's in-memory registry (ADR 0004).
  A task's *result* survives because it is recorded as a part of the agent's
  turn; the task itself does not.
- **Files.** There is no attachment, upload, or filesystem table of any kind.
- **The model's token usage.** Measured per run and kept in the app's memory
  for the next run, not persisted.

---

## Deployed state, and where it disagrees with the migrations

Checked against the running `agent_demo` database. The **table structure is
identical** to what the four migration files produce on an empty database — a
byte-for-byte `pg_dump --schema-only` diff shows no difference in columns,
types, constraints or indexes.

Two things differ beyond the structure:

1. **An applied migration has no file.** The database's migration ledger
   records a fifth entry, `the served model has its own window`, and no
   matching file exists in the migrations directory or anywhere in the git
   history. `sqlx::migrate!` validates applied migrations against the files it
   can resolve, so the server **fails at startup** against this database with
   *"migration 5 was previously applied but is missing in the resolved
   migrations"*. The four committed files are unchanged — their checksums
   match the ledger exactly — so the missing file is the whole of the drift.

2. **The model catalogue is ahead of the migrations.** The deployed
   `models` table holds `gpt-oss:20b` (window 131072) and
   `qwen3.8:27b-mlx` (window 8192). The migrations seed `gpt-oss:20b` and
   `qwen3:32b` (window 32768), and set a window for `qwen3.8-27b-02` — a
   model that exists in neither the live table nor the seed. `qwen3.8:27b-mlx`
   is the model this deployment actually serves, so the missing migration
   presumably inserted it and gave it a measured window of 8192.

The shape of the data is otherwise consistent with the rules above: of 15
conversations and 161 turns, every conversation has exactly one system turn
and a root that is that system turn, no turn's parent sits in another
conversation, no summary covers a turn outside its conversation, and all five
summaries cover a turn on their conversation's active branch.
