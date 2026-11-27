import * as React from 'react';
import AccountTreeIcon from '@mui/icons-material/AccountTree';
import CallSplitIcon from '@mui/icons-material/CallSplit';
import DeleteOutlinedIcon from '@mui/icons-material/DeleteOutlined';
import Box from '@mui/material/Box';
import Button from '@mui/material/Button';
import Divider from '@mui/material/Divider';
import Menu from '@mui/material/Menu';
import MenuItem from '@mui/material/MenuItem';
import Stack from '@mui/material/Stack';
import TextField from '@mui/material/TextField';
import Typography from '@mui/material/Typography';
import { ChatBox, ChatConfirmation } from '@mui/x-chat';
import type {
  ChatMessageActionsResolveContext,
  ChatMessageExtraAction,
} from '@mui/x-chat';
import type { ChatConversation, ChatMessage } from '@mui/x-chat/core';

import {
  createConversation,
  deleteConversation,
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
  User,
} from '../tauri/commands';
import { createAdapter } from './adapter';
import { buildBranches, toMessageParts } from './mapParts';
import type { BranchOption, Branches } from './mapParts';
import { StepDivider } from './renderers';

const agentUser = { id: 'agent', displayName: 'Agent', role: 'assistant' as const };
const youUser = { id: 'you', displayName: 'You', role: 'user' as const };

interface ChatViewProps {
  user: User;
  onLogout: () => void;
}

/** Builds the message list MUI renders from the active branch. */
function buildMessages(detail: ConversationDetail): ChatMessage[] {
  return detail.path.map((turn) => ({
    id: turn.id,
    conversationId: turn.conversation_id,
    role: turn.role === 'agent' ? ('assistant' as const) : ('user' as const),
    status: 'sent' as const,
    createdAt: turn.created_at,
    author: turn.role === 'agent' ? agentUser : youUser,
    parts: toMessageParts(turn),
  }));
}

