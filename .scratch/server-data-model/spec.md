# Spec: The server's data model and database schema design

Status: ready-for-agent
Tracker: local markdown (`.scratch/server-data-model/`)

## Problem Statement

The axum server owns the Postgres database, and the shape of that database is
the contract the rest of the app is written against — the tree of turns, the
active-branch pointer, the parts, the summaries. Today that contract is
spread across four migration files, eight Rust modules, five ADRs, the
glossary, and the plan document, and it has to be reconstructed by hand before
anyone can change it.

The reconstruction is not reliable, because the pieces have drifted apart. The
plan document's database section still describes the schema as it was before
the summaries table, the turn-insertion route and the summary route existed,
and it lists a module for the database layer that the server does not have.
The migrations describe the schema as it would be built on an empty database.
Neither describes the database that is actually running, which has drifted
from both.

The drift is not a matter of documentation, and it is currently blocking: the
deployed database's migration ledger records an applied migration that has no
file, and the server refuses to start against it. That is invisible from the
repository alone, and it is the kind of thing a person discovers only by
hitting it.

Someone reading the code today cannot answer, without effort, what the tables
are, which constraints the database enforces versus which the application
enforces, how the API maps onto the tables, why the ids are text rather than
UUIDs, or why the system prompt is stored in the tree rather than on the
conversation row. Each of those answers is recorded somewhere, but nowhere
together, and the reasoning is what makes the schema safe to change.

## Solution

One authoritative reference document for the server's data model, written from
the migration files, from the route handlers, and from the running database,
and stating where those three disagree.

The document describes the model as it is today: the six tables and what each
one is for, the relationships between them, the tree's rules, the invariants
split into the ones the schema enforces and the ones the application enforces,
what deletion does, and how each HTTP route maps onto the tables. It also
records the two places where the deployed database disagrees with the
repository's migrations, because a reference that describes only the
repository's intent is not a reference to the running system.

The document is a description, not a change. It adds no migration, alters no
route, and moves no data.

## User Stories

1. As a developer joining the project, I want to read the data model in one place, so that I do not have to reconstruct it from migrations, handlers, and ADRs before I can change anything.
2. As a developer joining the project, I want to know which rules the database enforces and which the server enforces, so that I know where I can rely on a rejected write and where I have to look at the handler.
3. As a developer joining the project, I want to see the relationship between a conversation, its turns, and its parts, so that I understand why a conversation is a tree rather than a list.
4. As a developer joining the project, I want to know that the system prompt lives in the tree rather than on the conversation row, so that I do not add a second copy of it.
5. As a developer joining the project, I want to know that ids are text rather than UUIDs, so that I do not "fix" the column type and break the client's optimistic message ids.
6. As a developer joining the project, I want to know that a summary is derived from the turns it covers rather than being a turn itself, so that I do not add it to the tree.
7. As a developer joining the project, I want to know why a fork creates a sibling rather than a child, so that I do not reintroduce the two-consecutive-user-turns problem.
8. As a developer joining the project, I want to know that the first message of a conversation cannot be forked, so that I understand why the server refuses it.
9. As a developer changing a route, I want a mapping from each route to the tables it touches, so that I know what a change to one does to the other.
10. As a developer changing a route, I want to know that the path and the branch-relevant summaries are computed in Rust rather than in SQL, so that I know where the boundary is.
11. As a developer changing the schema, I want to know that the turns are append-only except for the system turn's prompt text, so that I know which writes are legitimate.
12. As a developer changing the schema, I want to know what deleting a conversation, a turn, a user, or a summary actually does, so that I do not promise the user a deletion the database will refuse.
13. As a developer changing the schema, I want to know that the context window is carried by the model row, so that I do not look for it in the provider or in the app.
14. As a developer changing the schema, I want to know that the model id on a turn is a snapshot and not a pointer to the conversation's current model, so that I do not rewrite history when the user switches models.
15. As a reviewer, I want to know that the effective schema was checked against a running database and not only against the migration files, so that I trust the document to describe what is deployed.
16. As a reviewer, I want to know when the deployed database and the repository's migrations disagree, so that I can decide whether the disagreement is drift or intent.
17. As a reviewer, I want to know that the deployed database cannot be started against by the current server, so that I understand why the local app is down.
18. As a reviewer, I want to know that the deployed model catalogue is ahead of the seeded one and serves a model the migrations do not mention, so that I do not assume the seeded catalogue is the live one.
19. As an agent asked to add a column, I want the current columns, types, defaults, and constraints of every table, so that my change starts from the real schema rather than from the plan document.
20. As an agent asked to add a column, I want the indexes that exist, so that I do not add a redundant one.
21. As an agent asked to change how a turn is stored, I want the invariants that hold across the existing data, so that my change does not violate rows that are already there.
22. As an agent asked to write a migration, I want to know how the migrations are applied and validated, so that I know what happens if a migration file is edited after it has been applied.
23. As an agent asked to write a migration, I want to know that the ledger rejects an applied migration whose file has gone missing, so that I understand the failure mode.
24. As a user of the desktop app, I want the data my conversations are stored in to be stable and append-only, so that the transcript I see is what was said.
25. As a user of the desktop app, I want a compacted conversation to keep every turn that was said, so that shortening the agent's view does not shorten my history.
26. As a user of the desktop app, I want my conversation's model choice remembered, so that a later run uses the model I picked rather than the one I picked earlier.
27. As a user of the desktop app, I want deleting a conversation to take its turns with it, so that nothing of mine is left behind in the database.
28. As a user of the desktop app, I want the server to hold no copy of my LLM credential, so that compromising the server does not compromise my model access.
29. As an operator, I want the server to start cleanly against a database that the migrations fully describe, so that a deployment is reproducible from the repository alone.
30. As an operator, I want to know that the deployed database carries an applied migration with no file, so that I can decide whether to restore the file or rebuild the database.
31. As an operator, I want the served model's context window recorded in the catalogue, so that the app can shorten the agent's view before the provider refuses the request.

