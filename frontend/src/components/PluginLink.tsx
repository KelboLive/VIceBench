/** The way to a missing plugin: opens the plugins card in App settings, marks
 * this one, and has "Install everything" ready to press. */
import type { ReactElement, ReactNode } from 'react';
import { FOCUS_CARDS } from '../lib/focus';
import type { PluginRow } from '../lib/plugins';
import { useStore } from '../state';

export function PluginLink({
  plugin,
  children,
  pill = false,
}: {
  plugin: PluginRow;
  children: ReactNode;
  /** As a tag, next to other tags. */
  pill?: boolean;
}): ReactElement {
  const { focusAppSettings } = useStore();
  return (
    <button
      type="button"
      className={pill ? 'pill warn pill-link' : 'settings-link'}
      title="Opens App settings, where one click installs it"
      onClick={() => focusAppSettings(FOCUS_CARDS.plugins, plugin)}
    >
      {children}
    </button>
  );
}
