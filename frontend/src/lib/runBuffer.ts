/**
 * Rolling-buffer lifecycle for the current/last run — the pure decision
 * logic extracted from the store provider (state.tsx) so it can be unit
 * tested without React.
 *
 * The store keeps two buffers — frame-time samples and hitches — fed by the
 * 10 Hz telemetry stream. Both are capped at GRAPH_WINDOW (600) entries,
 * mirroring the backend's RUN_TAIL_LEN; the cap is enforced on the frontend
 * too so the buffer invariant never depends on the backend staying in step.
 *
 * Lifecycle rules:
 * - A FRESH run (run goes null → some) clears both buffers: the graph starts
 *   blank for the new run.
 * - A RESTART (run stays some, but sample_count decreased or elapsed_s
 *   regressed) clears both buffers. The elapsed_s check exists because a
 *   restart landing between telemetry batches at equal counts (0 → 0) would
 *   otherwise look like a continuation — old samples would bleed into the
 *   new run's graph.
 * - A FINISHED run (run goes some → null) does NOT clear: data stays on
 *   screen until the next run starts, so the graph and stat tiles never
 *   blank while idle.
 *
 * Bootstrap seeding applies the same cap: the backend's run_tail is capped
 * to the window before it seeds the buffers.
 */
import type { RunStatus } from './api';

/**
 * True when the rolling buffers must be cleared before `next` is applied.
 *
 * @param prev The run status seen on the previous telemetry batch (null
 *   before the first batch, or while no run is active).
 * @param next The run status carried by the incoming batch.
 */
export function shouldClearBuffers(prev: RunStatus | null, next: RunStatus | null): boolean {
  // Fresh run: nothing was running before, something is now.
  if (prev === null && next !== null) return true;
  // Restart: still "running", but the counters went backwards. sample_count
  // decreasing is the obvious signal; elapsed_s regressing catches a restart
  // that lands between telemetry batches at equal counts (0 → 0), which
  // would otherwise let old samples bleed into the new run's graph.
  if (
    prev !== null &&
    next !== null &&
    (next.sample_count < prev.sample_count || next.elapsed_s < prev.elapsed_s)
  ) {
    return true;
  }
  // Steady progression (counts/elapsed increasing), a batch carrying the
  // same run unchanged, or the run finishing (next === null — data stays on
  // screen until the next run starts): keep the buffers.
  return false;
}

/**
 * Append `additions` to `prev`, keeping only the last `cap` entries when the
 * result would exceed the cap. Never mutates `prev`; returns `prev`'s
 * contents as a new array.
 */
export function appendCapped<T>(prev: T[], additions: T[], cap: number): T[] {
  const next = prev.concat(additions);
  return next.length > cap ? next.slice(next.length - cap) : next;
}

/**
 * Cap a bootstrap tail (the backend's run_tail) to the last `cap` entries.
 * Under-cap tails pass through untouched.
 */
export function seedCapped<T>(tail: T[], cap: number): T[] {
  return tail.length > cap ? tail.slice(tail.length - cap) : tail;
}