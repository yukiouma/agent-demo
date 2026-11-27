# Fork branches inside a conversation rather than starting a new one

The original draft defined a fork as "create a new user turn and share the parent turns", which we read as creating a *new conversation* that copies or references the parent turns. We decided instead that a fork stays inside its conversation: turns form a tree, the conversation keeps a single identity, and a fork adds a sibling branch off a user turn.

## Branch point

Forking a user turn `U1` creates a new user turn `U2'` **as a sibling of `U1`** — a child of `U1`'s parent `A0`, the agent turn above it. The fork takes the place of the turn it forks from: the branch runs `… → A0 → U2' → A2'`, and `U1` and its reply `A1` leave the branch. `A0` is the branch point, and it has two children: `U1`, which starts the branch the user left, and `U2'`, which starts the new one.

An earlier version of this decision made `U2'` a *child* of `U1` instead, so that `U1` stayed on the fork path. It was rejected because it leaves the original question on screen next to its replacement, and because the model then receives the original question and the replacement one after another — two consecutive user turns, which the provider tolerates but the real Anthropic API would not.

Under the sibling rule the tree alternates strictly between user and agent turns, so that problem does not arise: the agent's history for a fork is everything above `A0`, and the fork's own question is the only user turn in it.

**The first message of a conversation cannot be forked.** The branch point for a fork of it would be the system turn, which is a setting rather than something shown in the transcript, so the switcher would land on something the user cannot see and there would be no way back to the branch they left. The server refuses it and the app does not offer the fork.

## Considered Options

- **New conversation with copied turns** — keeps turns strictly append-only and single-parent, and needs no parent pointer in the schema. Rejected because a fork would then be indistinguishable from "start a new conversation", and the shared history would be a copy rather than genuinely shared.
- **New conversation referencing shared turns via a join table** — avoids copying, but buys nothing over copying at demo scale and adds a second many-to-many relation to reason about.
- **Branch within the conversation (chosen)** — the conversation owns a tree of turns; a fork creates a new branch from a user turn; both branches reference the same ancestor turns.
- **The new turn as a child of the forked turn** — keeps the forked question on the fork path, at the cost of the original question staying on screen beside its replacement and the model seeing both. Rejected for the reasons above.

## Consequences

Reads of a conversation are no longer a simple ordered list. The conversation row stores the **active leaf turn**, so the server knows which branch a new message continues and which branch the prompt is built from; the client shows a branch switcher on any turn with more than one child, and the sidebar keeps one entry per conversation. The prompt sent to the model is the active branch's turns, not every turn in the conversation.

The server derives a fork's parent from the turn it forks from rather than taking it on trust, so the rule is in one place and cannot be bypassed by a client that computes it differently.
