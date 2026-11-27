import { Channel, invoke } from '@tauri-apps/api/core';

import type { AgentEvent } from './events';

export interface User {
  id: string;
  username: string;
}

export interface Model {
  id: string;
  display_name: string;
}

export interface Conversation {
  id: string;
  title: string;
  system_prompt: string;
  model_id: string;
  current_leaf_turn_id: string | null;
  created_at: string;
  updated_at: string;
  preview: string | null;
}

export type PartKind = 'text' | 'reasoning' | 'tool_call' | 'tool_result' | 'error';

export interface Part {
  id: string;
  turn_id: string;
  ordinal: number;
  kind: PartKind;
  text: string | null;
  data: Record<string, unknown> | null;
}

export interface Turn {
  id: string;
  conversation_id: string;
  parent_turn_id: string | null;
  role: 'user' | 'agent';
  system_prompt: string;
  model_id: string;
  created_at: string;
  parts: Part[];
}

export interface ConversationDetail {
  conversation: Conversation;
  /** Every turn, including turns on other branches. */
  turns: Turn[];
  /** The active branch's turns, oldest first. */
  path: Turn[];
}

export const login = (username: string, password: string) =>
  invoke<User>('login', { username, password });

export const logout = () => invoke<void>('logout');

export const listModels = () => invoke<Model[]>('list_models');

export const listConversations = () => invoke<Conversation[]>('list_conversations');

export const createConversation = (input: {
  title?: string;
  system_prompt?: string;
  model_id?: string;
}) =>
  invoke<Conversation>('create_conversation', {
    title: input.title ?? null,
    systemPrompt: input.system_prompt ?? null,
    modelId: input.model_id ?? null,
  });

export const getConversation = (id: string) =>
  invoke<ConversationDetail>('get_conversation', { id });

export const updateConversation = (
  id: string,
  patch: { title?: string; system_prompt?: string; model_id?: string },
) =>
  invoke<Conversation>('update_conversation', {
    id,
    title: patch.title ?? null,
    systemPrompt: patch.system_prompt ?? null,
    modelId: patch.model_id ?? null,
  });

export const switchBranch = (conversationId: string, leafTurnId: string) =>
  invoke<Conversation>('switch_branch', { conversationId, leafTurnId });

export const deleteConversation = (id: string) =>
  invoke<void>('delete_conversation', { id });

export const sendMessage = (
  conversationId: string,
  content: string,
  userMessageId: string,
  onEvent: Channel<AgentEvent>,
) =>
  invoke<void>('send_message', {
    conversationId,
    content,
    userMessageId,
    onEvent,
  });

export const forkMessage = (
  conversationId: string,
  forkFromTurnId: string,
  content: string,
  userMessageId: string,
  onEvent: Channel<AgentEvent>,
) =>
  invoke<void>('fork_message', {
    conversationId,
    forkFromTurnId,
    content,
    userMessageId,
    onEvent,
  });

export const cancelRun = (conversationId: string) =>
  invoke<void>('cancel_run', { conversationId });
