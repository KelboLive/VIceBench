import { describe, expect, it } from 'vitest';
import type { RunRecord } from './api';
import { inWords, runBefore } from './in-words';

function run(id: string, fps: number, more: Partial<RunRecord> = {}): RunRecord {
  return {
    id,
    scene_name: 'Downtown',
    scene_macro_hash: 'h',
    scene_fingerprint: '',
    runner: 'vodka',
    contaminated: false,
    ab_test_id: null,
    stats: { avg_fps: fps },
    ...more,
  } as RunRecord;
}
const name = (r: RunRecord) => (r.runner === 'vodka' ? 'VODKA' : 'LARPCity');
const words = (now: RunRecord, ...rest: RunRecord[]) => inWords(now, runBefore(now, [now, ...rest]), name);

describe('a run in words', () => {
  it('says how it did against the last one', () => {
    expect(words(run('2', 104), run('1', 100))).toEqual({ text: '4% faster than last time', tone: 'good' });
    expect(words(run('2', 80), run('1', 100))).toEqual({ text: '20% slower than last time', tone: 'bad' });
    expect(words(run('2', 102), run('1', 100))).toEqual({ text: 'About the same as last time', tone: 'same' });
  });

  it('names the layer when that is what changed', () => {
    expect(words(run('2', 110), run('1', 100, { runner: 'larpcity' }))?.text).toBe('10% faster than on LARPCity');
  });

  it('leaves a run for a test to the test', () => {
    expect(words(run('2', 60, { ab_test_id: 'shadows' }), run('1', 100))).toBeNull();
  });

  it('only compares with a run that counts', () => {
    const now = run('4', 110);
    // Another scene, another recording under the same name, and a disturbed run.
    const rest = [
      run('3', 50, { contaminated: true }),
      run('2', 50, { scene_macro_hash: 'other' }),
      run('1', 50, { scene_name: 'Beach' }),
      run('t', 50, { ab_test_id: 'shadows' }),
    ];
    expect(words(now, ...rest)).toBeNull();
    expect(words(now, ...rest, run('0', 100))?.text).toBe('10% faster than last time');
    expect(words(run('5', 10, { contaminated: true }), run('0', 100))).toBeNull();
  });
});
