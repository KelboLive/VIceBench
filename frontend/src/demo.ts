/**
 * DEMO MODE — a self-contained fake backend for README screenshots and UI
 * torture-testing, with no real game, no Tauri runtime, and no network.
 *
 * Enable it with `?demo=1` in the URL (the gate lives in `main.tsx`):
 * `installDemo()` replaces `window.__TAURI_INTERNALS__` with a mock that
 * answers every command from coherent synthetic data, and pumps a
 * `telemetry` event every 150 ms so the frame graph animates on its own.
 * Mutation commands actually mutate the sim — the checkpoint gate, the
 * reference-suite queue, recording → pending macro, onboarding — so every
 * tab and panel is explorable, not just screenshot-able.
 *
 * Everything is generated from a seeded RNG, so the data is reproducible
 * across reloads — the same screenshot is always reproducible.
 *
 * The implementation lives in `./demo/`, one module per domain: the seeded
 * RNG and numeric helpers, the id/timestamp mirrors, the timing constants,
 * the sample-series generator and run stats, the static data and settings
 * registries, the seeded history, the live benchmark sim, the mutable demo
 * state, the telemetry pump + IPC mock, and the installer that wires them
 * together. This file is the public surface only.
 *
 * From the devtools console:
 *   window.__DEMO_EMIT__(telemetryPayload)  // push a custom batch to the UI
 *
 * Nothing here is imported at runtime by the production build: `main.tsx`
 * only dynamic-imports it behind the `?demo=1` check, and every wire type in
 * the demo modules is a `import type` (erased at compile time).
 */

export {
  runIdSlug,
  runStamp,
  buildRunId,
  makeRunId,
  makeAbId,
  makeWatchId,
  isValidAbId,
  toLocalRfc3339,
} from './demo/runid';
export { installDemo } from './demo/install';