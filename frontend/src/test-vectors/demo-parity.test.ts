/**
 * Parity guard for the demo fake backend's id and timestamp helpers. The
 * same shared vectors (src/test-vectors/demo-vectors.json) that the Rust side
 * asserts in src-tauri/src/run_record.rs (`demo_id_vectors_match_rust`, via
 * `include_str!`) and src-tauri/src/ab_test.rs
 * (`make_ab_id_matches_shared_slug_vectors`) are asserted here against the
 * mirrors in frontend/src/demo.ts — if one side drifts, one of the two suites
 * fails. That disagreement is the point.
 *
 * The rfc3339 cases pin `process.env.TZ` to Asia/Shanghai (UTC+8, no DST) so
 * the exact +08:00 strings hold on any machine; the pin is restored after the
 * suite. (Vitest's forks pool gives every test file its own process anyway,
 * and every other suite builds its expectations from Date itself.)
 */
import { afterAll, describe, expect, it } from 'vitest';

import {
  buildRunId,
  isValidAbId,
  makeAbId,
  makeRunId,
  runIdSlug,
  runStamp,
  toLocalRfc3339,
} from '../demo';

// tsconfig pins `types` to ["vite/client"], so @types/node isn't in the
// program — declare the one global the TZ pin needs.
declare const process: { env: Record<string, string | undefined> };

interface Case<TInput, TExpected> {
  name: string;
  description: string;
  input: TInput;
  expected: TExpected;
}

interface Vectors {
  $comment: string;
  slug: { cases: Case<string, string>[] };
  build: { cases: Case<{ stamp: string; slug: string }, string>[] };
  validate: { cases: Case<string, boolean>[] };
  rfc3339: { cases: Case<string, string>[] };
}

// Loaded through vite's eager glob rather than node:fs — same reason as
// wire.test.ts: tsconfig pins `types` to ["vite/client"], so @types/node
// isn't in the program. The glob is typed by vite/client.
const modules = import.meta.glob<{ default: Vectors }>('./demo-vectors.json', {
  eager: true,
});
const vectors = Object.values(modules)[0].default;

// Pin the zone before any Date rendering: Asia/Shanghai is UTC+8 year-round
// (no DST), so the rfc3339 expectations are exact strings on any machine.
const originalTz = process.env.TZ;
process.env.TZ = 'Asia/Shanghai';

afterAll(() => {
  if (originalTz === undefined) delete process.env.TZ;
  else process.env.TZ = originalTz;
});

describe('demo id helpers — shared parity vectors (Rust mirrors: run_record.rs, ab_test.rs)', () => {
  it('the vector file is not empty', () => {
    const total =
      vectors.slug.cases.length +
      vectors.build.cases.length +
      vectors.validate.cases.length +
      vectors.rfc3339.cases.length;
    expect(total).toBeGreaterThan(0);
  });

  it('runIdSlug matches the Rust slug rule', () => {
    for (const c of vectors.slug.cases) {
      expect(runIdSlug(c.input), c.name).toBe(c.expected);
    }
  });

  it('buildRunId joins stamp + slug (stamp alone when the slug is empty)', () => {
    for (const c of vectors.build.cases) {
      expect(buildRunId(c.input.stamp, c.input.slug), c.name).toBe(c.expected);
    }
  });

  it('isValidAbId matches the Rust validation rules', () => {
    for (const c of vectors.validate.cases) {
      expect(isValidAbId(c.input), c.name).toBe(c.expected);
    }
  });

  it('toLocalRfc3339 renders whole seconds with a ±HH:MM offset', () => {
    for (const c of vectors.rfc3339.cases) {
      expect(toLocalRfc3339(new Date(c.input)), c.name).toBe(c.expected);
    }
  });

  it('makeRunId/makeAbId compose the stamp and slug for a fixed instant', () => {
    const at = new Date('2026-12-17T14:30:00+08:00');
    expect(runStamp(at)).toBe('2026-12-17_143000');
    expect(makeRunId('Night Market Circuit', at)).toBe('2026-12-17_143000_night-market-circuit');
    expect(makeAbId('Night Market Circuit', at)).toBe('2026-12-17_143000_night-market-circuit');
    expect(makeRunId('!!!', at)).toBe('2026-12-17_143000');
  });
});
