# Implementation Plan — Demo Agent

Target: a Tauri v2 desktop app that chats with a local LLM through rig, storing conversations in Postgres behind an axum server, rendering an agent-style conversation with MUI X Chat.

Decisions this plan implements are recorded in [GLOSSARY.md](../GLOSSARY.md) and [adr/](adr/).

---

## 1. Architecture

```
┌─────────────────────────────────────────────┐
│ React + MUI X Chat  (frontend)             │
│   invoke() ─────────────► Tauri commands    │
│   Channel<AgentEvent> ◄── streaming         │
└──────────────┬──────────────────────────────┘
               │  (Tauri = BFF; the frontend never
               │   talks to axum directly)
┌──────────────▼──────────────────────────────┘
│ Tauri (src-tauri)                           │
│   • agent loop (rig-agent)                  │
│   • tools: arithmetic, time, fs, task, sub  │
│   • in-memory task registry                 │
│   • HTTP Basic client → axum                │
└──────────────┬──────────────────────────────┘
               │  HTTP + Authorization: Basic
┌──────────────▼──────────────────────────────┐
│ axum (server)                               │
│   auth · conversations · turns · parts      │
│   models catalogue                          │
└──────────────┬──────────────────────────────┘
               │  sqlx
        ┌──────▼───────┐
        │   Postgres   │  agent_demo
        └──────────────┘
```

The LLM is Ollama, reached through its Anthropic-compatible `POST /v1/messages` (see [adr/0002](adr/0002-ollama-serves-the-anthropic-messages-api.md)).

---

## 2. Database

> **The authoritative description of the data model is [data-model.md](./data-model.md).**
> This section is the plan-time view; that one is written from the migrations,
> the route handlers, and the running database, and records where they
> disagree. For a portable spec of the same model — data model, HTTP contract
> and use cases — see [server-design.md](./server-design.md).

The migrations, `server/migrations/0001_init.sql` first, applied by `sqlx::migrate!` at startup. The migration creates **tables only** — the `agent_demo` database already exists and is used as-is; nothing in the server creates or drops a database.

A second migration, `server/migrations/0002_default_system_prompt.sql`, gives every conversation a system prompt: it sets the column default and backfills the conversations that hold a blank one. A third, `server/migrations/0003_system_prompt_is_the_root_turn.sql`, moves the prompt out of the conversation row and into the tree. A fourth, `server/migrations/0004_compaction.sql`, adds the model's context window and the summaries.

```sql
CREATE TABLE users (
    id          TEXT PRIMARY KEY,
    username    TEXT NOT NULL UNIQUE,
    password    TEXT NOT NULL,               -- plain text on purpose (demo)
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE models (
    id            TEXT PRIMARY KEY,          -- 'gpt-oss:20b'
    display_name  TEXT NOT NULL,
    context_window INT,                      -- tokens the model holds at once
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE conversations (
    id                  TEXT PRIMARY KEY,
    owner_id            TEXT NOT NULL REFERENCES users(id),
    title               TEXT NOT NULL DEFAULT 'New conversation',
    model_id            TEXT NOT NULL REFERENCES models(id),
    current_leaf_turn_id TEXT,               -- active branch pointer (FK added below)
    created_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT now()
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
    text      TEXT,                          -- prose kinds
    data      JSONB,                         -- structured kinds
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

CREATE INDEX turns_conversation_idx  ON turns (conversation_id);
CREATE INDEX turns_parent_idx        ON turns (parent_turn_id);
CREATE INDEX parts_turn_idx          ON parts (turn_id, ordinal);
CREATE INDEX summaries_conversation_idx ON summaries (conversation_id);
```

**Seed** (same migration, idempotent): user `demo` / `000000` with a fixed id; models `gpt-oss:20b` and `qwen3:32b`.

**Ids are TEXT, not UUID.** The MUI runtime owns the id of the user message it optimistically renders, and the frontend passes that id to Tauri so the UI message and the persisted turn are the same row. UUID columns would force a second identity and a reconciliation step.

**Ordering** comes from the tree, not from a position column on `turns`: a path is reconstructed by walking up `parent_turn_id` from the leaf. `parts.ordinal` exists because parts are written in a second insert and their order must be a fact of the data, not of the query plan.

