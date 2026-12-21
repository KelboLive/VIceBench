/**
 * Simulation timing constants shared across the demo modules. Leaf module —
 * no imports, so series/sim/demoState/ipc can all import downward into it.
 */

/** Sampling rate — the backend's metrics pump runs at 10 Hz. */
export const SAMPLE_MS = 100;
/** Telemetry batch period (the real pump emits every 100 ms). */
export const BATCH_MS = 100;
/** `RUN_TAIL_LEN` — how many samples a run tail carries. */
export const TAIL_LEN = 600;
/**
 * Hard cap on the in-flight simulation's own sample/hitch history
 * (`demo/sim.ts`'s `Sim.samples`/`Sim.hitches`), independent of the much
 * smaller `TAIL_LEN` sent over the wire. The UI only lets a run go up to
 * 3600 s (60 min) at `SAMPLE_MS` = 100 ms — 36 000 samples — so this cap sits
 * comfortably above every UI-reachable duration and never trims a normal run;
 * it only guards the pathological case (a duration set past the UI's range,
 * or a run that never ends) from growing these arrays without bound for the
 * life of the run.
 */
export const SIM_SAMPLE_CAP = 50_000;
/** The demo run starts this far in, so the graph is full on load. */
export const PRESEEDED_ELAPSED_S = 60;
/** Pause between the end of one run and the start of the next. */
export const IDLE_GAP_MS = 4000;