/**
 * A subtle "support the project" button. Opens the Buy Me a Coffee page in the
 * user's default browser via tauri-plugin-opener, so the app's own webview is
 * never navigated away (a plain <a href> would). Reuses existing globals.css
 * classes only (`.btn small ghost`) — no new CSS. In demo mode the opener call
 * falls through the fake backend's default branch and is a harmless no-op.
 */
import type { ReactElement } from 'react';
import { openUrl } from '@tauri-apps/plugin-opener';

/** The project's Buy Me a Coffee page. */
const DONATE_URL = 'https://buymeacoffee.com/kelbolive';

export function DonateLink(): ReactElement {
  return (
    <button
      type="button"
      className="btn small ghost"
      title="Opens buymeacoffee.com in your browser"
      onClick={() => {
        // Fire-and-forget: a failed open (no browser handler) is logged, not
        // surfaced as a toast — it's not part of the benchmarking flow.
        void openUrl(DONATE_URL).catch(err => console.error('open_url failed', err));
      }}
    >
      ☕ Buy me a coffee
    </button>
  );
}