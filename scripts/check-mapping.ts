/**
 * Checks the mapping from the app's agent events to MUI X Chat chunks, and
 * from stored turns to message parts.
 *
 * These are the two translations the live UI depends on, and neither needs a
 * browser to exercise, so they are checked directly:
 *
 *     pnpm run check:mapping
 */

import { ChunkMapper } from '../src/chat/mapEvents';
import { toMessageParts } from '../src/chat/mapParts';
import type { AgentEvent } from '../src/tauri/events';
import type { Turn } from '../src/tauri/commands';

let failures = 0;

function check(label: string, condition: boolean, detail?: unknown) {
  if (condition) {
    console.log(`  ok   ${label}`);
  } else {
    failures += 1;
    console.log(`  FAIL ${label}`);
    if (detail !== undefined) {
      console.log(`       ${JSON.stringify(detail)}`);
    }
  }
}

function mapAll(events: AgentEvent[]) {
  const mapper = new ChunkMapper();
  const chunks = events.flatMap((event) => mapper.map(event));
  return { chunks, mapper };
}

console.log('agent events -> chat chunks');

const { chunks } = mapAll([
  { type: 'runStarted', turn_id: 'turn-1' },
  { type: 'blockStarted', kind: 'reasoning' },
  { type: 'reasoningDelta', text: 'thinking' },
  { type: 'blockEnded', kind: 'reasoning' },
  { type: 'blockStarted', kind: 'text' },
  { type: 'textDelta', text: 'hello' },
  { type: 'blockEnded', kind: 'text' },
  {
    type: 'toolCall',
    tool_call_id: 'call-1',
    tool_name: 'sum',
    input: { a: 2, b: 3 },
  },
  {
    type: 'toolResult',
    tool_call_id: 'call-1',
    tool_name: 'sum',
    output: { sum: 5 },
    is_error: false,
  },
  { type: 'runFinished', status: 'completed' },
]);

check(
  'the first chunk starts the message',
  chunks[0]?.type === 'start' && chunks[0]?.messageId === 'turn-1',
  chunks[0],
);

check(
  'reasoning opens and closes',
  chunks.some((c) => c.type === 'reasoning-start') &&
    chunks.some((c) => c.type === 'reasoning-delta') &&
    chunks.some((c) => c.type === 'reasoning-end'),
);

check(
  'text opens and closes',
  chunks.some((c) => c.type === 'text-start') &&
    chunks.some((c) => c.type === 'text-delta') &&
    chunks.some((c) => c.type === 'text-end'),
);

const toolStart = chunks.find((c) => c.type === 'tool-input-start');
check(
  'the tool call is dynamic, so it renders as a tool card',
  toolStart?.type === 'tool-input-start' && toolStart?.dynamic === true,
  toolStart,
);

const toolInput = chunks.find((c) => c.type === 'tool-input-available');
check(
  'the tool input carries what the model asked for',
  toolInput?.type === 'tool-input-available' &&
    JSON.stringify(toolInput?.input) === '{"a":2,"b":3}',
  toolInput,
);

const toolOutput = chunks.find((c) => c.type === 'tool-output-available');
check(
  'the tool result is delivered',
  toolOutput?.type === 'tool-output-available' &&
    toolOutput?.toolCallId === 'call-1',
  toolOutput,
);

const finish = chunks[chunks.length - 1];
check(
  'the stream ends with a terminal chunk',
  finish?.type === 'finish' && finish?.messageId === 'turn-1',
  finish,
);

console.log('\nstored turns -> message parts');

const turn: Turn = {
  id: 'turn-1',
  conversation_id: 'c-1',
  parent_turn_id: null,
  role: 'agent',
  system_prompt: '',
  model_id: 'gpt-oss:20b',
  created_at: '2026-01-01T00:00:00.000Z',
  parts: [
    { id: 'p1', turn_id: 'turn-1', ordinal: 0, kind: 'reasoning', text: 'hmm', data: null },
    { id: 'p2', turn_id: 'turn-1', ordinal: 1, kind: 'tool_call', text: null, data: { tool_call_id: 'call-1', tool_name: 'sum', input: { a: 2, b: 3 } } },
    { id: 'p3', turn_id: 'turn-1', ordinal: 2, kind: 'tool_result', text: null, data: { tool_call_id: 'call-1', tool_name: 'sum', output: { sum: 5 }, is_error: false } },
    { id: 'p4', turn_id: 'turn-1', ordinal: 3, kind: 'text', text: 'the answer is 5', data: null },
  ],
};

const parts = toMessageParts(turn);

check(
  'the reasoning becomes a reasoning part',
  parts.some((p) => p.type === 'reasoning' && p.text === 'hmm'),
  parts,
);

check(
  'a step boundary precedes the tool call',
  parts.findIndex((p) => p.type === 'step-start') <
    parts.findIndex((p) => p.type === 'dynamic-tool'),
  parts,
);

const toolPart = parts.find((p) => p.type === 'dynamic-tool');
check(
  'the tool result is folded into the tool call',
  toolPart?.type === 'dynamic-tool' &&
    toolPart.toolInvocation.state === 'output-available' &&
    JSON.stringify(toolPart.toolInvocation.output) === '{"sum":5}',
  toolPart,
);

check(
  'the answer is the last part',
  parts[parts.length - 1]?.type === 'text',
  parts,
);

console.log(
  failures === 0
    ? '\nAll mapping checks passed.'
    : `\n${failures} mapping check(s) failed.`,
);

(globalThis as unknown as { process: { exit(code: number): void } }).process.exit(
  failures === 0 ? 0 : 1,
);