**The system prompt is the root of the tree.** Every conversation has exactly one turn of role `system`, holding the prompt as its text; it is the root, and every other turn hangs off it, directly or through the turns above. The prompt is therefore stored once, in the place the model reads it from, rather than on the conversation row and again on every turn.

**Append-only.** No route edits or deletes a turn or a part, with one exception: the system turn's text is a setting rather than something that was said, so changing the prompt rewrites it. The only other mutations are `current_leaf_turn_id`, the conversation's settings, and inserting new turns.

---

## 3. axum server (`server/`)

```
server/src/
  main.rs        bootstrap: config, pool, migrations, router
  config.rs      .env → Config { database_url, bind_addr }
  auth.rs        Basic auth extractor → AuthUser
  db.rs          pool + query helpers
  routes/
    auth.rs        POST /auth/login
    models.rs      GET  /models
    conversations.rs
                  GET  /conversations
                  POST /conversations
                  GET  /conversations/:id            → settings + full turn tree
                  PATCH /conversations/:id           → title / system_prompt / model_id
                  DELETE /conversations/:id          → delete the conversation
                  POST /conversations/:id/messages   → create user turn
                  POST /conversations/:id/fork       → create user turn on a chosen parent
                  POST /conversations/:id/branch     → set active leaf
```

**Auth.** `Authorization: Basic base64(user:pass)`. An extractor decodes it, looks the user up, and compares the password in plain text. Every route except `POST /auth/login` requires it. The frontend never sees this header — Tauri holds the credential and attaches it.

**Deleting a conversation.** `DELETE /conversations/:id` removes the conversation; the turns and their parts go with it, by the schema's cascades. The active-branch pointer is cleared first, so the cascade does not have to reason about the foreign key that references it. The desktop app stops a run in flight before it deletes: the run's reply would have nowhere to go.

**Turn creation.** `POST /messages` creates a user turn parented on `current_leaf_turn_id` and advances that pointer. `POST /fork` takes the turn it forks from and creates a user turn as that turn's **sibling** — it takes the turn's place, sharing everything above it — and advances the pointer to the new turn. This is the fork, and it is the only way a second branch comes into existence. The turn being forked must be a **user** turn. `POST /branch` moves the pointer without creating anything, which is how the user switches between existing branches.

**The prompt.** `PATCH /conversations/:id` rewrites the text of the conversation's system turn. A prompt that is present but blank means "unset", not "no prompt": it resolves to the default. A prompt that is absent leaves the stored one alone.

**Reading a conversation.** `GET /conversations/:id` returns the conversation plus every turn and its parts. The client reconstructs the active path locally by walking up from `current_leaf_turn_id`; the server returns the whole tree so the branch switcher can show what else exists.

**Prompt reconstruction** (server-side helper, used by Tauri): given the active path, produce the ordered turn list. The agent turn → rig messages conversion lives in Tauri, not here, because rig is a Tauri-side dependency.

**Migrations.** `sqlx::migrate!("./migrations")` runs at startup, so the schema is created on first run. No `sqlx-cli` invocation needed.

---

## 4. Tauri backend (`src-tauri/`)

```
src-tauri/src/
  lib.rs        builder, state, command registration
  config.rs     .env → ANTHROPIC_BASE_URL, ANTHROPIC_API_KEY | ANTHROPIC_AUTH_TOKEN,
                SERVER_URL, WORKSPACE_DIR
  client.rs     rig Anthropic client construction
  agent.rs      the agent loop, history rebuild, streaming → AgentEvent
  tools.rs      tool definitions
  tasks.rs      in-memory task registry
  events.rs     AgentEvent enum (the IPC protocol)
  commands.rs   the tauri::command surface
```

### 4.1 rig client

```rust
let client = AnthropicConfig::new(api_key)
    .with_base_url(base_url)          // http://localhost:11434
    .client();
let mut model = client.completion(model_id);   // e.g. "gpt-oss:20b"
model.wire = model.wire.clone().with_default_max_tokens(4096);
```

