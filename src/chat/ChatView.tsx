import * as React from 'react';
import CallSplitIcon from '@mui/icons-material/CallSplit';
import DeleteOutlinedIcon from '@mui/icons-material/DeleteOutlined';
import Box from '@mui/material/Box';
import Button from '@mui/material/Button';
import CircularProgress from '@mui/material/CircularProgress';
import Divider from '@mui/material/Divider';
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
  Model,
  Summary,
  Turn,
  User,
} from '../tauri/commands';
import type { CompactionAttempt } from '../tauri/events';
import { createAdapter } from './adapter';
import type { CompactionNotice } from './adapter';
import { ComposerNoticeProvider, ComposerToolbar } from './composer';
import {
  agentUser,
  buildBranches,
  buildMessages,
  systemPromptOf,
  youUser,
} from './mapParts';
import type { Branches } from './mapParts';
import { branchAbove, forConversation, unsavedTurns } from './transcript';
import {
  BranchSwitcher,
  ChatActionsProvider,
  SummaryMarker,
} from './renderers';
import { SendOrStopButton } from './SendButton';

interface ChatViewProps {
  user: User;
  onLogout: () => void;
}

/**
 * What to say while the agent's view of the branch is being shortened.
 *
 * The conversation is not shortened — it is the agent's view of it that is, so
 * the notice says that rather than claiming the conversation was compacted.
 */
function compactionNotice(attempt: CompactionAttempt): string {
  return attempt === 'retry'
    ? 'The request was still too long — summarising more of the branch for the agent.'
    : "Summarising the older turns for the agent — the branch no longer fits the model's context window.";
}

