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
import { buildBranches, buildMessages, systemPromptOf, toMessageParts } from '../src/chat/mapParts';
import type { BranchData } from '../src/chat/mapParts';
import { branchAbove, forConversation, unsavedTurns } from '../src/chat/transcript';
import type { AgentEvent } from '../src/tauri/events';
import type { ConversationDetail, Summary, Turn } from '../src/tauri/commands';
import type { ChatMessage } from '@mui/x-chat/core';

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

// The compaction events are a note for the user, not part of the message: the
// summary is not a turn, and the turns it covers are unchanged. So they map
// to no chunks at all, and the adapter takes them out of the stream before it
// reaches the mapper.
const { chunks: compactionChunks } = mapAll([
  { type: 'compactionStarted', attempt: 'planned' },
  { type: 'compactionFinished' },
]);

check(
  'the compaction is not part of the message',
  compactionChunks.length === 0,
  compactionChunks,
);

console.log('\nstored turns -> message parts');

const turn: Turn = {
  id: 'turn-1',
  conversation_id: 'c-1',
  parent_turn_id: null,
  role: 'agent',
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

console.log('\nturns -> branches');

// A conversation that has been forked: `u1` has two children, so it is a
// branch point, and the active path runs down the fork rather than the
// original reply.
function stubTurn(
  id: string,
  role: 'system' | 'user' | 'agent',
  parent: string | null,
  text: string,
): Turn {
  return {
    id,
    conversation_id: 'c-1',
    parent_turn_id: parent,
    role,
    model_id: 'gpt-oss:20b',
    created_at: '2026-01-01T00:00:00.000Z',
    parts: [{ id: `${id}-p1`, turn_id: id, ordinal: 0, kind: 'text', text, data: null }],
  };
}

const system = stubTurn('sys', 'system', null, 'You are a helpful assistant');
const u1 = stubTurn('u1', 'user', 'sys', 'add up 2 and 3');
const a1 = stubTurn('a1', 'agent', 'u1', 'the answer is 5');
// The fork takes the place of the turn it forks from, so it is its sibling:
// both hang off the system turn, which is the branch point.
const u2 = stubTurn('u2', 'user', 'sys', 'actually, add up 2 and 4');
const a2 = stubTurn('a2', 'agent', 'u2', 'the answer is 6');

const forked: ConversationDetail = {
  conversation: {
    id: 'c-1',
    title: 'add up',
    model_id: 'gpt-oss:20b',
    current_leaf_turn_id: 'a2',
    created_at: '2026-01-01T00:00:00.000Z',
    updated_at: '2026-01-01T00:00:00.000Z',
    preview: 'the answer is 6',
  },
  turns: [system, u1, a1, u2, a2],
  path: [system, u2, a2],
  summaries: [],
};

const branches = buildBranches(forked);

check(
  'the branch point lists both branches',
  branches.sys?.length === 2,
  branches,
);

check(
  'the branch the user is on is the active one',
  branches.sys?.find((option) => option.turnId === 'a2')?.active === true &&
    branches.sys?.find((option) => option.turnId === 'a1')?.active === false,
  branches.sys,
);

check(
  'a branch is labelled by the turn it starts at',
  branches.sys?.find((option) => option.turnId === 'a2')?.label === 'actually, add up 2 and 4',
  branches.sys,
);

check(
  'a branch is identified by its leaf, not by the turn it starts at',
  branches.sys?.find((option) => option.label === 'actually, add up 2 and 4')?.turnId === 'a2' &&
    branches.sys?.find((option) => option.label === 'add up 2 and 3')?.turnId === 'a1',
  branches.sys,
);

check(
  'a turn with one child is not a branch point',
  branches.a2 === undefined,
  branches,
);

console.log('\nthe system prompt');

check(
  'the prompt is the text of the system turn',
  systemPromptOf(forked.path) === 'You are a helpful assistant',
  systemPromptOf(forked.path),
);

check(
  'a conversation without a system turn has no prompt',
  systemPromptOf([u1, a1]) === '',
  systemPromptOf([u1, a1]),
);

const messages = buildMessages(forked.path, branches);

check(
  'the system turn is not a message',
  !messages.some((message) => message.id === system.id),
  messages.map((message) => message.id),
);

check(
  'the transcript starts with what was said',
  messages[0]?.id === u2.id,
  messages.map((message) => message.id),
);

console.log('\nthe summary');

const summary: Summary = {
  id: 'sum-1',
  conversation_id: 'c-1',
  upto_turn_id: u2.id,
  text: 'A summary of the earlier conversation.',
  created_at: '2026-01-01T00:00:00.000Z',
};

const summarised = buildMessages(forked.path, branches, [summary]);

const marker = summarised
  .find((message) => message.id === u2.id)
  ?.parts.find((part) => part.type === 'data-summary');

check(
  'the summary marks the turn it covers through',
  marker !== undefined,
  summarised.map((message) => message.id),
);

check(
  'the marker names the turn the summary covers through',
  (marker as { data?: { uptoTurnId?: string } })?.data?.uptoTurnId === u2.id,
  marker,
);

check(
  'a conversation without a summary carries no marker',
  messages.every((message) =>
    message.parts.every((part) => part.type !== 'data-summary'),
  ),
  messages.map((message) => message.id),
);

const twoSummaries = buildMessages(forked.path, branches, [
  summary,
  { ...summary, id: 'sum-2', upto_turn_id: a2.id },
]);

check(
  'the deepest summary is the one that marks',
  twoSummaries
    .find((message) => message.id === a2.id)
    ?.parts.some((part) => part.type === 'data-summary') === true &&
    twoSummaries
      .find((message) => message.id === u2.id)
      ?.parts.some((part) => part.type === 'data-summary') === false,
  twoSummaries.map((message) => message.id),
);

console.log('\nbranch points -> message parts');

const branchParts = toMessageParts(system, branches.sys);

check(
  'the branch point carries the switcher',
  branchParts[branchParts.length - 1]?.type === 'data-branch',
  branchParts,
);

check(
  'the switcher knows which branch is showing',
  (branchParts[branchParts.length - 1] as { data?: BranchData })?.data?.options
    ?.find((option) => option.active)?.turnId === 'a2',
  branchParts[branchParts.length - 1],
);

const plainParts = toMessageParts(a2);

check(
  'a turn that is not a branch point carries no switcher',
  plainParts.every((part) => part.type !== 'data-branch'),
  plainParts,
);

console.log('\nthe transcript shows one branch');

check(
  'a fork takes the place of the turn it forks from',
  branchAbove([system, u2, a2], 'u2').map((turn) => turn.id).join() === 'sys',
  branchAbove([system, u2, a2], 'u2'),
);

check(
  'a fork further down leaves the turns above it',
  branchAbove([system, u2, a2], 'a2').map((turn) => turn.id).join() === 'sys,u2',
  branchAbove([system, u2, a2], 'a2'),
);

check(
  'the branch above the first message keeps the system turn',
  branchAbove([system, u1, a1], 'u1').map((turn) => turn.id).join() === 'sys',
  branchAbove([system, u1, a1], 'u1'),
);

const known = new Set([system.id, u1.id, a1.id, u2.id, a2.id]);

const runtimeList = [
  { id: u1.id, role: 'user', conversationId: 'c-1', parts: [] },
  { id: a1.id, role: 'assistant', conversationId: 'c-1', parts: [] },
  { id: 'new-turn', role: 'user', conversationId: 'c-1', parts: [] },
] as unknown as ChatMessage[];

check(
  'the turns of the branch that was left behind are not shown',
  unsavedTurns(runtimeList, known).map((message) => message.id).join() ===
    'new-turn',
  unsavedTurns(runtimeList, known),
);

const strayList = [
  ...runtimeList,
  { id: 'other-conversation', role: 'user', conversationId: 'c-2', parts: [] },
] as unknown as ChatMessage[];

check(
  'a run left behind in another conversation is not shown',
  forConversation(strayList, 'c-1')
    .map((message) => message.id)
    .join() === 'u1,a1,new-turn',
  forConversation(strayList, 'c-1'),
);

check(
  'with no conversation on screen nothing is shown',
  forConversation(strayList, undefined).length === 0,
  forConversation(strayList, undefined),
);

console.log(
  failures === 0
    ? '\nAll mapping checks passed.'
    : `\n${failures} mapping check(s) failed.`,
);

(globalThis as unknown as { process: { exit(code: number): void } }).process.exit(
  failures === 0 ? 0 : 1,
);
