import * as React from 'react';
import Box from '@mui/material/Box';
import type { SxProps, Theme } from '@mui/material/styles';

/**
 * What the composer says while the app is doing something on the user's
 * behalf.
 *
 * The compact composer has no helper text of its own — MUI does not render
 * the helper text slot in that variant at all — so the notice is carried
 * here and put in the composer's toolbar, which is rendered in every variant.
 */
const ComposerNoticeContext = React.createContext<React.ReactNode>(null);

export const ComposerNoticeProvider = ComposerNoticeContext.Provider;

export function useComposerNotice(): React.ReactNode {
  return React.useContext(ComposerNoticeContext);
}

interface ComposerToolbarProps {
  children?: React.ReactNode;
  className?: string;
  ownerState?: unknown;
}

/**
 * The composer's button row, with the notice in it.
 *
 * The row is the only part of the composer that is rendered in every
 * variant, and it sits under the input — where the user is looking while
 * the agent works. The notice takes the space to the left of the button.
 */
export const ComposerToolbar = React.forwardRef<
  HTMLDivElement,
  ComposerToolbarProps
>(function ComposerToolbar(
  { children, className, ownerState: _ownerState },
  ref,
) {
  const notice = useComposerNotice();

  return (
    <Box
      ref={ref}
      className={className}
      sx={{
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'space-between',
        gap: 1,
      } satisfies SxProps<Theme>}
    >
      {notice}
      {children}
    </Box>
  );
});
