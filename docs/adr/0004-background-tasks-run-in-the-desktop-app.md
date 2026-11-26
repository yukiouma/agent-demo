# Background tasks run in the desktop app, not on the server

The agent can start a long-running task and collect its result later. We decided that tasks execute in the Tauri process — as ordinary Tokio tasks held in an in-memory registry — rather than as jobs on the axum server.

## Considered Options

- **Server-side jobs** — tasks would survive the desktop app being closed, and would be owned by the same component that owns the database. Rejected for now because it requires a task table, a worker, and a durable lifecycle (queued → running → done → failed) before the feature can show anything, and the demo does not need durability yet.
- **Desktop-app tasks (chosen)** — the registry is a map in the Tauri process, the tool that starts a task spawns a Tokio task, and the agent polls for the result.

## Consequences

A task does not survive quitting the app: its registry entry is gone, and a `check_task` call for an unknown id returns "unknown task" rather than a stale result. The tool *result* still survives, because it is recorded as a part of the agent turn and the turn is persisted through the server. If durability is wanted later, the registry moves behind the server's REST API without changing the tool contract the agent sees.