export default function ChatView({ user, onLogout }: ChatViewProps) {
  const [models, setModels] = React.useState<Model[]>([]);
  const [conversations, setConversations] = React.useState<Conversation[]>([]);
  const [activeId, setActiveId] = React.useState<string | undefined>(undefined);
  // The branch the server says is active, and the branches hanging off it.
  const [path, setPath] = React.useState<Turn[]>([]);
  const [branches, setBranches] = React.useState<Branches>({});
  // The summaries that cover a prefix of the branch: the agent's account of
  // the turns it is no longer sent.
  const [summaries, setSummaries] = React.useState<Summary[]>([]);
  // The agent's view of the branch being shortened right now, and the
  // conversation it belongs to: the notice belongs to the conversation that
  // is compacting, not to whichever one happens to be on screen.
  const [compaction, setCompaction] = React.useState<CompactionNotice | null>(
    null,
  );
  // The turn being sent and the reply being streamed: the turns the server
  // has not seen yet.
  const [live, setLive] = React.useState<ChatMessage[]>([]);
  const [forkFrom, setForkParent] = React.useState<string | undefined>(undefined);
  const [confirmingDelete, setConfirmingDelete] = React.useState(false);
  const [error, setError] = React.useState<string | null>(null);

  // The adapter is created once; it reads the current state through refs.
  const activeIdRef = React.useRef(activeId);
  const forkFromRef = React.useRef(forkFrom);
  // The turns the server has told us about. The ones it has not seen yet are
  // the turn being sent and the reply being streamed; the ones it knows
  // about but that are not on the active branch belong to a branch that was
  // left behind.
  const knownTurnIds = React.useRef<Set<string>>(new Set());
  const pathRef = React.useRef(path);
  activeIdRef.current = activeId;
  forkFromRef.current = forkFrom;
  pathRef.current = path;

  const reloadConversations = React.useCallback(async () => {
    const list = await listConversations();
    setConversations(list);
    return list;
  }, []);

  const reloadConversation = React.useCallback(async (id: string) => {
    const detail = await getConversation(id);
    knownTurnIds.current = new Set(detail.turns.map((turn) => turn.id));
    setBranches(buildBranches(detail));
    setPath(detail.path);
    setSummaries(detail.summaries ?? []);
    setLive([]);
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

  /**
   * The transcript is the server's branch, plus the run in flight.
   *
   * The runtime keeps its own list, which is whatever was on screen plus
   * whatever is being sent now — it does not know that a fork abandoned the
   * branch the turns came from. So the runtime's list is only mined for the
   * turns the server has not seen yet, and the branch itself comes from the
   * server. One branch is on screen at a time by construction.
   */
  const handleMessagesChange = React.useCallback((next: ChatMessage[]) => {
    setLive(
      unsavedTurns(
        forConversation(next, activeIdRef.current),
        knownTurnIds.current,
      ),
    );
  }, []);

  /**
   * A fork takes the place of the turn it forks from.
   *
   * The forked turn and its reply leave the transcript as the fork is sent,
   * so the transcript shows one branch from the moment the new one starts
   * rather than flickering between two.
   */
  const handleSendStart = React.useCallback(
    (forkFrom: string | undefined) => {
      if (!forkFrom) {
        return;
      }

      setPath(branchAbove(pathRef.current, forkFrom));
    },
    [],
  );

  /**
   * The compaction to announce, if this conversation is the one being
   * compacted.
   *
   * A compaction belongs to the conversation it is happening in, so a notice
   * for one conversation is never shown over another.
   */
  const compactionHere =
    compaction && compaction.conversationId === activeId ? compaction : null;

  const adapter = React.useMemo(
    () =>
      createAdapter({
        getConversationId: () => activeIdRef.current,
        getForkFrom: () => forkFromRef.current,
        onSendStart: handleSendStart,
        onCompactionStarted: (notice) => setCompaction(notice),
        onCompactionFinished: (conversationId) =>
          setCompaction((current) =>
            current?.conversationId === conversationId ? null : current,
          ),
        onRunComplete: (conversationId) => {
          setCompaction((current) =>
            current?.conversationId === conversationId ? null : current,
          );
          // The fork that was armed is the one in the conversation that was
          // written to, so a run finishing elsewhere does not disarm it.
          if (conversationId === activeIdRef.current) {
            forkFromRef.current = undefined;
            setForkParent(undefined);
          }
          void (async () => {
            await reloadConversations();
            const id = activeIdRef.current;
            if (id) {
              await reloadConversation(id);
            }
          })();
        },
      }),
    [handleSendStart, reloadConversations, reloadConversation],
  );

  const handleSelectConversation = React.useCallback(
    async (id: string | undefined) => {
      if (!id) {
        return;
      }
      setError(null);
      setConfirmingDelete(false);
      forkFromRef.current = undefined;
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
      forkFromRef.current = undefined;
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
    const next = forkFromRef.current === turnId ? undefined : turnId;
    forkFromRef.current = next;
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
        setPath([]);
        setBranches({});
        setLive([]);
      }
    } catch (cause) {
      setError(String(cause));
    }
  }, [reloadConversations, reloadConversation]);

  /**
   * The actions under each message bubble.
   *
   * A fork can only start from something the user said, so it appears on a
   * user turn. It does not appear on the first message of a conversation:
   * the branch point there would be the system turn, which is a setting
   * rather than something shown in the transcript, so there would be no way
   * back to the branch the user left. The branches are not here either: they
   * are shown on the branch point itself, where they are always on screen.
   */
  const messageActions = React.useCallback(
    (context: ChatMessageActionsResolveContext) => {
      const extraActions: ChatMessageExtraAction[] = [];

      if (context.role === 'user') {
        const turn = pathRef.current.find(
          (candidate) => candidate.id === context.messageId,
        );

        const systemTurn = pathRef.current.find(
          (candidate) => candidate.role === 'system',
        );

        const isFirstMessage = turn?.parent_turn_id === systemTurn?.id;

        if (turn && !isFirstMessage) {
          extraActions.push({
            id: 'fork',
            label: forkFrom === context.messageId ? 'Forking here' : 'Fork',
            icon: <CallSplitIcon />,
            onClick: () => handleFork(context.messageId),
          });
        }
      }

      return { extraActions };
    },
    [forkFrom, handleFork],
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

  // The model the conversation uses, and the window it gives the agent.
  const activeModel = models.find((model) => model.id === active?.model_id);

  // The prompt is the conversation's system turn, which is the root of the
  // tree the transcript shows.
  const systemPrompt = systemPromptOf(path);

  const messages = React.useMemo(
    () => [...buildMessages(path, branches, summaries), ...live],
    [path, branches, summaries, live],
  );

  const actions = React.useMemo(
    () => ({ onSwitchBranch: handleSwitchBranch }),
    [handleSwitchBranch],
  );

  /**
   * What the composer says while the app is working on the user's behalf.
   *
   * The pending fork is announced under the composer, where the next message
   * is typed, rather than in a panel away from it. The compaction is
   * announced there too: the summary takes a few seconds to write, and the
   * silence would otherwise read as a hang.
   */
  const composerNotice = React.useMemo(() => {
    const notices: React.ReactNode[] = [];

    if (compactionHere) {
      notices.push(
        <Box
          key="compaction"
          sx={{ display: 'flex', alignItems: 'center', gap: 1, minWidth: 0 }}
        >
          <CircularProgress size={12} sx={{ flexShrink: 0 }} />
          <Typography variant="caption" color="text.secondary" sx={{ minWidth: 0 }}>
            {compactionNotice(compactionHere.attempt)}
          </Typography>
        </Box>,
      );
    }

    if (forkFrom) {
      notices.push(
        <Box
          key="fork"
          sx={{ display: 'flex', alignItems: 'center', gap: 1 }}
        >
          <Typography variant="caption" color="text.secondary">
            The next message starts a new branch.
          </Typography>
          <Button size="small" onClick={() => handleFork(forkFrom)}>
            Cancel
          </Button>
        </Box>,
      );
    }

    return notices.length > 0 ? <Stack spacing={0.5}>{notices}</Stack> : null;
  }, [compactionHere, forkFrom, handleFork]);

  return (
    <Box sx={{ display: 'flex', height: '100vh', overflow: 'hidden' }}>
      <ChatActionsProvider value={actions}>
        <ComposerNoticeProvider value={composerNotice}>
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
            }}
            onActiveConversationChange={handleSelectConversation}
            onMessagesChange={handleMessagesChange}
            partRenderers={{
              // 'step-start': StepDivider,
              'data-branch': BranchSwitcher,
              'data-summary': SummaryMarker,
            }}
            slots={{
              // MUI disables the send button while the agent is streaming and
              // offers no way to stop it, so the button stops the agent
              // instead.
              composerSendButton: SendOrStopButton,
              // The compact composer does not render MUI's helper text slot
              // at all, so the notice goes in the toolbar instead — the row
              // under the input, which is rendered in every variant.
              composerToolbar: ComposerToolbar,
            }}
            slotProps={{
              messageActions,
            }}
            sx={{
              flex: 1,
              minWidth: 0,
              borderRight: 1,
              borderColor: 'divider',
            }}
          />
        </ComposerNoticeProvider>
      </ChatActionsProvider>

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
              helperText={
                activeModel?.context_window
                  ? `It holds ${activeModel.context_window.toLocaleString()} tokens at once; a branch that no longer fits is compacted.`
                  : 'The catalogue does not say how large this model’s window is, so the app assumes a conservative one.'
              }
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
              defaultValue={systemPrompt}
              // The key carries the stored prompt, so that clearing the field
              // and having the server resolve it back to the default shows the
              // default again rather than leaving the cleared text on screen.
              key={`${active.id}-prompt-${systemPrompt}`}
              helperText="Applies to turns made from now on."
              onBlur={(event) => {
                if (event.target.value !== systemPrompt) {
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