export default function ChatView({ user, onLogout }: ChatViewProps) {
  const [models, setModels] = React.useState<Model[]>([]);
  const [conversations, setConversations] = React.useState<Conversation[]>([]);
  const [activeId, setActiveId] = React.useState<string | undefined>(undefined);
  const [messages, setMessages] = React.useState<ChatMessage[]>([]);
  const [branches, setBranches] = React.useState<Branches>({});
  const [forkParent, setForkParent] = React.useState<string | undefined>(undefined);
  const [confirmingDelete, setConfirmingDelete] = React.useState(false);
  const [branchMenu, setBranchMenu] = React.useState<{
    anchor: HTMLElement;
    options: BranchOption[];
  } | null>(null);
  const [error, setError] = React.useState<string | null>(null);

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
    setBranches(buildBranches(detail));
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
      setConfirmingDelete(false);
      setBranchMenu(null);
      forkParentRef.current = undefined;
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
      // Switching branches and forking are two different intentions; arming
      // one must not leave the other pending.
      forkParentRef.current = undefined;
      setForkParent(undefined);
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

  /** Arms a fork from a turn, or disarms the one that is already armed. */
  const handleFork = React.useCallback((turnId: string) => {
    const next = forkParentRef.current === turnId ? undefined : turnId;
    forkParentRef.current = next;
    setForkParent(next);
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

  /**
   * Deletes the active conversation and moves to the next one.
   *
   * The run in the conversation is stopped on the way: its reply would
   * otherwise be written to a conversation that no longer exists.
   */
  const handleDelete = React.useCallback(async () => {
    const id = activeIdRef.current;
    if (!id) {
      return;
    }

    setError(null);
    setConfirmingDelete(false);

    try {
      await deleteConversation(id);

      const list = await reloadConversations();
      const next = list[0];

      if (next) {
        setActiveId(next.id);
        await reloadConversation(next.id);
      } else {
        setActiveId(undefined);
        setMessages([]);
        setBranches({});
      }
    } catch (cause) {
      setError(String(cause));
    }
  }, [reloadConversations, reloadConversation]);

  /**
   * The actions under each message bubble.
   *
   * A fork can only start from something the user said, and the branches are
   * only offered on a turn that has more than one child.
   */
  const messageActions = React.useCallback(
    (context: ChatMessageActionsResolveContext) => {
      const extraActions: ChatMessageExtraAction[] = [];
      const options = branches[context.messageId];

      if (context.role === 'user') {
        extraActions.push({
          id: 'fork',
          label: forkParent === context.messageId ? 'Forking here' : 'Fork',
          icon: <CallSplitIcon />,
          onClick: () => handleFork(context.messageId),
        });
      }

      if (options) {
        extraActions.push({
          id: 'branches',
          label: `Branches (${options.length})`,
          icon: <AccountTreeIcon />,
          onClick: (event) => {
            // `currentTarget` is only valid while the event is being
            // dispatched, so the node is captured now for the menu to anchor
            // to on the next render.
            const anchor = event.currentTarget;
            setBranchMenu({ anchor, options });
          },
        });
      }

      return { extraActions };
    },
    [branches, forkParent, handleFork],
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

  return (
    <Box sx={{ display: 'flex', height: '100vh', overflow: 'hidden' }}>
      <ChatBox
        adapter={adapter}
        activeConversationId={activeId}
        conversations={chatConversations}
        messages={messages}
        variant="compact"
        features={{
          conversationList: true,
          attachments: false,
          suggestions: false,
          helperText: true,
        }}
        onActiveConversationChange={handleSelectConversation}
        onMessagesChange={setMessages}
        partRenderers={{
          'step-start': StepDivider,
        }}
        slotProps={{
          messageActions,
          // The pending fork is announced under the composer, where the next
          // message is typed, rather than in a panel away from it.
          composerHelperText: {
            children: forkParent ? (
              <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
                <Typography variant="caption" color="text.secondary">
                  The next message starts a new branch.
                </Typography>
                <Button size="small" onClick={() => handleFork(forkParent)}>
                  Cancel
                </Button>
              </Box>
            ) : null,
          },
        }}
        sx={{
          flex: 1,
          minWidth: 0,
          borderRight: 1,
          borderColor: 'divider',
        }}
      />

      <Menu
        anchorEl={branchMenu?.anchor ?? null}
        open={branchMenu !== null}
        onClose={() => setBranchMenu(null)}
      >
        {branchMenu?.options.map((option) => (
          <MenuItem
            key={option.turnId}
            selected={option.active}
            onClick={() => {
              setBranchMenu(null);
              void handleSwitchBranch(option.turnId);
            }}
          >
            {option.label}
          </MenuItem>
        ))}
      </Menu>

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
              // The key carries the stored prompt, so that clearing the field
              // and having the server resolve it back to the default shows the
              // default again rather than leaving the cleared text on screen.
              key={`${active.id}-prompt-${active.system_prompt}`}
              helperText="Applies to turns made from now on."
              onBlur={(event) => {
                if (event.target.value !== active.system_prompt) {
                  void handleSettings({ system_prompt: event.target.value });
                }
              }}
            />

            <Divider />

            <Button
              size="small"
              color="error"
              startIcon={<DeleteOutlinedIcon />}
              onClick={() => setConfirmingDelete(true)}
            >
              Delete conversation
            </Button>

            {confirmingDelete ? (
              <ChatConfirmation
                message={`Delete “${active.title}”? This cannot be undone.`}
                confirmLabel="Delete"
                cancelLabel="Keep"
                onConfirm={() => void handleDelete()}
                onCancel={() => setConfirmingDelete(false)}
              />
            ) : null}
          </>
        ) : null}

        {error ? (
          <Typography variant="body2" color="error">
            {error}
          </Typography>
        ) : null}
      </Box>
    </Box>
  );
}
