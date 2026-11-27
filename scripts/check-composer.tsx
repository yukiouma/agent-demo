/**
 * Checks that the composer shows what the app is doing on the user's behalf.
 *
 * The compact composer does not render MUI's helper text slot at all, so the
 * notice goes in the toolbar instead. A notice put in a slot the variant
 * does not render is a notice that is never seen — which is exactly what
 * happened, and exactly what this checks.
 */

import * as React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { ChatBox } from '@mui/x-chat';
import type { ChatAdapter } from '@mui/x-chat/core';

import { ComposerNoticeProvider, ComposerToolbar } from '../src/chat/composer';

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

const NOTICE = 'the agent is summarising the older turns';

/** The composer never sends anything here: the check is about what it shows. */
const adapter: ChatAdapter = {
  async sendMessage() {
    return new ReadableStream();
  },
};

function composer(notice: React.ReactNode): string {
  return renderToStaticMarkup(
    <ComposerNoticeProvider value={notice}>
      <ChatBox
        adapter={adapter}
        variant="compact"
        messages={[]}
        slots={{ composerToolbar: ComposerToolbar }}
      />
    </ComposerNoticeProvider>,
  );
}

console.log('the composer -> what the app is doing');

const withNotice = composer(<span>{NOTICE}</span>);

check('the composer shows the notice', withNotice.includes(NOTICE), withNotice);

const withoutNotice = composer(null);

check(
  'the composer says nothing when there is nothing to say',
  !withoutNotice.includes(NOTICE),
  withoutNotice,
);

// The trap this check exists for: MUI's helper text slot is not rendered by
// the compact composer, so a notice put there is never seen. The check is
// here to keep the notice out of it.
const inHelperText = renderToStaticMarkup(
  <ChatBox
    adapter={adapter}
    variant="compact"
    messages={[]}
    slotProps={{ composerHelperText: { children: <span>{NOTICE}</span> } }}
  />,
);

check(
  'the compact composer does not render the helper text slot',
  !inHelperText.includes(NOTICE),
  inHelperText,
);

if (failures > 0) {
  console.log(`\n${failures} composer check(s) failed`);
}

console.log(
  failures === 0
    ? '\nAll composer checks passed.'
    : `\n${failures} composer check(s) failed.`,
);

(globalThis as unknown as { process: { exit(code: number): void } }).process.exit(
  failures === 0 ? 0 : 1,
);
