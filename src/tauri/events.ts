/** The events the desktop app streams over the Tauri channel. */
export type AgentEvent =
  | { type: 'runStarted'; turn_id: string }
  /**
   * The branch is too long for the model's window, so the agent is being
   * given a summary of its older turns before the run starts.
   *
   * This is a note for the user rather than part of the conversation: the
   * summary itself is not a turn, and the turns it covers are unchanged.
   */
  | { type: 'compacting' }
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
