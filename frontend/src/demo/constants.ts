/**
 * Simulation timing constants shared across the demo modules. Leaf module —
 * no imports, so series/sim/demoState/ipc can all import downward into it.
 */

/** Sampling rate — the backend's metrics pump runs at 10 Hz. */
export const SAMPLE_MS = 100;
/** Telemetry batch period (the real pump emits every 100 ms). */
export const BATCH_MS = 150;
/** `RUN_TAIL_LEN` — how many samples a run tail carries. */
export const TAIL_LEN = 600;
/** The demo run starts this far in, so the graph is full on load. */
export const PRESEEDED_ELAPSED_S = 60;
/** Pause between the end of one run and the start of the next. */
export const IDLE_GAP_MS = 4000;