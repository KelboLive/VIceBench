/**
 * App settings save themselves. A change is kept here, on top of the config the
 * app has, until it's saved: shortly after a switch or a pick, and for typing
 * once the field is left (or Enter), so half a folder name is never saved. While
 * the game is being measured the backend can't take changes, so they wait.
 * Every save can be undone for a few seconds.
 */
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type RefObject } from 'react';
import { api, type AppConfig, type AppState } from '../../lib/api';

const SOON_MS = 300;
const UNDO_MS = 8000;

export type SaveStatus = 'idle' | 'waiting' | 'saved' | 'undone' | 'failed';

type Changes = Partial<AppConfig>;

/** What was still waiting for a run to end when the tab was left. */
let held: Changes = {};

/** What the backend takes for "no hotkey". */
function cleaned(config: AppConfig): AppConfig {
  const off = (key: string | null) => (key !== null && key.trim() !== '' ? key : null);
  return { ...config, recording_hotkey: off(config.recording_hotkey), hud_hotkey: off(config.hud_hotkey) };
}

export function useAutosave({
  config,
  busy,
  within,
  applyState,
  onError,
}: {
  /** The config in effect, or `null` before it's known. */
  config: AppConfig | null;
  /** A benchmark or replay is running. */
  busy: boolean;
  /** Where the settings are: typing in here holds the save back. */
  within: RefObject<HTMLElement | null>;
  applyState: (state: AppState) => void;
  onError: (message: string) => void;
}) {
  const [changes, setChanges] = useState<Changes>(() => held);
  const [status, setStatus] = useState<SaveStatus>(() => (Object.keys(held).length > 0 ? 'waiting' : 'idle'));
  const undo = useRef<Changes | null>(null);

  // What the timers and the last save on the way out need, as it is right now.
  const now = useRef({ config, busy, changes, applyState, onError, saving: false, undoing: false });
  useLayoutEffect(() => {
    now.current = { ...now.current, config, busy, applyState, onError };
  });
  const again = useRef(() => {});
  const timer = useRef<number | null>(null);
  const fade = useRef<number | null>(null);

  const keep = useCallback((next: Changes) => {
    now.current.changes = next;
    setChanges(next);
  }, []);

  const save = useCallback(async () => {
    const at = now.current;
    const sent = at.changes;
    const keys = Object.keys(sent) as (keyof AppConfig)[];
    if (at.config === null || at.saving || keys.length === 0) return;
    if (at.busy) return setStatus('waiting');
    const before = Object.fromEntries(keys.map(key => [key, at.config![key]])) as Changes;
    const undoing = at.undoing;
    at.saving = true;
    try {
      const fresh = await api.saveAppConfig(cleaned({ ...at.config, ...sent }));
      now.current.config = fresh.config;
      now.current.applyState(fresh);
      // Anything changed again meanwhile is still to be saved.
      const left = Object.fromEntries(
        Object.entries(now.current.changes).filter(([key, value]) => value !== sent[key as keyof AppConfig]),
      ) as Changes;
      keep(left);
      undo.current = undoing ? null : before;
      setStatus(undoing ? 'undone' : 'saved');
      if (fade.current !== null) window.clearTimeout(fade.current);
      fade.current = window.setTimeout(() => setStatus(s => (s === 'saved' || s === 'undone' ? 'idle' : s)), UNDO_MS);
    } catch (err) {
      console.error('save_app_config failed', err);
      now.current.onError(err instanceof Error ? err.message : String(err));
      setStatus('failed');
      return;
    } finally {
      now.current.saving = false;
      now.current.undoing = false;
    }
    if (Object.keys(now.current.changes).length > 0) again.current();
  }, [keep]);
  useLayoutEffect(() => {
    again.current = () => void save();
  }, [save]);

  const soon = useCallback(() => {
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => {
      timer.current = null;
      void save();
    }, SOON_MS);
  }, [save]);

  /** Still typing: the save comes when the field is left. */
  const typing = useCallback(() => {
    const field = document.activeElement;
    return (
      field instanceof HTMLInputElement &&
      (field.type === 'text' || field.type === 'number') &&
      within.current?.contains(field) === true
    );
  }, [within]);

  const patch = useCallback(
    (partial: Changes) => {
      keep({ ...now.current.changes, ...partial });
      if (!typing()) soon();
    },
    [keep, soon, typing],
  );

  const flush = useCallback(() => {
    if (Object.keys(now.current.changes).length > 0) soon();
  }, [soon]);

  const takeBack = useCallback(() => {
    if (undo.current === null) return;
    now.current.undoing = true;
    keep({ ...now.current.changes, ...undo.current });
    undo.current = null;
    void save();
  }, [keep, save]);

  // The run is over: what waited for it can go.
  useEffect(() => {
    if (!busy) flush();
  }, [busy, flush]);

  // Leaving the tab doesn't lose anything.
  useEffect(() => {
    held = {};
    const last = now;
    return () => {
      if (timer.current !== null) window.clearTimeout(timer.current);
      if (fade.current !== null) window.clearTimeout(fade.current);
      if (last.current.busy) held = last.current.changes;
      else void save();
    };
  }, [save]);

  const draft = config === null ? null : { ...config, ...changes };
  return { draft, patch, flush, status, undo: takeBack, retry: () => void save() };
}
