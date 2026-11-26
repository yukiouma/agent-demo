import * as React from 'react';
import Box from '@mui/material/Box';
import Button from '@mui/material/Button';
import Chip from '@mui/material/Chip';
import Stack from '@mui/material/Stack';
import Typography from '@mui/material/Typography';
import type { ChatPartRendererProps } from '@mui/x-chat/core';

import type { BranchData } from './mapParts';

export interface ChatActions {
  /** Start a new branch from a user turn. */
  onFork: (turnId: string) => void;
  /** Move the active branch to another turn. */
  onSwitchBranch: (turnId: string) => void;
}

const ChatActionsContext = React.createContext<ChatActions | null>(null);

export const ChatActionsProvider = ChatActionsContext.Provider;

export function useChatActions(): ChatActions | null {
  return React.useContext(ChatActionsContext);
}

/** The boundary between one step of the agent's work and the next. */
export function StepDivider({ message }: ChatPartRendererProps) {
  if (message.role !== 'assistant') {
    return null;
  }

  return (
    <Box
      sx={{
        display: 'flex',
        alignItems: 'center',
        gap: 1,
        my: 1.5,
      }}
    >
      <Box sx={{ flex: 1, height: 1, bgcolor: 'divider' }} />
      <Typography variant="caption" color="text.secondary">
        step
      </Typography>
      <Box sx={{ flex: 1, height: 1, bgcolor: 'divider' }} />
    </Box>
  );
}

/** Switches between the branches that start at a turn. */
export function BranchSwitcher({ part }: ChatPartRendererProps) {
  const actions = useChatActions();
  const data = (part as { data?: BranchData }).data;

  if (!data || !actions) {
    return null;
  }

  return (
    <Stack direction="row" spacing={1} sx={{ my: 1, flexWrap: 'wrap' }}>
      <Typography variant="caption" color="text.secondary" sx={{ pt: 0.5 }}>
        branches:
      </Typography>
      {data.options.map((option, index) => (
        <Chip
          key={option.turnId}
          size="small"
          color={option.active ? 'primary' : 'default'}
          variant={option.active ? 'filled' : 'outlined'}
          label={`${index + 1}. ${option.label}`}
          onClick={() => actions.onSwitchBranch(option.turnId)}
        />
      ))}
    </Stack>
  );
}

/** Starts a new branch from a user turn. */
export function ForkButton({ part }: ChatPartRendererProps) {
  const actions = useChatActions();
  const data = (part as { data?: { turnId: string } }).data;

  if (!data || !actions) {
    return null;
  }

  return (
    <Button size="small" variant="text" onClick={() => actions.onFork(data.turnId)}>
      Fork from here
    </Button>
  );
}
