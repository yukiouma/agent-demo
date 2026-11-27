import type { ChatMessage, ChatMessagePart } from '@mui/x-chat/core';

import type { ConversationDetail, Summary, Turn } from '../tauri/commands';

export const agentUser = {
  id: 'agent',
  displayName: 'Agent',
  role: 'assistant' as const,
};

export const youUser = { id: 'you', displayName: 'You', role: 'user' as const };

/**
 * The messages MUI renders from a branch.
 *
 * The system turn is not a message: the prompt is a setting, and the
 * settings panel shows it. The transcript starts with what was said rather
 * than with how the agent was told to behave.
 *
 * The turn a summary covers through carries the marker that says so: the
 * agent is working from the summary rather than from the turns above.
 */
export function buildMessages(
  path: Turn[],
  branches: Branches,
  summaries: Summary[] = [],
): ChatMessage[] {
  const summarised = deepestSummary(path, summaries);

  return path
    .filter((turn) => turn.role !== 'system')
    .map((turn) => ({
      id: turn.id,
      conversationId: turn.conversation_id,
      role: turn.role === 'agent' ? ('assistant' as const) : ('user' as const),
      status: 'sent' as const,
      createdAt: turn.created_at,
      author: turn.role === 'agent' ? agentUser : youUser,
      parts: toMessageParts(
        turn,
        branches[turn.id],
        summarised?.upto_turn_id === turn.id ? summarised : undefined,
      ),
    }));
}

/**
 * The summary that covers the most of the branch.
 *
 * The summaries are cumulative — a later one continues an earlier one — so
 * the deepest cut is the one that says the most about what the agent no
 * longer sees.
 */
export function deepestSummary(
  path: Turn[],
  summaries: Summary[],
): Summary | undefined {
  const depth = new Map(path.map((turn, index) => [turn.id, index]));

  return summaries
    .filter((summary) => depth.has(summary.upto_turn_id))
    .sort(
      (a, b) =>
        (depth.get(a.upto_turn_id) as number) -
        (depth.get(b.upto_turn_id) as number),
    )
    .pop();
}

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

/** One branch that starts at a turn. */
export interface BranchOption {
  turnId: string;
  label: string;
  active: boolean;
}

/**
 * The branches that start at each turn, keyed by that turn's id.
 *
 * Only turns that have more than one child are branch points; the rest are
 * absent from the map.
 */
export type Branches = Record<string, BranchOption[]>;

/** The payload of the `data-branch` part, which renders the branch switcher. */
export interface BranchData {
  turnId: string;
  options: BranchOption[];
}

/**
 * The payload of the `data-summary` part, which marks the turn a summary
 * covers through.
 */
export interface SummaryData {
  uptoTurnId: string;
}

/**
 * Turns a stored turn into the message parts MUI renders.
 *
 * A tool call and its result are two rows in the database but one part in the
 * UI, so the result is folded into the call's part.
 *
 * A turn that is a branch point also carries the part that switches between
 * its branches, and the turn a summary covers through carries the part that
 * marks where the agent's view of the conversation was shortened.
 */
export function toMessageParts(
  turn: Turn,
  branch?: BranchOption[],
  summary?: Summary,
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

  if (branch) {
    parts.push({
      type: 'data-branch',
      data: { turnId: turn.id, options: branch } satisfies BranchData,
    });
  }

  if (summary) {
    parts.push({
      type: 'data-summary',
      data: { uptoTurnId: summary.upto_turn_id } satisfies SummaryData,
    });
  }

  return parts;
}

/** The turns that hang off a given turn. */
export function childrenOf(turns: Turn[], turnId: string): Turn[] {
  return turns.filter((turn) => turn.parent_turn_id === turnId);
}

/**
 * The branches hanging off each turn of the active path.
 *
 * A turn with more than one child is a branch point: the children are the
 * sibling branches that start there, and the one on the active path is the
 * branch the user is looking at.
 *
 * Each branch is identified by its leaf, not by the turn it starts at: a fork
 * that has been answered ends at the agent's reply, and switching to the
 * branch should show the whole of it.
 */
export function buildBranches(detail: ConversationDetail): Branches {
  const pathIds = new Set(detail.path.map((turn) => turn.id));
  const branches: Branches = {};

  for (const turn of detail.path) {
    const children = childrenOf(detail.turns, turn.id);

    if (children.length > 1) {
      branches[turn.id] = children.map((child) => ({
        turnId: leafOf(detail.turns, child.id),
        label: describe(child),
        active: pathIds.has(child.id),
      }));
    }
  }

  return branches;
}

/**
 * The leaf of a branch: the last turn in the chain that starts at `turnId`.
 *
 * The walk stops at a branch point rather than picking one of its branches,
 * because choosing between them is the user's call and not ours.
 */
export function leafOf(turns: Turn[], turnId: string): string {
  let current = turnId;

  // The walk is bounded by the number of turns: a cycle in the parent
  // pointers would otherwise loop forever.
  for (let step = 0; step <= turns.length; step += 1) {
    const children = childrenOf(turns, current);

    if (children.length !== 1) {
      return current;
    }

    current = children[0].id;
  }

  return current;
}

/**
 * The conversation's system prompt, which is the text of its system turn.
 *
 * The prompt is a turn, not a column: it is the root of the conversation's
 * tree, and every other turn hangs off it.
 */
export function systemPromptOf(path: Turn[]): string {
  const system = path.find((turn) => turn.role === 'system');

  if (!system) {
    return '';
  }

  return system.parts
    .filter((part) => part.kind === 'text')
    .map((part) => part.text ?? '')
    .join('\n');
}

/** A short label for a branch. */
function describe(turn: Turn): string {
  const text = turn.parts.find((part) => part.kind === 'text')?.text;

  if (text) {
    return text.length > 28 ? `${text.slice(0, 28)}…` : text;
  }

  return turn.role === 'user' ? 'your message' : "the agent's reply";
}