`with_default_max_tokens` is required: Anthropic's wire mandates `max_tokens`, and rig derives it from its catalogue of Claude model ids — an Ollama id like `gpt-oss:20b` is not in that catalogue, so without an explicit default every request is rejected locally before it reaches the network. Strict tool schemas are left off (`with_strict_tools` not called) because Ollama does not implement Anthropic's constrained schemas.

### 4.2 The agent

`AgentBuilder::new(model).preamble(system_prompt).max_tokens(4096).tool(…)` for each tool, built per run so the system prompt and model come from the conversation. `agent.prompt(user_text).history(previous).max_turns(N).stream()` yields `MultiTurnStreamItem`, which is already `Serialize`.

**The system prompt** is the conversation's system turn, and the preamble is read from it. A request that gives no prompt, or gives a blank one, resolves to the default — `DEFAULT_SYSTEM_PROMPT` in the server's conversations route. There is no "no preamble" state: a blank prompt means "unset", not "none". The prompt is not snapshotted onto the turns, so it is read fresh for every run: editing it affects the turns made after the edit.

### 4.3 Rebuilding history

The path's turns are converted back to rig `Message`s:

- system turn → not replayed at all: it is the preamble, not a message.
- user turn → `Message::user(text)`
- agent turn → a *sequence*: accumulate consecutive text / tool_call parts into one assistant message, close it when a `tool_result` part appears, emit `Message::user([tool_result])`, then continue accumulating.

```
parts: [text "let me look", tool_call sum, tool_result 5, text "the answer is 5"]
   →  Message::assistant([Text, ToolCall])
      Message::user([ToolResult])
      Message::assistant([Text])
```

**Reasoning parts are displayed but not replayed** — they are not sent back to the model, which keeps prior thinking out of the context and avoids the signed-thinking-block problem.

### 4.4 Compaction

A model's context window is finite, so a branch that has grown past it cannot be sent whole. The **agent's view** of the branch is shortened instead: the older turns are replaced by a **summary**, and the turns themselves are left alone ([adr/0005](adr/0005-the-agents-view-of-a-branch-is-compacted.md)).

**The window belongs to the model.** `models.context_window` says how many tokens it holds at once, and the branch is measured against it. Nothing else knows the number — the provider's model list carries ids only, and rig's catalogue knows the Claude models and a few Ollama ones but not the model this app talks to — so a model it does not know gets a conservative 32,768.

**The size of the branch is measured, not guessed.** rig has no tokeniser, but the provider reports `usage.input_tokens` on every response and rig surfaces it: the first completion call of a run is the request the branch was sent in, so its input is the size of the branch as the model saw it. What that leaves over — the tool schemas and the tokeniser's slack — is measured once and carried forward in the app's memory. The estimate itself is `characters ÷ 4`.

**The plan** (`src-tauri/src/compact.rs`) is: send the branch whole if it fits; otherwise use the least compaction that fits, which is the shallowest summary whose remainder fits; otherwise seal the oldest turns until what is left fits alongside the summary that will stand in for them. The cut always lands between whole turns, so a tool call is never orphaned from its result.

**The summary** is written by the conversation's own model, as a second system message, so that it rides with the preamble in the provider's `system` array. It is stored in `summaries`, keyed by the turn it covers through, and returned with the conversation.

**The provider's refusal is the net.** A request that turns out to be too long is caught, compacted harder and retried once. The retry only happens when no tool has run: the tool would run again, and the task it started would run twice.

**A summary that cannot be written fails the run**, and the failure is recorded as an agent turn like any other.

**The user is told while it happens.** A summary takes a few seconds to write, and the silence would otherwise read as a hang, so the app says so: `CompactionStarted` opens the notice and `CompactionFinished` closes it. The notice names what is being shortened — the agent's view of the branch, not the conversation, which is unchanged — and it belongs to the conversation being compacted, so it is never shown over another one. The retry is a second occasion with a different cause: the provider refused the request as too long, so the notice says that rather than repeating itself.

### 4.5 Tools

| Tool | Purpose |
|---|---|
| `current_timestamp()` | RFC 3339 now |
| `sum(a, b)` / `subtract(a, b)` | arithmetic (from the draft) |
| `start_task(kind, payload)` | spawn a background job, return its id |
| `check_task(task_id)` | poll a job's status and result |
| `spawn_subagent(task)` | run a nested agent, return its answer |

