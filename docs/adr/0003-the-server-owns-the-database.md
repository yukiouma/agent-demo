# The axum server owns the database; the desktop app is a BFF

The desktop app runs the agent loop and holds the LLM credential, but it does not touch Postgres. Every read and write of conversation data goes through the axum server's HTTP API, authenticated with HTTP Basic.

## Considered Options

- **Tauri writes to Postgres directly with sqlx** — fewer hops and lower latency, but it puts the database credentials and a second copy of the schema into the desktop app, and creates two writers against the same tables.
- **Server owns the database (chosen)** — one writer, one schema owner, one place where conversation history is stored.

## Consequences

The desktop app needs the server to be running before it can load or save a conversation, and every persisted turn costs an HTTP round trip. The upside is that the LLM credential never needs to leave the desktop app while conversation data has exactly one home, and the server remains the only component that must be trusted with user data.
