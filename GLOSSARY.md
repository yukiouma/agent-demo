# Demo Agent

A desktop agent that answers questions, calls tools, runs background jobs, and spawns sub-agents — built on a conversation tree so any exchange can be branched and re-explored.

## Language

**Conversation**:
A named, owned thread of turns. The unit the user browses in the sidebar; it holds a tree of turns.
_Avoid_: Thread, Session, Chat

**Turn**:
One node in a conversation's tree — the conversation's system prompt, a single user input, or one complete agent reply. The system prompt is the root of the tree, and every other turn hangs off it.
_Avoid_: Message, Chat Message, Entry

**Part**:
An ordered component of a turn — reasoning, text, a tool call, or a tool result. A turn is read as a whole set of parts; the system turn's text is the only part that is ever rewritten.
_Avoid_: Chunk, Block, Segment

**Fork**:
Starting a second branch that takes the place of a user turn, so the two share everything above it.
_Avoid_: Branch, Clone, Copy, Edit

**Branch**:
A root-to-leaf chain of turns within a conversation. A conversation may hold several; exactly one is active at a time.
_Avoid_: Path, Lineage, Thread

**Summary**:
The agent's account of the turns below a point on a branch, given to it in place of those turns when the branch no longer fits the model's context window. It is derived from the turns it covers and is not a turn of its own; those turns stay in the conversation.
_Avoid_: Digest, Condensation, Synopsis

**Compaction**:
Shortening the agent's view of a branch by replacing its older turns with a summary. The conversation itself is unchanged.
_Avoid_: Truncation, Pruning, Deletion

**Agent**:
The LLM-driven participant that produces turns and decides which tools to call.
_Avoid_: Assistant, Bot, Model

**Agent's view**:
What the agent is given of a branch on a run: the turns it still fits, and the summary standing in for the turns below them. It is shorter than the branch whenever the branch has been compacted, and the two can disagree.
_Avoid_: Context, History, Prompt

**Tool**:
A named capability the agent may invoke during a turn. Always runs without approval in this demo.
_Avoid_: Function, Command, Action

**Task**:
A long-running job the agent starts and returns from immediately. The agent later obtains the task's result and carries on.
_Avoid_: Job, Background Job, Future

**Sub-agent**:
A nested agent run invoked as a tool. It cannot create further sub-agents.
_Avoid_: Child Agent, Worker Agent, Delegate

> **Note — vocabulary clash with the UI layer.** MUI X Chat calls these `ChatMessage` and `ChatMessagePart`, and calls a conversation a "thread". That is the UI's vocabulary, not the domain's. Domain code says Turn, Part and Conversation; the mapping to MUI types happens only at the frontend boundary.