All run without approval, per the draft.

**There is no filesystem access of any kind.** The agent cannot read, list, or write local files. This is a structural guarantee rather than a sandboxing decision — there is no configured root to widen, so no tool can be pointed at the filesystem later by editing configuration.

`spawn_subagent` builds a second agent with the same model but **without** `spawn_subagent` in its toolset — that is how "sub-agents cannot create sub-agents" is enforced. It runs to completion and returns the final answer plus a summary of the tool calls it made, so nothing the sub-agent did is silently dropped.

### 4.6 Tasks

In-memory registry in the Tauri process (`Mutex<HashMap<String, TaskEntry>>`); a task is a `tokio::spawn`. App-defined kinds: `sleep` (ms, message) and `count_primes` (limit). `check_task` waits up to ~2 s before answering `running`, so a model polling in a loop does not spin.

### 4.7 IPC protocol

Rust emits a domain event enum over the Tauri `Channel`; the frontend maps it to MUI chunks (see §5.2).

```rust
#[serde(tag = "type", rename_all = "camelCase")]
enum AgentEvent {
    RunStarted   { turn_id: String },
    BlockStarted { kind: String },          // "text" | "reasoning"
    TextDelta    { text: String },
    ReasoningDelta { text: String },
    BlockEnded   { kind: String },
    ToolCall     { tool_call_id: String, tool_name: String, input: Value },
    ToolResult   { tool_call_id: String, tool_name: String, output: Value, is_error: bool },
    RunFinished  { status: String },        // completed | failed | cancelled
    Error        { message: String },
}
```

Blocks open and close explicitly rather than being inferred from the kind of the
next delta: a reply can contain two text blocks in a row, and inferring the
boundary from the next delta would silently merge them.

### 4.8 Command surface

```
login(username, password)                  → UserDto
logout()                                   → ()
list_models()                              → ModelDto[]
list_conversations()                       → ConversationDto[]
create_conversation(title?, system_prompt?, model_id?) → ConversationDto
get_conversation(id)                       → { conversation, turns }
update_conversation(id, patch)             → ConversationDto
delete_conversation(id)                    → ()
switch_branch(conversation_id, leaf_turn_id) → ()
send_message(conversation_id, content, user_message_id, on_event: Channel<AgentEvent>) → ()
fork_message(conversation_id, fork_from_turn_id, content, user_message_id, on_event) → ()
cancel_run(conversation_id)                → ()
```

`send_message` creates the user turn (server), runs the agent, then writes the assistant turn (server) with all its parts in one transaction. On failure or cancellation the assistant turn is still written, with whatever parts arrived plus an `error` part.

Cancellation uses a per-conversation `CancellationToken`; the frontend's `cancel()` on the `ReadableStream` invokes `cancel_run`.

---

## 5. Frontend (`src/`)

```
src/
  main.tsx
  App.tsx                    login gate → chat
  tauri/
    commands.ts              typed invoke() wrappers
    events.ts                AgentEvent types
  chat/
    ChatView.tsx             <ChatBox> + conversation list + model picker
    adapter.ts               ChatAdapter implementation
    mapEvents.ts             AgentEvent → ChatMessageChunk
    mapParts.ts              DB part → ChatMessagePart
    renderers.tsx            custom part renderers
  api/
    preview.ts               conversation preview helper (MUI ships no equivalent)
  state/
    useSession.ts            login state
```

### 5.1 Adapter

`sendMessage` returns a `ReadableStream<ChatMessageChunk>` — MUI's contract; there is no async-iterable support. The stream's `start` creates a `Channel<AgentEvent>`, wires `onmessage` to `mapEvents`, and invokes `send_message`; `cancel` invokes `cancel_run`. The compaction events are taken out of that stream before it reaches `mapEvents`: they are a note for the user rather than part of the message, and the summary is not a turn.

The user message id the runtime generated is passed through to Tauri so the persisted turn and the rendered message share one id.

### 5.2 Mapping

