/**
 * Says when the layer in effect needs its plugins installed again, and does it
 * with one click. Each layer loads them from a folder of its own, so this comes
 * up after a change of layer, or when some of the files went missing.
 */
import { useState, type ReactElement, type ReactNode } from 'react';
import { api, type PluginNeed } from '../lib/api';
import { useCommandRunner } from '../lib/useCommandRunner';
import { useStore } from '../state';

const SAYS: Record<PluginNeed['trouble'], { why: (layer: ReactNode) => ReactNode; button: string | null }> = {
  Missing: {
    why: layer => <>{layer} doesn’t have VIceBench’s plugins in the folder it loads them from. Every layer needs its own, and so does a new kind of build.</>,
    button: 'Install the plugins',
  },
  CannotLoad: {
    why: layer => <>{layer} has VIceBench’s plugins but can’t load them all: part of Kerosene is missing.</>,
    button: 'Install what’s missing',
  },
  Outdated: {
    why: layer => <>The plugins in {layer} are from another version of VIceBench.</>,
    button: 'Update the plugins',
  },
  Twice: {
    why: layer => <>{layer} has two sets of VIceBench’s plugins, and they get in each other’s way.</>,
    button: 'Keep one set',
  },
  NotLoaded: {
    why: layer => <>{layer} started before the new plugins were installed and still runs the old ones. Restart the game to use them.</>,
    button: null,
  },
};

export function PluginNeedHint(): ReactElement | null {
  const { state } = useStore();
  const { busy, run } = useCommandRunner('Plugin install');
  const [notNow, setNotNow] = useState<string | null>(null);
  const need = state?.plugin_need ?? null;
  if (state === null || need === null) return null;
  const which = `${need.layer} ${need.trouble}`;
  if (notNow === which) return null;
  const { why, button } = SAYS[need.trouble];

  return (
    <div className="setup-hint" role="status">
      <span className="hint-icon" aria-hidden="true">
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
          <path d="M9 3v5M15 3v5M6 8h12v3a6 6 0 0 1-12 0zM12 17v4" />
        </svg>
      </span>
      <span className="hint-text">
        {why(<b>{need.layer}</b>)}
        {state.setup_waiting && ' Close the game, and the install finishes by itself.'}
      </span>
      {!state.setup_waiting && (
        <span className="hint-actions">
          <button type="button" className="hint-later" onClick={() => setNotNow(which)}>
            Not now
          </button>
          {button !== null && (
            <button type="button" className="hint-cta" disabled={busy}
              onClick={() => void run(() => api.installAllCompanionPlugins(), 'install_all_companion_plugins')}>
              {busy ? 'Installing…' : button}
            </button>
          )}
        </span>
      )}
    </div>
  );
}
