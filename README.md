# Demo Agent

A desktop agent that talks to a local LLM, calls tools, runs background jobs and spawns sub-agents — with conversations stored in Postgres so any exchange can be branched and re-explored.

- **Frontend** — React + MUI + MUI X Chat, rendered as an agent transcript rather than a chat bot
- **Desktop backend** — Tauri v2 + [rig](https://github.com/0xPlaygrounds/rig); the agent loop lives here
- **Server** — axum + Postgres (via sqlx); owns the database and the model catalogue

The design decisions behind all of this are in [docs/PLAN.md](docs/PLAN.md), the vocabulary is in [GLOSSARY.md](GLOSSARY.md), and the ones worth remembering are in [docs/adr/](docs/adr/).

## Requirements

- Rust (2024 edition), Node 22, pnpm
- Postgres, reachable at `DATABASE_URL`. The `agent_demo` database must already exist — the server creates tables, never databases.
- [Ollama](https://ollama.com), serving a model that can call tools. `gpt-oss:20b` is the default.

## Setup

```sh
pnpm install
```

`.env` holds the configuration. It is read from the file, not the inherited environment, so a shell that exports `ANTHROPIC_BASE_URL` for some other tool cannot redirect the app.

```sh
ANTHROPIC_BASE_URL=http://localhost:11434   # Ollama's Anthropic-compatible endpoint
ANTHROPIC_MODEL=gpt-oss:20b                 # the default model
SERVER_URL=http://127.0.0.1:3100            # where the desktop app finds the server
DATABASE_URL=postgres://user:password@localhost/agent_demo
BIND_ADDR=0.0.0.0:3100
```

## Running

Two processes. The server first:

```sh
cargo run -p server
```

Then the app:

```sh
pnpm tauri dev
```

Sign in with **demo** / **000000**.

## How it fits together

```
React + MUI X Chat  ──invoke()──►  Tauri  ──HTTP + Basic auth──►  axum  ──sqlx──►  Postgres
     ▲                            │                                     │
     └────── Channel<AgentEvent> ─┘                                     └── model catalogue
```

The frontend never talks to axum directly: Tauri is the BFF, it holds the user's credential, and it runs the agent loop. The server owns the database and is the only writer to it.

The agent's output streams back as the app's own event protocol (`src/tauri/events.ts`); the frontend translates it into MUI X Chat chunks (`src/chat/mapEvents.ts`). The backend never mentions MUI.

## The model provider

`ANTHROPIC_BASE_URL` points at Ollama, which serves a faithful Anthropic-compatible `POST /v1/messages` — the right response envelope, Anthropic's exact SSE event names, `thinking` blocks and `tool_use` blocks. rig's Anthropic provider talks to it unchanged.

Two consequences worth knowing:

- Ollama ignores authentication, so the token in `.env` is inert.
- rig derives Anthropic's mandatory `max_tokens` from its own catalogue of Claude model ids. An Ollama id is not in that catalogue, so the wire is given an explicit default — without it every request is rejected locally before it reaches the network.

See [adr/0002](docs/adr/0002-ollama-serves-the-anthropic-messages-api.md).

## The agent's tools

| Tool | What it does |
|---|---|
| `current_timestamp` | The current time, RFC 3339 |
| `sum`, `subtract` | Arithmetic |
| `start_task` | Starts a background job and returns its id |
| `check_task` | Polls a job and collects its result |
| `spawn_subagent` | Runs a nested agent; the sub-agent cannot spawn further sub-agents |

Every tool runs without approval. **The agent cannot touch the local filesystem** — there is no read, list or write tool, and no configured root that one could later be pointed at.

Background tasks live in the desktop app, not on the server, so they do not survive quitting the app. Their results do, because they are recorded as parts of the turn. See [adr/0004](docs/adr/0004-background-tasks-run-in-the-desktop-app.md).

## Conversations are trees

A conversation holds a tree of turns. A turn is either one user input or one complete agent reply, and an agent reply is made of ordered parts: reasoning, text, tool calls, tool results.

Forking a user turn starts a second branch that takes its place. The new turn hangs off the same parent, so the two share everything above it and the forked turn and its reply leave the branch. The conversation keeps one identity and stores which branch is active; the app shows a switcher on any turn with more than one child. See [adr/0001](docs/adr/0001-fork-branches-within-a-conversation.md).

Turns are append-only, with one exception: the system turn holds a setting rather than something that was said, so changing the prompt rewrites it. Nothing edits or deletes a turn — a failed or cancelled run still records whatever the agent produced, with an error part saying what happened. A whole conversation can be deleted, and its turns go with it, but no turn is ever removed on its own.

Every conversation holds a system prompt. A request that gives none, or gives a blank one, gets the default — `You are a helpful assistant`. The prompt is the conversation's system turn, which is the root of its tree: every other turn hangs off it. It is a setting rather than a message, so the settings panel is where you edit it, not the conversation.

**A long conversation is compacted for the agent.** A model's context window is finite, so when a branch no longer fits it, the app gives the agent a summary of the branch's older turns in place of those turns, and marks the point in the transcript where that happened. The conversation itself is unchanged: the turns a summary covers are still there, still shown, and still forkable. The user is told while it happens — the summary takes a few seconds to write, and the silence would otherwise read as a hang. The window is a per-model setting, so lowering `context_window` on a model's row is how the path is exercised. See [adr/0005](docs/adr/0005-the-agents-view-of-a-branch-is-compacted.md).

## Checking it works

```sh
# The agent loop against the live model, with its tools.
cargo run -p agent-demo --example agent_smoke -- "What is 2+3? Use the sum tool."

# The whole desktop-app path: sign in, open a conversation, send a message,
# run the agent, save its reply, then fork the branch. It also lowers the
# model's context window so that the branch is compacted, and checks that
# the summary is written and the turns it covers are left alone.
cargo run -p agent-demo --example end_to_end -- "What is 2+3? Use the sum tool."

# The translations the live UI depends on.
pnpm run check:mapping

# The composer, and what it says while the app works on the user's behalf.
pnpm run check:composer
```
