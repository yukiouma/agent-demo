import StopIcon from '@mui/icons-material/Stop';
import IconButton from '@mui/material/IconButton';
import { ChatComposerSendButton } from '@mui/x-chat';
import type { ChatComposerSendButtonProps } from '@mui/x-chat';
import { useChatStatus, useChatStore } from '@mui/x-chat/core';

import { cancelRun } from '../tauri/commands';

/**
 * The composer's send button, which stops the agent while it is responding.
 *
 * MUI disables the send button while the agent is streaming and offers no
 * way to stop it, so the button turns into a stop button instead. Stopping
 * cancels the run: whatever the agent had said is kept, and the turn says it
 * was stopped.
 */
export function SendOrStopButton({
  children,
  ...props
}: ChatComposerSendButtonProps) {
  const { isStreaming } = useChatStatus();
  const store = useChatStore();

  if (!isStreaming) {
    return (
      <ChatComposerSendButton {...props}>{children}</ChatComposerSendButton>
    );
  }

  const conversationId = store.state.activeConversationId;

  return (
    <IconButton
      aria-label="Stop the response"
      onClick={() => {
        if (conversationId) {
          void cancelRun(conversationId);
        }
      }}
      sx={{
        display: 'inline-flex',
        alignItems: 'center',
        justifyContent: 'center',
        width: 36,
        height: 36,
        padding: 0,
        border: 'none',
        borderRadius: '50%',
        backgroundColor: (theme) => (theme.vars || theme).palette.error.main,
        color: (theme) => (theme.vars || theme).palette.error.contrastText,
        cursor: 'pointer',
        flexShrink: 0,
        marginInlineStart: 'auto',
        '&:hover': {
          backgroundColor: (theme) => (theme.vars || theme).palette.error.dark,
        },
      }}
    >
      <StopIcon fontSize="small" />
    </IconButton>
  );
}
