import type { ChatMessagePart } from '@mui/x-chat/core';

import type { Turn } from '../tauri/commands';

export interface ToolCallData {
  tool_call_id: string;
  tool_name: string;
  input: unknown;
}

export interface ToolResultData {
  tool_call_id: string;
  tool_name: string;
  output: unknown;
  is_error: boolean;
}

/** The payload of the `data-branch` part, which renders the branch switcher. */
export interface BranchData {
  turnId: string;
  options: Array<{ turnId: string; label: string; active: boolean }>;
}

/**
 * Turns a stored turn into the message parts MUI renders.
 *
 * A tool call and its result are two rows in the database but one part in the
 * UI, so the result is folded into the call's part.
 */
export function toMessageParts(
  turn: Turn,
  branch?: BranchData,
): ChatMessagePart[] {
  const parts: ChatMessagePart[] = [];
  const toolParts = new Map<
    string,
    Extract<ChatMessagePart, { type: 'dynamic-tool' }>
  >();

  for (const part of turn.parts) {
    switch (part.kind) {
      case 'text':
        parts.push({ type: 'text', text: part.text ?? '', state: 'done' });
        break;

      case 'reasoning':
        parts.push({
          type: 'reasoning',
          text: part.text ?? '',
          state: 'done',
        });
        break;

      case 'tool_call': {
        const data = part.data as ToolCallData | null;
        if (!data) {
          break;
        }

        // A step boundary before each tool call: this is what makes the
        // transcript read like an agent's rather than a chat bot's.
        parts.push({ type: 'step-start' });

        const toolPart: Extract<ChatMessagePart, { type: 'dynamic-tool' }> = {
          type: 'dynamic-tool',
          toolInvocation: {
            toolCallId: data.tool_call_id,
            toolName: data.tool_name,
            state: 'input-available',
            input: data.input,
          },
        };

        toolParts.set(data.tool_call_id, toolPart);
        parts.push(toolPart);
        break;
      }

      case 'tool_result': {
        const data = part.data as ToolResultData | null;
        if (!data) {
          break;
        }

        const toolPart = toolParts.get(data.tool_call_id);
        if (toolPart) {
          toolPart.toolInvocation.state = data.is_error
            ? 'output-error'
            : 'output-available';
          toolPart.toolInvocation.output = data.output;
          if (data.is_error) {
            toolPart.toolInvocation.errorText = 'The tool failed.';
          }
        }
        break;
      }

      case 'error':
        parts.push({
          type: 'text',
          text: part.text ?? 'Something went wrong.',
          state: 'done',
        });
        break;

      default:
        break;
    }
  }

  if (branch && branch.options.length > 1) {
    parts.push({ type: 'data-branch', data: branch });
  }

  return parts;
}

/** The turns that hang off a given turn. */
export function childrenOf(turns: Turn[], turnId: string): Turn[] {
  return turns.filter((turn) => turn.parent_turn_id === turnId);
}