| AgentEvent | MUI chunk |
|---|---|
| `RunStarted` | `start` |
| `CompactionStarted` / `CompactionFinished` | none — they are a note for the user, not part of the message |
| `ReasoningDelta` | `reasoning-start` / `reasoning-delta` / `reasoning-end` |
| `TextDelta` | `text-start` / `text-delta` / `text-end` |
| `ToolCall` | `tool-input-start` (`dynamic: true`) + `tool-input-available` |
| `ToolResult` | `tool-output-available` |
| `RunFinished` | `finish` (always emitted — without it the message ends in `status: 'error'`) |

`mapEvents` keeps a small amount of state to know when a text or reasoning block opens and closes. A run that is retried after a compaction announces itself again, and the second `start` is dropped: the message it belongs to is already open.

### 5.3 Agent-style rendering

MUI's default `dynamic-tool` rendering is already an agent tool card (header, state chip, collapsible input and output), and `reasoning` already renders as a collapsible disclosure. Two custom renderers add polish:

- `step-start` — MUI renders this as an empty separator; a custom renderer draws a visible step divider.
- `dynamic-tool` — a custom card with a per-tool icon and auto-expansion while the call is still running.

Tool-call parts are emitted with `dynamic: true`, which is what makes MUI create a `dynamic-tool` part rather than a `tool` part. On `tool-input-available` the `dynamic` flag is cast, because the chunk type does not carry it when no tools are registered — the part is already created by `tool-input-start`, so omitting it is equally correct.

### 5.4 Conversation list

One entry per conversation. The preview text is derived from the last turn's text parts and written into `subtitle`; MUI ships no helper for this, so we write one.

### 5.5 Forking and branches

**Fork** is an action on a message, not a part of one: MUI's `slotProps.messageActions` takes a function of the message context, so the actions offered can differ per message. It appears on a user turn — a fork starts from something the user said — but not on the first message of a conversation. It *arms* the fork rather than creating anything: the next message sent becomes the new branch. The armed state is announced under the composer, where that message is typed, and the Fork action on that turn reads "Forking here"; clicking it again cancels.

**The branch switcher** is the other half. A turn with more than one child is a branch point, and it carries a `data-branch` part that renders a chip counting the branches — "2 / 3" — with a menu of the branches behind it. The chip is always on screen rather than hidden behind a hover: it is the only way back to the branch the user left, and a branch that cannot be seen cannot be returned to. When the user is not on the first branch the chip is filled rather than outlined, so it is visible that the transcript is showing a side branch.

A fork replaces the turn it forks from, so the branch point is the turn *above* the forked one, not the forked turn itself. The first message of a conversation cannot be forked, because the branch point there would be the system turn — a setting rather than something shown in the transcript, so there would be no way back to the branch the user left.

### 5.6 One branch on screen

**The transcript is the server's branch, not the runtime's message list.** MUI's runtime keeps a list of its own — whatever was on screen, plus whatever is being sent now — and it does not know that a fork abandoned the branch the turns came from. So the transcript is built from two pieces: the branch the server says is active, and the turns the server has not seen yet (the one being sent and the reply being streamed). The runtime's list is only mined for those unsaved turns; everything in it that the server knows about is either already on the branch or belongs to a branch that was left behind.

**The system turn is not a message.** The prompt is a setting, and the settings panel shows it; the transcript skips it, so the conversation starts with what was said rather than with how the agent was told to behave.

**A summary marks where the agent's view was shortened.** The turn a summary covers through carries a `data-summary` part that renders a divider: *"the turns above were summarised for the agent"*. The marker sits where the branch switcher sits — the boundary carries the marker — because a loss the user cannot see is a loss they cannot account for. While the summary is being written, the composer says so: the call takes a few seconds, and the silence would otherwise read as a hang.

**The composer's notice lives in the toolbar.** MUI's `composerHelperText` slot is the obvious home for it, and it is not rendered at all in the `compact` variant the app uses — the compact composer returns before it reaches the helper text. So the notice goes in `slots.composerToolbar` instead, the row under the input that is rendered in every variant, and it is carried to it through a context rather than through a slot prop, because a slot component has to keep the same identity across renders or the composer loses focus. The pending fork is announced the same way. `pnpm run check:composer` renders the composer and reads the notice back out of the markup, because a notice in a slot the variant does not render is a notice that is never seen.

