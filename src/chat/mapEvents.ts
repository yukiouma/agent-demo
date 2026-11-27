import type { ChatMessageChunk } from '@mui/x-chat/core';

import type { AgentEvent } from '../tauri/events';

/**
 * Turns the app's agent events into MUI X Chat chunks.
 *
 * The backend speaks its own protocol, so the frontend owns this translation.
 * The mapper keeps the small amount of state the protocol needs: which text
 * and reasoning blocks are currently open, and the id of the turn being
 * streamed.
 */
export class ChunkMapper {
  private turnId = '';

  private readonly counters: Record<string, number> = {};

  private readonly open: Record<string, string | undefined> = {};

  private isFinished = false;

  get messageId(): string {
    return this.turnId;
  }

  get finished(): boolean {
    return this.isFinished;
  }

  map(event: AgentEvent): ChatMessageChunk[] {
    switch (event.type) {
      case 'runStarted':
        // A run that is retried after the branch was compacted announces
        // itself again. The message it belongs to is already open, so there
        // is nothing to start.
        if (this.turnId === event.turn_id) {
          return [];
        }

        this.turnId = event.turn_id;
        return [{ type: 'start', messageId: event.turn_id }];

      case 'blockStarted': {
        const id = this.nextBlockId(event.kind);
        this.open[event.kind] = id;
        return [{ type: `${event.kind}-start`, id } as ChatMessageChunk];
      }

      case 'textDelta':
        return [
          {
            type: 'text-delta',
            id: this.openId('text'),
            delta: event.text,
          },
        ];

      case 'reasoningDelta':
        return [
          {
            type: 'reasoning-delta',
            id: this.openId('reasoning'),
            delta: event.text,
          },
        ];

      case 'blockEnded':
        return [
          {
            type: `${event.kind}-end`,
            id: this.open[event.kind] ?? '',
          } as ChatMessageChunk,
        ];

      case 'toolCall':
        return [
          {
            type: 'tool-input-start',
            toolCallId: event.tool_call_id,
            toolName: event.tool_name,
            dynamic: true,
          },
          // The `dynamic` flag is not in the chunk's type when no tools are
          // registered, so it is cast here. The part is already created by
          // the `tool-input-start` chunk above.
          {
            type: 'tool-input-available',
            toolCallId: event.tool_call_id,
            toolName: event.tool_name,
            input: event.input,
            dynamic: true,
          } as ChatMessageChunk,
        ];

      case 'toolResult':
        return [
          {
            type: 'tool-output-available',
            toolCallId: event.tool_call_id,
            output: event.output,
          },
        ];

      case 'runFinished':
        this.isFinished = true;
        return [
          {
            type: 'finish',
            messageId: this.turnId,
            finishReason: event.status,
          },
        ];

      case 'error':
        this.isFinished = true;
        return [{ type: 'abort', messageId: this.turnId }];

      default:
        return [];
    }
  }

  private nextBlockId(kind: string): string {
    const next = (this.counters[kind] ?? 0) + 1;
    this.counters[kind] = next;
    return `${this.turnId || 'agent'}-${kind}-${next}`;
  }

  private openId(kind: string): string {
    if (!this.open[kind]) {
      this.open[kind] = this.nextBlockId(kind);
    }
    return this.open[kind] as string;
  }
}
