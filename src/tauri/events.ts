/** The events the desktop app streams over the Tauri channel. */
export type AgentEvent =
  | { type: 'runStarted'; turn_id: string }
  /**
   * The agent's view of the branch is being shortened: the agent is being
   * given a summary of the branch's older turns.
   *
   * This is a note for the user rather than part of the conversation: the
   * summary itself is not a turn, and the turns it covers are unchanged.
   */
  | { type: 'compactionStarted'; attempt: CompactionAttempt }
  /** The agent's view of the branch has been shortened. */
  | { type: 'compactionFinished' }
  | { type: 'blockStarted'; kind: string }
  | { type: 'textDelta'; text: string }
  | { type: 'reasoningDelta'; text: string }
  | { type: 'blockEnded'; kind: string }
  | {
      type: 'toolCall';
      tool_call_id: string;
      tool_name: string;
      input: unknown;
    }
  | {
      type: 'toolResult';
      tool_call_id: string;
      tool_name: string;
      output: unknown;
      is_error: boolean;
    }
  | { type: 'runFinished'; status: string }
  | { type: 'error'; message: string };

/**
 * Why the agent's view of the branch is being shortened.
 *
 * The conversation itself is not shortened either way: it is the agent's view
 * of it that is, and this says which of the two occasions it is.
 *
 * - `planned` — the branch does not fit the model's window, so it is
 *   shortened before the run starts.
 * - `retry` — the provider refused the request as too long, so the branch is
 *   shortened again and the run is tried once more.
 */
export type CompactionAttempt = 'planned' | 'retry';
