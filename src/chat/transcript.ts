import type { ChatMessage } from '@mui/x-chat/core';

import type { Turn } from '../tauri/commands';

/**
 * The turns of a branch above the given turn.
 *
 * A fork takes the place of the turn it forks from: the new turn is that
 * turn's sibling, so the branch that is left is the one that runs up to the
 * turn above it. The forked turn and its reply leave the branch.
 */
export function branchAbove(path: Turn[], turnId: string): Turn[] {
  const index = path.findIndex((turn) => turn.id === turnId);

  return index === -1 ? path : path.slice(0, index);
}

/**
 * The messages that belong to the conversation on screen.
 *
 * A run that was left behind when the user switched conversation keeps
 * delivering messages for a moment, and they have nothing to add to the
 * transcript of the conversation that is now on screen.
 */
export function forConversation(
  runtime: ChatMessage[],
  conversationId: string | undefined,
): ChatMessage[] {
  if (!conversationId) {
    return [];
  }

  return runtime.filter(
    (message) => message.conversationId === conversationId,
  );
}

/**
 * The turns the server has not seen yet: the one being sent and the reply
 * being streamed.
 *
 * The runtime's list is whatever was on screen plus whatever is being sent
 * now. Everything in it that the server knows about is either already on the
 * branch or belongs to a branch that was left behind, so only the unknown
 * turns belong in the transcript.
 */
export function unsavedTurns(
  runtime: ChatMessage[],
  known: Set<string>,
): ChatMessage[] {
  return runtime.filter((message) => !known.has(message.id));
}
