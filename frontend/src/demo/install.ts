/**
 * The demo's entry point — `installDemo()` replaces the Tauri internals with
 * the fake backend and starts the telemetry pump. The only module that wires
 * the other demo modules together; `demo.ts` re-exports it (and the id
 * helpers) as the public surface.
 */

import type { Telemetry } from '../lib/api';
import { PRESEEDED_ELAPSED_S } from './constants';
import { buildHistory, setHistory } from './history';
import {
  emitToListeners,
  handleInvoke,
  onDemoKeydown,
  registerCallback,
  setLastHitchT,
  startPump,
  stopPump,
  unregisterCallback,
} from './ipc';
import { sim, startRun } from './sim';

/**
 * Install the fake backend. Call once, before the app renders.
 * Idempotent: a second call is a no-op.
 */
export function installDemo(): void {
  if ((window as unknown as { __DEMO_EMIT__?: unknown }).__DEMO_EMIT__ !== undefined) return;

  setHistory(buildHistory());
  // The demo run starts 60 s in, so the graph is already full on load.
  startRun(0, PRESEEDED_ELAPSED_S, 7);
  setLastHitchT(sim ? (sim.hitches.length > 0 ? sim.hitches[sim.hitches.length - 1].t_ms : -1) : -1);

  const internals = {
    // The real backend rejects (not throws synchronously) when a command
    // returns Err, so a demo handler that throws is converted to a rejected
    // promise — otherwise a sync throw would escape the frontend's
    // `.then/.catch` chains entirely.
    invoke: (cmd: string, args?: Record<string, unknown>) => {
      try {
        return Promise.resolve(handleInvoke(cmd, args ?? {}));
      } catch (err) {
        return Promise.reject(err);
      }
    },
    transformCallback: registerCallback,
    unregisterCallback,
    convertFileSrc: (path: string) => path,
    metadata: { currentWindow: { label: 'main' } },
  };
  (window as unknown as { __TAURI_INTERNALS__: unknown }).__TAURI_INTERNALS__ = internals;
  (window as unknown as { __TAURI_EVENT_PLUGIN_INTERNALS__: unknown }).__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: () => {},
  };

  // Devtools hook: push a custom batch to every telemetry listener.
  (window as unknown as { __DEMO_EMIT__: (payload: Telemetry) => void }).__DEMO_EMIT__ = (
    payload: Telemetry,
  ) => {
    emitToListeners('telemetry', payload);
  };

  // Demo-only HUD-hotkey trigger (see onDemoKeydown): pressing the configured
  // key emits the same `hud-toggle` event the real backend surfaces.
  window.addEventListener('keydown', onDemoKeydown);

  // Start the pump; the first batch also fires when the first telemetry
  // listener registers (see `plugin:event|listen` above), so nothing is lost.
  startPump();

  // Guard the interval against leaks: stop it when the page goes away.
  window.addEventListener('beforeunload', () => {
    stopPump();
    window.removeEventListener('keydown', onDemoKeydown);
  });
}