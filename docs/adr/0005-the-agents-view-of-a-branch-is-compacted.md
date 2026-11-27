# The agent's view of a branch is compacted, not the conversation

A model's context window is finite, so a long conversation eventually no longer fits. We decided that what gets shortened is **the agent's view of the active branch**: the desktop app sends the agent a summary of the branch's older turns in place of those turns, and the conversation itself is left exactly as it was.

## The shape of it

A **summary** covers a prefix of a branch and is keyed by the turn it covers through (`upto_turn_id`). A prefix of a branch is named by its last turn — every turn has one parent, so a turn and the path to it are the same thing — so a summary is valid for every branch that passes through that turn and for no other. A fork made below a summary's cut inherits it; a fork made above it does not.

The summary is written by the conversation's own model, as a second system message, so that it rides with the preamble in the provider's `system` array. It is stored in its own table beside the tree, and the server returns the summaries of the active branch along with the conversation.

The window belongs to the model: `models.context_window` says how many tokens the model can hold at once, and the branch is measured against it. Nothing else in the stack knows the number — the provider's model list carries ids only, and rig's catalogue knows the Claude models and a few Ollama ones but not the model this app talks to — so the catalogue carries it, and a model it does not know gets a conservative one.

## Considered Options

- **Rewrite the conversation** — replace the old turns with a summary in the tree, so the conversation itself becomes shorter. Rejected: turns are append-only, the transcript is the user's record of what was said, and a summary is the *model's* loss rather than the conversation's. The loss would also be invisible.
- **Truncate rather than summarise** — drop the oldest turns and keep the rest. Rejected: the model loses the thread entirely and answers the latest question in a vacuum.
- **Compact to a fixed fraction of the window** — keep a quarter of the budget raw and summarise the rest. Rejected: it throws away far more than it needs to. A summary stands in for what the model loses, so the design minimises the loss and seals only the minimum.
- **Let the user ask for a compaction** — a "compact now" control. Rejected: with nothing over budget there is no minimum to seal, so it would be a second rule with different behaviour rather than the same rule applied on demand. The `context_window` column is the lever instead: lower it and the same path runs.
- **Store the summary in the tree as a new turn role** — rejected: the tree's shape is `system → user → agent → …`, and a summary node breaks the alternation the model's history depends on.
- **Never store the summary** — recompute it on every run that needs it. Rejected: the summary costs an LLM call, and the model should see the same context for the same conversation.

## Consequences

The transcript and the agent's view can disagree. A marker on the turn the summary covers through says so, in the same place the branch switcher sits: the boundary carries the marker.

The user is told while the agent's view is being shortened, not only afterwards. A summary takes a few seconds to write, and the silence would otherwise read as a hang. What the notice says is that the agent's view is being shortened, not that the conversation is: the conversation is not shortened, and a notice claiming otherwise would be the same loss in the other direction.

The size of the branch is measured, not guessed. The provider reports `usage.input_tokens` on every response and rig surfaces it, so the size of the previous request is known exactly; what that leaves over — the tool schemas and the tokeniser's slack — is measured once and carried forward. The provider's own refusal ("maximum context length is 262144 tokens") is the net under all of it: a request that turns out to be too long is caught, compacted, and retried.

A run that overflows part-way is only retried when no tool has run yet: the tool would run again, and the task it started would run twice.

A conversation that cannot be summarised in one piece cannot be compacted: the material the summariser would be given does not fit the summariser's own room. That is reported rather than attempted.

A summary that cannot be written fails the run, rather than the run continuing with a history that quietly lost its oldest turns. The failure is recorded as an agent turn, like any other.
