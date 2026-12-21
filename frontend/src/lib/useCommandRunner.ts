/**
 * The busy-guarded command runner every tab's mutation callbacks share.
 *
 * Each tab used to carry a verbatim copy of the same subtle concurrency
 * logic: a synchronous re-entry guard (the `busy` state lags a click by a
 * render, so a second click in the same frame would slip past it), the busy
 * state flip, the fresh-`AppState` apply, and the command-level `Err` toast.
 * Drift had already begun — two tabs returned `boolean`, four `void` — so the
 * logic now lives here once, with the return type unified to `boolean`
 * (callers that ignore it are unaffected).
 *
 * `run` is the busy-gated path every action button goes through. `commit` is
 * the ungated background path the blur-commits use: a blur-commit must NOT
 * flip `busy` on, or it would re-render the action buttons disabled and
 * swallow the very click that moved focus away from the field.
 *
 * `label` names the command family in the console error (e.g. "Dashboard
 * command failed"); pass `override` for a command that deserves its own name
 * (e.g. "install_companion_plugin failed").
 */
import { useCallback, useRef, useState, type RefObject } from 'react';
import type { AppState } from './api';
import { useStore } from '../state';

export interface CommandRunner {
  /** True while a `run` command is in flight — drives the disabled buttons. */
  busy: boolean;
  /** Run one busy-gated mutation command, then apply the fresh AppState it
   * returns. Resolves `true` when it landed, `false` when it was guard-blocked
   * or rejected, so callers can branch on the outcome. */
  run: (fn: () => Promise<AppState>, override?: string) => Promise<boolean>;
  /** Run one UNGATED background commit (the blur path) — same apply/toast
   * shape, but never touches `busy`. */
  commit: (fn: () => Promise<AppState>, override?: string) => Promise<boolean>;
  /** The synchronous re-entry guard ref. Exposed for callers that wrap extra
   * work around a command (e.g. AppSettings' install indicators) and must
   * pre-check the guard BEFORE flipping their own busy state, so a second
   * click can't clobber an in-flight indicator. */
  busyRef: RefObject<boolean>;
}

export function useCommandRunner(label: string, commitLabel?: string): CommandRunner {
  const { applyState, pushToast } = useStore();
  const [busy, setBusy] = useState(false);
  const busyRef = useRef(false);

  const run = useCallback(
    async (fn: () => Promise<AppState>, override?: string): Promise<boolean> => {
      // Synchronous re-entry guard: the `busy` state lags a click by a render,
      // so a second click in the same frame would slip past it. The ref flips on
      // immediately, so only the first click proceeds.
      if (busyRef.current) return false;
      busyRef.current = true;
      setBusy(true);
      try {
        applyState(await fn());
        return true;
      } catch (err) {
        // Command-level `Err` rejects `invoke` and never reaches the telemetry
        // toast slot, so surface it here — otherwise the failure is silent.
        console.error(`${override ?? label} failed`, err);
        pushToast(err instanceof Error ? err.message : String(err), 'Error');
        return false;
      } finally {
        busyRef.current = false;
        setBusy(false);
      }
    },
    [applyState, pushToast, label],
  );

  const commit = useCallback(
    async (fn: () => Promise<AppState>, override?: string): Promise<boolean> => {
      try {
        applyState(await fn());
        return true;
      } catch (err) {
        console.error(`${override ?? commitLabel ?? label} failed`, err);
        pushToast(err instanceof Error ? err.message : String(err), 'Error');
        return false;
      }
    },
    [applyState, pushToast, label, commitLabel],
  );

  return { busy, run, commit, busyRef };
}