A fork abandons its branch the moment it is sent, so the forked turn and its reply leave the transcript as the fork goes out, rather than after the agent has finished answering.

### 5.7 Stopping the agent

**The composer's send button becomes a stop button while the agent is responding.** MUI disables the send button while the agent is streaming and ships no way to stop it, so the app replaces `slots.composerSendButton` with a button that stops the run instead. Stopping cancels the run on the desktop app; whatever the agent had produced is kept, and the turn says it was stopped rather than that it failed.

Cancellation is observed between the model's output, so a tool that is already running finishes first — `check_task` waits up to about two seconds, and `spawn_subagent` runs a whole nested agent.

### 5.8 Deleting a conversation

The **Delete conversation** button lives in the settings panel, next to the title, model and system prompt, and acts on the active conversation. It is confirmed inline with MUI's `ChatConfirmation`, because the delete cannot be undone. After a delete the app selects the next conversation, or shows an empty state if there is none left.

---

## 6. `.env`

```
ANTHROPIC_BASE_URL=http://localhost:11434
ANTHROPIC_AUTH_TOKEN=…            # inert: Ollama ignores auth
ANTHROPIC_API_KEY=…               # optional; takes precedence if present
ANTHROPIC_MODEL=gpt-oss:20b       # default when a conversation does not pick one
SERVER_URL=http://127.0.0.1:3100   # where Tauri finds axum
DATABASE_URL=postgres://…
BIND_ADDR=0.0.0.0:3100
```

**The `.env` file wins over the inherited process environment.** When a
`.env` file is found it is the whole truth; the process environment is not
consulted at all. Without this rule, a shell that exports `ANTHROPIC_BASE_URL`
for some other tool silently redirects the app — which is exactly what
happened during development. Only when no `.env` file exists does the app
fall back to the environment, so it can still run with values injected by a
supervisor.

The loader lives in the server crate (`server::envfile`), which the desktop app
depends on, so both processes read the file the same way.

---

## 7. Build order

1. **server** — migrations, seed, auth, models, conversations API. Verify with `curl`.
2. **src-tauri** — rig client, tools, agent loop, commands, channel. Verify by driving a run from a test command.
3. **frontend** — login gate, conversation list, ChatBox with a live adapter.
4. **fork + branch switching** — server routes, then the branch badge and switcher.
5. **tasks + sub-agents** — registry, tools, and the agent's poll loop.
6. **polish** — renderers, conversation previews, error states.

---

## 8. Known constraints

- **Ollama ignores authentication.** The token in `.env` is inert; the app will work with any value.
- **The provider tolerates consecutive same-role messages.** Replaying tool history produces `assistant → user(tool_result) → assistant`. Verified against Ollama's Anthropic-compatible endpoint (HTTP 200). A move to the real Anthropic API would require merging same-role messages when building the prompt. A forked path does not add to this: a fork replaces the turn it forks from, so the model never sees the original question and its replacement one after another.
- **Reasoning is not replayed to the model** — displayed only.
- **A run that overflows part-way is not compacted mid-run.** It is retried with a shorter branch only when no tool has run yet: the tool would run again, and the task it started would run twice.
- **Tasks do not survive quitting the app** ([adr/0004](adr/0004-background-tasks-run-in-the-desktop-app.md)); their results do, because they are persisted as parts of the turn.
- **The model catalogue is hand-seeded**, not synced from Ollama's `/v1/models`. Adding a model is one row.
- **Local model latency is the dominant UX factor**: ~7.3 s per short turn on `gpt-oss:20b`, ~12 s on `qwen3:32b`.

---

## 9. Out of scope

- Real Anthropic API support (deliberately, per [adr/0002](adr/0002-ollama-serves-the-anthropic-messages-api.md)).
- Editing or deleting individual turns, other than the system turn's prompt. A conversation can be deleted, and its turns go with it, but no turn is ever removed on its own.
- Tool approval UI — every tool runs automatically, per the draft.
- Persisted background tasks.
- Multiple users beyond the seeded `demo` account.
