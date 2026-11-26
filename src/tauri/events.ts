/** The events the desktop app streams over the Tauri channel. */
export type AgentEvent =
  | { type: 'runStarted'; turn_id: string }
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
