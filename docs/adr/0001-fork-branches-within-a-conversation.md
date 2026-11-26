# Fork branches inside a conversation rather than starting a new one

The original draft defined a fork as "create a new user turn and share the parent turns", which we read as creating a *new conversation* that copies or references the parent turns. We decided instead that a fork stays inside its conversation: turns form a tree, the conversation keeps a single identity, and a fork adds a sibling branch off a user turn.

## Branch point

Forking a user turn `U1` creates a new user turn `U2'` **as a child of `U1`**, so `U1` and its ancestors are shared by both branches and the fork path is `U1 → U2' → A2'`. The original agent reply `A1` becomes a sibling of `U2'`. The alternative — making `U2'` a sibling of `U1` — was rejected because it drops `U1` from the fork path entirely, so forking the first user turn would produce a branch with no shared history and a fork message such as "actually, add a light mode instead" would have no referent.

A path may therefore contain two consecutive user turns (`U1`, then `U2'`). The provider accepts this without merging the messages, so the prompt builder keeps them as two distinct user messages rather than rewriting the user's words.

## Considered Options

- **New conversation with copied turns** — keeps turns strictly append-only and single-parent, and needs no parent pointer in the schema. Rejected because a fork would then be indistinguishable from "start a new conversation", and the shared history would be a copy rather than genuinely shared.
- **New conversation referencing shared turns via a join table** — avoids copying, but buys nothing over copying at demo scale and adds a second many-to-many relation to reason about.
- **Branch within the conversation (chosen)** — the conversation owns a tree of turns; a fork creates a new branch from a user turn; both branches reference the same ancestor turns.

## Consequences

Reads of a conversation are no longer a simple ordered list. The conversation row stores the **active leaf turn**, so the server knows which branch a new message continues and which branch the prompt is built from; the client shows a branch switcher on any turn with more than one child, and the sidebar keeps one entry per conversation. The prompt sent to the model is the active branch's turns, not every turn in the conversation.
