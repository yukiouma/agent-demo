import Box from '@mui/material/Box';
import Typography from '@mui/material/Typography';
import type { ChatPartRendererProps } from '@mui/x-chat/core';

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
