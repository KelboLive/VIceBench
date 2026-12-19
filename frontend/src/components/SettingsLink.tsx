/**
 * Inline deep-link into App settings. Every plain-text "in App settings"
 * reference renders through this (or calls `focusAppSettings` directly), so
 * none can be a dead end: the click jumps to the App settings tab, scrolls to
 * the target card, and — when a row is given — focuses that row's input.
 *
 * The card/row ids live in lib/focus.ts (shared with the direct-call sites);
 * App settings renders them as `data-focus-card` / `data-focus-row` attributes.
 */
import type { ReactNode } from 'react';
import type { FocusCard, FocusRow } from '../lib/focus';
import { useStore } from '../state';

/**
 * Renders as an inline link (`.settings-link`) so it reads as part of the
 * surrounding sentence, but is a real button — keyboard-reachable and
 * announced as such.
 */
export function SettingsLink({
  card,
  row,
  children,
}: {
  card: FocusCard;
  row?: FocusRow | null;
  children: ReactNode;
}) {
  const { focusAppSettings } = useStore();
  return (
    <button type="button" className="settings-link" onClick={() => focusAppSettings(card, row ?? null)}>
      {children}
    </button>
  );
}