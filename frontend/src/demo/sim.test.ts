/**
 * sim — the live simulation's sample/hitch cap: `SIM_SAMPLE_CAP` bounds
 * `Sim.samples`/`Sim.hitches` (oldest entries drop first) while
 * `sampleCount`/`hitchCount` keep the true running totals regardless of
 * trimming, so `RunStatus`'s progress reporting stays accurate past the cap.
 */
import { describe, expect, it } from 'vitest';

import { SAMPLE_MS, SIM_SAMPLE_CAP } from './constants';
import { advanceSamples, runStatusOf, sim, startRun } from './sim';

describe('sim sample/hitch cap', () => {
  it('caps the stored series but keeps the true running counts past the cap', () => {
    startRun(0, 0, 12345);
    const s = sim;
    expect(s).not.toBeNull();
    if (!s) return;

    // Advance well past the cap in one deterministic step — advanceSamples
    // is a pure function of `nowMs` vs. `lastSampleT`/`runStartedAt`, so this
    // doesn't need real time to pass.
    const past = SIM_SAMPLE_CAP + 500;
    advanceSamples(s, s.runStartedAt + past * SAMPLE_MS);

    expect(s.samples.length).toBe(SIM_SAMPLE_CAP);
    expect(s.hitches.length).toBeLessThanOrEqual(SIM_SAMPLE_CAP);
    // The stored arrays stop growing at the cap, but the true counts don't.
    expect(s.sampleCount).toBeGreaterThan(SIM_SAMPLE_CAP);
    expect(s.sampleCount).toBe(past);

    // RunStatus reports the true counts, not the capped arrays' lengths.
    const status = runStatusOf(s);
    expect(status?.sample_count).toBe(s.sampleCount);
    expect(status?.hitch_count).toBe(s.hitchCount);
  });
});
