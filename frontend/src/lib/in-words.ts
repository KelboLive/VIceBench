/** How a run went, in words: against the last one of the same scene. */
import type { RunRecord } from './api';
import { sceneIdentitiesMatch } from './verdict';

/** Two runs of the same thing differ by about this much, in percent. */
const SAME = 3;

/** The run before this one that it can be compared with: the same scene, and not
 * one that something else on the PC got in the way of. A run for a test had something
 * changed for it, so it's neither compared nor compared with; the test says what came
 * out. `history` is newest first. */
export function runBefore(record: RunRecord, history: RunRecord[]): RunRecord | null {
  const at = history.findIndex(r => r.id === record.id);
  if (at < 0 || record.ab_test_id !== null) return null;
  return (
    history
      .slice(at + 1)
      .find(
        r =>
          !r.contaminated &&
          r.ab_test_id === null &&
          r.scene_name === record.scene_name &&
          sceneIdentitiesMatch(r.scene_macro_hash, r.scene_fingerprint, record.scene_macro_hash, record.scene_fingerprint),
      ) ?? null
  );
}

export interface InWords {
  text: string;
  tone: 'good' | 'bad' | 'same';
}

/** "4% faster than last time", or `null` when there's nothing to compare with.
 * Names the layer when that's what changed. */
export function inWords(
  record: RunRecord,
  before: RunRecord | null,
  layerName: (record: RunRecord) => string,
): InWords | null {
  if (before === null || record.contaminated || before.stats.avg_fps <= 0) return null;
  const pct = Math.round((record.stats.avg_fps / before.stats.avg_fps - 1) * 100);
  const then = record.runner === before.runner ? 'last time' : `on ${layerName(before)}`;
  if (Math.abs(pct) < SAME) return { text: `About the same as ${then}`, tone: 'same' };
  return pct > 0
    ? { text: `${pct}% faster than ${then}`, tone: 'good' }
    : { text: `${-pct}% slower than ${then}`, tone: 'bad' };
}
