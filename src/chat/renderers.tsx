import * as React from 'react';
import ArrowDropDownIcon from '@mui/icons-material/ArrowDropDown';
import Box from '@mui/material/Box';
import Chip from '@mui/material/Chip';
import Menu from '@mui/material/Menu';
import MenuItem from '@mui/material/MenuItem';
import Typography from '@mui/material/Typography';
import type { ChatPartRendererProps } from '@mui/x-chat/core';

import type { BranchData, SummaryData } from './mapParts';

export interface ChatActions {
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

/**
 * Switches between the branches that start at a turn.
 *
 * The chip is always on screen rather than hidden behind a hover: it is the
 * only way back to the branch the user left, and a branch that cannot be
 * seen cannot be returned to. It counts the branches and says which one is
 * showing, so the user can tell they are on a side branch.
 */
export function BranchSwitcher({ part }: ChatPartRendererProps) {
  const actions = useChatActions();
  const data = (part as { data?: BranchData }).data;
  const [anchor, setAnchor] = React.useState<HTMLElement | null>(null);

  if (!data || !actions) {
    return null;
  }

  const active = data.options.findIndex((option) => option.active);
  const index = active === -1 ? 0 : active;
  const onSideBranch = index > 0;

  const open = (event: React.MouseEvent<HTMLElement>) => {
    setAnchor(event.currentTarget);
  };

  return (
    <>
      <Chip
        size="small"
        color={onSideBranch ? 'primary' : 'default'}
        variant={onSideBranch ? 'filled' : 'outlined'}
        label={`${index + 1} / ${data.options.length}`}
        deleteIcon={<ArrowDropDownIcon />}
        onDelete={open}
        onClick={open}
        sx={{ mt: 0.5 }}
      />

      <Menu
        anchorEl={anchor}
        open={anchor !== null}
        onClose={() => setAnchor(null)}
      >
        {data.options.map((option) => (
          <MenuItem
            key={option.turnId}
            selected={option.active}
            onClick={() => {
              setAnchor(null);
              actions.onSwitchBranch(option.turnId);
            }}
          >
            {option.label}
          </MenuItem>
        ))}
      </Menu>
    </>
  );
}

/**
 * Marks where the agent's view of the conversation was shortened.
 *
 * The turns above were summarised for the agent: it is working from the
 * summary rather than from them. The marker is on screen rather than hidden
 * behind a hover, because a loss the user cannot see is a loss they cannot
 * account for.
 */
export function SummaryMarker({ part }: ChatPartRendererProps) {
  const data = (part as { data?: SummaryData }).data;

  if (!data) {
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
        the turns above were summarised for the agent
      </Typography>
      <Box sx={{ flex: 1, height: 1, bgcolor: 'divider' }} />
    </Box>
  );
}