## Implementation Decisions

- **The deliverable is a document, not a change.** No migration is added, no
  route is touched, no data is moved. The document is added under the
  project's `docs/` directory alongside the plan and the ADRs, and is written
  from the migration files, the conversation route handlers, and the running
  `agent_demo` database.

- **The document describes the current effective shape only.** The history of
  how the schema reached that shape — the prompt's move out of the
  conversation row, the summaries table's arrival — is not restated. The
  reasons are already recorded in the ADRs and in the migrations' own
  comments; the document links to them rather than duplicating them. What
  survives is the *reason* for a shape, where a reader would otherwise take
  it for an arbitrary choice.

- **The entities are the six tables, named in the domain's vocabulary.**
  Conversation, Turn, Part and Summary, per the glossary. "Message" is not
  used: the UI layer's vocabulary stops at the frontend boundary.

- **The tree is the model.** A conversation owns a tree of turns; the system
  turn is the root; a turn's `parent_turn_id` is its only structural link; a
  conversation names its active branch with a single pointer. A fork adds a
  sibling to the turn it forks from, so the two branches share everything
  above the branch point.

- **The effective schema, as it stands:**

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
      id                   TEXT PRIMARY KEY,
      owner_id             TEXT NOT NULL REFERENCES users(id),
      title                TEXT NOT NULL DEFAULT 'New conversation',
      model_id             TEXT NOT NULL REFERENCES models(id),
      current_leaf_turn_id TEXT,               -- the active branch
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

  CREATE INDEX turns_conversation_idx   ON turns (conversation_id);
  CREATE INDEX turns_parent_idx         ON turns (parent_turn_id);
  CREATE INDEX parts_turn_idx           ON parts (turn_id, ordinal);
  CREATE INDEX summaries_conversation_idx ON summaries (conversation_id);
  ```

  This block is the effective shape after the four migrations, and it is
  identical in structure to the running database — a schema-only dump of a
  database built from those files diffs clean against the deployed one.

- **Invariants are split by who enforces them.** The schema enforces: the
  part kinds, the turn roles, the existence of every referenced model, user
  and turn, the uniqueness of a part's ordinal within its turn, the
  uniqueness of a summary per cut point, and the cascade from a conversation
  to its turns, their parts and its summaries. The application enforces:
  exactly one system turn per conversation and its being the root; a turn's
  parent belonging to the same conversation; a fork starting from a user turn
  and hanging off a non-system parent; the prompt never being blank; the
  active-branch pointer naming a turn in the conversation.

  The split matters because the second list is where the schema is looser
  than the domain: **the database accepts a turn whose parent belongs to
  another conversation.** Nothing in the deployed data does this, and the fork
  handler derives the parent rather than trusting the client — but the
  turn-insertion route takes the parent from the request, so the rule is held
  by the handler and not by the schema. The document says so.

- **Ordering is a property of the tree.** There is no position column on
  turns; a path is reconstructed by walking up from the leaf. The sidebar
  preview does that in SQL with a recursive CTE; the conversation payload
  does it in Rust from the turns it has already loaded, and the same walk
  decides which summaries belong to the active branch.

- **Identifiers are text, and the client may supply them.** The UI owns the
  id of the message it renders optimistically, and it is passed down so the
  rendered message and the persisted turn are one row. A repeated id on the
  user-turn route is a retry and returns the existing turn.

- **A summary is keyed by the turn it covers through.** A prefix of a branch
  is named by its last turn, because every turn has one parent — so a turn
  and the path to it are the same thing. A summary is therefore valid for
  every branch passing through that turn and no other. The route returns the
  conversation's summaries filtered to the active path and ordered by depth,
  shallowest cut first.

- **The document maps every route onto the tables**, including which
  computations happen in SQL and which in Rust, so that the boundary between
  the server and the database is visible rather than assumed.

- **The document also states what is deliberately not stored**: the LLM
  credential, background tasks (the registry lives in the desktop app; only
  their results survive, as parts of turns), files, and per-run token usage.

- **The document records the drift between the deployed database and the
  repository's migrations**, and separates it from the schema description so
  that neither is mistaken for the other. Two findings are recorded: an
  applied migration with no file, and a model catalogue ahead of the seed.

- **The plan document's database section gets a pointer** to the new
  document, so that the two do not sit side by side as rival descriptions.

## Testing Decisions

- **A good test here checks the description against the system, not against
  the author's memory of it.** The subject of this work is a claim about the
  database; the way to disprove it is to ask the database. Every structural
  claim in the document is therefore checked by introspecting a running
  Postgres, not by reading the migration files and believing them.

- **The seam is the running database, plus the two other sources of truth
  that can disagree with it: the migration files and the route handlers.**
  There is no new seam introduced. The server's HTTP API is not the seam for
  this work — it would only report the schema indirectly, through payloads
  shaped by the routes' own concerns.

- **The schema was verified three ways.**
  1. *Introspection* — columns, types, nullability, defaults, constraints and
     indexes were read from `pg_catalog` on the running `agent_demo` database
     and compared against the migration files' contents.
  2. *A clean-room build* — a throwaway Postgres instance was created, the
     four migration files were applied to it in order, and its schema-only dump
     was diffed against the deployed database's. The diff is empty apart from
     the migration ledger and the dump's own random tokens, which establishes
     that the effective schema and the migrations describe the same structure.
  3. *Behavioural probes* — the cascade and refusal rules were exercised
     against the clean-room instance rather than inferred from the DDL:
     deleting a conversation cascaded to its turns, parts and summaries;
     deleting a turn that had children was refused; deleting a user who owned
     conversations was refused; a turn whose model was not in the catalogue
     was refused; a part with an unknown kind was refused; and a turn whose
     parent belonged to another conversation was **accepted**, which is the
     one gap the document calls out.

- **The invariants were checked against the real data**, not just stated: of
  15 conversations and 161 turns in the deployed database, every conversation
  has exactly one system turn, every root turn is that system turn, no turn's
  parent lies in another conversation, no summary covers a turn outside its
  conversation, all five summaries cover a turn on their conversation's active
  branch, and every part populates exactly one of its text and data columns.

- **The failure mode is verified by running it, not by reasoning about it.**
  The server was built from the current source and started against the
  deployed database; it exits with *"migration 5 was previously applied but is
  missing in the resolved migrations"*. The document records that as a
  current fact about the deployment rather than a prediction.

- **There is no test suite to extend.** The server crate has no tests, and
  this work adds none: it adds a document, and the document's correctness is
  established by the verification above rather than by a regression test. A
  future migration that changes the schema should re-run the introspection and
  the clean-room diff, and that procedure is written down in the document's
  own notes so it can be repeated.

## Out of Scope

- **Restoring the missing migration file, or otherwise repairing the drift
  between the deployed database and the repository's migrations.** The
  drift is recorded, not fixed. Which way to reconcile it — restore the file,
  rebuild the database from the migrations, or accept the deployed catalogue
  as the truth — is a decision with consequences for the seeded data, and it
  belongs in its own issue.
- **Changing the schema.** No column, constraint, index or table is added,
  altered or dropped.
- **Changing the data model's shape.** The tree, the active-branch pointer,
  the summary's key, the text-typed ids and the append-only rule are all
  described as they are.
- **Changing the API.** No route, payload or status code changes.
- **Writing a data-modeling ADR.** The decisions behind the shape are already
  recorded in the existing ADRs; this work summarises them and links to them.
- **Documenting the desktop app's data.** The task registry, the per-run token
  accounting and the LLM credential are mentioned only to say where they
  deliberately are not.
- **Adding automated schema tests to the server crate.** There are none
  today, and the verification this work needs is introspective rather than
  behavioural.

## Further Notes

- The document is written to be read before a schema change and after one. It
  is the place that says what the tables are; the ADRs are the place that
  says why they ended up that way.

- Two things in this work turned out to be worth saying plainly, because both
  are the kind of thing a reader would otherwise have to discover by hitting
  it.

  The server **does not currently start** against the deployed database. The
  deployed ledger holds an applied fifth migration whose file is absent from
  the migrations directory and from the whole git history; the four committed
  files are unmodified — their checksums match the ledger exactly — so the
  missing file is the entire drift. The server refuses to start rather than
  running on a schema it cannot account for, which is the right behaviour and
  is worth the outage.

  The **deployed model catalogue is ahead of the migrations.** The live
  catalogue holds the model this deployment actually serves, with a window
  measured against it, where the migrations seed a different model and set a
  window for a third one that exists in neither place. A fresh database built
  from the migrations therefore serves a different model from the one the
  running deployment serves — which is a second, quieter reason the drift
  matters beyond the startup failure.

- The document's structural claims were confirmed against the running
  database, so the description of the *structure* is not merely a restatement
  of the migration files. That distinction mattered: it is what turned up the
  missing migration and the catalogue difference, neither of which is visible
  from the repository.
