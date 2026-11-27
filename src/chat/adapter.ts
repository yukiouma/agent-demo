import { Channel } from '@tauri-apps/api/core';
import type { ChatAdapter, ChatMessage, ChatMessageChunk } from '@mui/x-chat/core';

import {
  cancelRun,
  forkMessage,
  sendMessage,
} from '../tauri/commands';
import type { AgentEvent, CompactionAttempt } from '../tauri/events';
import { ChunkMapper } from './mapEvents';

/** A compaction in progress: the agent's view of a branch is being shortened. */
export interface CompactionNotice {
  /** The conversation whose agent's view is being shortened. */
  conversationId: string;
  /** Why the view is being shortened. */
  attempt: CompactionAttempt;
}

export interface AdapterOptions {
  /** The conversation the message belongs to. */
  getConversationId: () => string | undefined;
  /** When set, the message takes the place of this turn, starting a branch. */
  getForkFrom?: () => string | undefined;
  /**
   * Called when a message is sent, before the run starts.
   *
   * The turn is the one the message takes the place of, or undefined when
   * the message continues the active branch.
   */
  onSendStart?: (forkFrom: string | undefined) => void;
  /**
   * Called when the agent's view of the branch is being shortened.
   *
   * This is a note for the user rather than part of the conversation.
   */
  onCompactionStarted?: (notice: CompactionNotice) => void;
  /**
   * Called when the agent's view of the branch has been shortened.
   *
   * The conversation is named so that a compaction in one conversation does
   * not clear the notice in another.
   */
  onCompactionFinished?: (conversationId: string) => void;
  /** Called once the run has finished and the turn has been saved. */
  onRunComplete?: (conversationId: string) => void;
}

/** The text of a user's message. */
function messageText(message: ChatMessage): string {
  return message.parts
    .filter((part): part is Extract<typeof part, { type: 'text' }> =>
      part.type === 'text',
    )
    .map((part) => part.text)
    .join('');
}

/**
 * The adapter MUI X Chat talks to.
 *
 * It returns a `ReadableStream` because that is what the chat runtime
 * expects; the Tauri channel delivers events into it as they arrive.
 */
export function createAdapter(options: AdapterOptions): ChatAdapter {
  return {
    async sendMessage({ message, signal }) {
      const content = messageText(message);
      const conversationId = options.getConversationId();

      if (!conversationId) {
        throw new Error('No conversation is selected.');
      }

      const forkFrom = options.getForkFrom?.();
      let closed = false;

      // The branch the turns on screen belong to is abandoned the moment a
      // fork is sent, so the transcript has to hear about it before the run
      // starts rather than after it finishes.
      options.onSendStart?.(forkFrom);

      const stream = new ReadableStream<ChatMessageChunk>({
        async start(controller) {
          const mapper = new ChunkMapper();
          const channel = new Channel<AgentEvent>();

          channel.onmessage = (event) => {
            if (closed) {
              return;
            }

            // The compaction notice is for the user, not for the message:
            // the summary is not a turn, and the turns it covers are
            // unchanged.
            if (event.type === 'compactionStarted') {
              options.onCompactionStarted?.({
                conversationId,
                attempt: event.attempt,
              });
              return;
            }

            if (event.type === 'compactionFinished') {
              options.onCompactionFinished?.(conversationId);
              return;
            }

            for (const chunk of mapper.map(event)) {
              try {
                controller.enqueue(chunk);
              } catch {
                closed = true;
                return;
              }
            }
          };

          try {
            if (forkFrom) {
              await forkMessage(
                conversationId,
                forkFrom,
                content,
                message.id,
                channel,
              );
            } else {
              await sendMessage(
                conversationId,
                content,
                message.id,
                channel,
              );
            }

            if (!closed) {
              // The runtime treats a stream that ends without a terminal
              // chunk as a failure, so one is always sent.
              if (!mapper.finished) {
                controller.enqueue({
                  type: 'finish',
                  messageId: mapper.messageId,
                  finishReason: 'stop',
                });
              }
              controller.close();
              closed = true;
            }
          } catch (error) {
            closed = true;
            controller.error(error);
          } finally {
            // The turn is saved whether the run finished, failed or was
            // stopped, so the transcript is re-read either way.
            options.onRunComplete?.(conversationId);
          }
        },

        cancel() {
          closed = true;
          void cancelRun(conversationId);
        },
      });

      signal.addEventListener(
        'abort',
        () => {
          closed = true;
          void cancelRun(conversationId);
        },
        { once: true },
      );

      return stream;
    },
  };
}
