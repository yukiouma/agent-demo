import * as React from 'react';
import Box from '@mui/material/Box';
import Button from '@mui/material/Button';
import Divider from '@mui/material/Divider';
import MenuItem from '@mui/material/MenuItem';
import Stack from '@mui/material/Stack';
import TextField from '@mui/material/TextField';
import Typography from '@mui/material/Typography';
import { ChatBox } from '@mui/x-chat';
import type { ChatConversation, ChatMessage } from '@mui/x-chat/core';

import {
  createConversation,
  getConversation,
  listConversations,
  listModels,
  switchBranch,
  updateConversation,
} from '../tauri/commands';
import type {
  Conversation,
  ConversationDetail,
  Model,
  Turn,
  User,
} from '../tauri/commands';
import { createAdapter } from './adapter';
import { childrenOf, toMessageParts } from './mapParts';
import type { BranchData } from './mapParts';
import {
  BranchSwitcher,
  ChatActionsProvider,
  ForkButton,
  StepDivider,
} from './renderers';

const agentUser = { id: 'agent', displayName: 'Agent', role: 'assistant' as const };
const youUser = { id: 'you', displayName: 'You', role: 'user' as const };

interface ChatViewProps {
  user: User;
  onLogout: () => void;
}

/** Builds the message list MUI renders from the active branch. */
function buildMessages(detail: ConversationDetail): ChatMessage[] {
  const pathIds = new Set(detail.path.map((turn) => turn.id));

  return detail.path.map((turn) => {
    const children = childrenOf(detail.turns, turn.id);

    let branch: BranchData | undefined;
    if (children.length > 1) {
      branch = {
        turnId: turn.id,
        options: children.map((child) => ({
          turnId: child.id,
          label: describe(child),
          active: pathIds.has(child.id),
        })),
      };
    }

    const parts = toMessageParts(turn, branch);

    if (turn.role === 'user') {
      parts.push({ type: 'data-fork', data: { turnId: turn.id } });
    }

    return {
      id: turn.id,
      conversationId: turn.conversation_id,
      role: turn.role === 'agent' ? ('assistant' as const) : ('user' as const),
      status: 'sent' as const,
      createdAt: turn.created_at,
      author: turn.role === 'agent' ? agentUser : youUser,
      parts,
    };
  });
}

/** A short label for a branch. */
function describe(turn: Turn): string {
  const text = turn.parts.find((part) => part.kind === 'text')?.text;
  if (text) {
    return text.length > 28 ? `${text.slice(0, 28)}…` : text;
  }
  return turn.role === 'user' ? 'your message' : "the agent's reply";
}

export default function ChatView({ user, onLogout }: ChatViewProps) {
  const [models, setModels] = React.useState<Model[]>([]);
  const [conversations, setConversations] = React.useState<Conversation[]>([]);
  const [activeId, setActiveId] = React.useState<string | undefined>(undefined);
  const [messages, setMessages] = React.useState<ChatMessage[]>([]);
  const [forkParent, setForkParent] = React.useState<string | undefined>(undefined);
  const [error, setError] = React.useState<string | null>(null);
  const [notice, setNotice] = React.useState<string | null>(null);

  // The adapter is created once; it reads the current state through refs.
  const activeIdRef = React.useRef(activeId);
  const forkParentRef = React.useRef(forkParent);
  activeIdRef.current = activeId;
  forkParentRef.current = forkParent;

  const reloadConversations = React.useCallback(async () => {
    const list = await listConversations();
    setConversations(list);
    return list;
  }, []);

  const reloadConversation = React.useCallback(async (id: string) => {
    const detail = await getConversation(id);
    setMessages(buildMessages(detail));
    return detail;
  }, []);

  React.useEffect(() => {
    let cancelled = false;

    (async () => {
      try {
        const [available, list] = await Promise.all([
          listModels(),
          reloadConversations(),
        ]);
        if (cancelled) {
          return;
        }

        setModels(available);

        if (list.length > 0) {
          const first = list[0];
          setActiveId(first.id);
          await reloadConversation(first.id);
        }
      } catch (cause) {
        if (!cancelled) {
          setError(String(cause));
        }
      }
    })();

    return () => {
      cancelled = true;
    };
  }, [reloadConversations, reloadConversation]);

  const adapter = React.useMemo(
    () =>
      createAdapter({
        getConversationId: () => activeIdRef.current,
        getForkParent: () => forkParentRef.current,
        onRunComplete: () => {
          forkParentRef.current = undefined;
          setForkParent(undefined);
          void (async () => {
            await reloadConversations();
            const id = activeIdRef.current;
            if (id) {
              await reloadConversation(id);
            }
          })();
        },
      }),
    [reloadConversations, reloadConversation],
  );

  const handleSelectConversation = React.useCallback(
    async (id: string | undefined) => {
      if (!id) {
        return;
      }
      setError(null);
      setForkParent(undefined);
      setActiveId(id);
      try {
        await reloadConversation(id);
      } catch (cause) {
        setError(String(cause));
      }
    },
    [reloadConversation],
  );

  const handleNewConversation = React.useCallback(async () => {
    setError(null);
    try {
      const modelId = models[0]?.id;
      const created = await createConversation({ model_id: modelId });
      await reloadConversations();
      setActiveId(created.id);
      await reloadConversation(created.id);
    } catch (cause) {
      setError(String(cause));
    }
  }, [models, reloadConversations, reloadConversation]);

  const handleSwitchBranch = React.useCallback(
    async (turnId: string) => {
      const id = activeIdRef.current;
      if (!id) {
        return;
      }
      try {
        await switchBranch(id, turnId);
        await reloadConversations();
        await reloadConversation(id);
      } catch (cause) {
        setError(String(cause));
      }
    },
    [reloadConversations, reloadConversation],
  );

  const handleFork = React.useCallback((turnId: string) => {
    forkParentRef.current = turnId;
    setForkParent(turnId);
    setNotice(
      'Forking: the next message starts a new branch from that turn.',
    );
  }, []);

  const handleSettings = React.useCallback(
    async (patch: {
      title?: string;
      system_prompt?: string;
      model_id?: string;
    }) => {
      const id = activeIdRef.current;
      if (!id) {
        return;
      }
      try {
        await updateConversation(id, patch);
        await reloadConversations();
        await reloadConversation(id);
      } catch (cause) {
        setError(String(cause));
      }
    },
    [reloadConversations, reloadConversation],
  );

  const chatConversations: ChatConversation[] = conversations.map((conversation) => ({
    id: conversation.id,
    title: conversation.title,
    subtitle: conversation.preview ?? '',
    participants: [youUser, agentUser],
    readState: 'read',
    unreadCount: 0,
    lastMessageAt: conversation.updated_at,
  }));

  const active = conversations.find(
    (conversation) => conversation.id === activeId,
  );

  const actions = React.useMemo(
    () => ({
      onFork: handleFork,
      onSwitchBranch: handleSwitchBranch,
    }),
    [handleFork, handleSwitchBranch],
  );

  return (
    <Box sx={{ display: 'flex', height: '100vh', overflow: 'hidden' }}>
      <ChatBox
        adapter={adapter}
        activeConversationId={activeId}
        conversations={chatConversations}
        messages={messages}
        features={{
          conversationList: true,
          attachments: false,
          suggestions: false,
          helperText: false,
        }}
        onActiveConversationChange={handleSelectConversation}
        onMessagesChange={setMessages}
        partRenderers={{
          'step-start': StepDivider,
          'data-branch': BranchSwitcher,
          'data-fork': ForkButton,
        }}
        sx={{
          flex: 1,
          minWidth: 0,
          borderRight: 1,
          borderColor: 'divider',
        }}
      />

      <ChatActionsProvider value={actions}>
        <Box
          sx={{
            width: 320,
            flexShrink: 0,
            p: 2,
            display: 'flex',
            flexDirection: 'column',
            gap: 2,
            overflowY: 'auto',
          }}
        >
          <Stack spacing={1}>
            <Typography variant="subtitle2">Signed in as {user.username}</Typography>
            <Button size="small" onClick={handleNewConversation}>
              New conversation
            </Button>
            <Button size="small" onClick={onLogout}>
              Sign out
            </Button>
          </Stack>

          {active ? (
            <>
              <Divider />

              <TextField
                label="Title"
                size="small"
                defaultValue={active.title}
                key={active.id}
                onBlur={(event) => {
                  if (event.target.value !== active.title) {
                    void handleSettings({ title: event.target.value });
                  }
                }}
              />

              <TextField
                select
                label="Model"
                size="small"
                value={active.model_id}
                onChange={(event) => {
                  void handleSettings({ model_id: event.target.value });
                }}
              >
                {models.map((model) => (
                  <MenuItem key={model.id} value={model.id}>
                    {model.display_name}
                  </MenuItem>
                ))}
              </TextField>

              <TextField
                label="System prompt"
                size="small"
                multiline
                minRows={4}
                defaultValue={active.system_prompt}
                key={`${active.id}-prompt`}
                helperText="Applies to turns made from now on."
                onBlur={(event) => {
                  if (event.target.value !== active.system_prompt) {
                    void handleSettings({ system_prompt: event.target.value });
                  }
                }}
              />
            </>
          ) : null}

          {forkParent ? (
            <Box
              sx={{
                p: 1,
                borderRadius: 1,
                bgcolor: 'action.hover',
              }}
            >
              <Typography variant="body2">
                The next message starts a new branch.
              </Typography>
              <Button size="small" onClick={() => {
                forkParentRef.current = undefined;
                setForkParent(undefined);
              }}>
                Cancel
              </Button>
            </Box>
          ) : null}

          {notice ? (
            <Typography variant="caption" color="text.secondary">
              {notice}
            </Typography>
          ) : null}

          {error ? (
            <Typography variant="body2" color="error">
              {error}
            </Typography>
          ) : null}
        </Box>
      </ChatActionsProvider>
    </Box>
  );
}
