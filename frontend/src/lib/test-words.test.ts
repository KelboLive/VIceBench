import { describe, expect, it } from 'vitest';
import type { AbTest, RunRecord, SettingRow } from './api';
import { daysAgo, testWords } from './test-words';

const test = (over: Partial<AbTest> = {}): AbTest =>
  ({
    id: 't',
    axis: 'Settings',
    scene_name: 'Drive',
    scene_macro_hash: 'h',
    scene_fingerprint: '',
    scene_starting_checkpoint: '',
    settings_snapshot: {},
    hardware: { cpu_name: 'c', gpu_name: 'g' },
    driver_version: null,
    arms: [
      { arm_id: 'a', label: 'quality', value: 'quality' },
      { arm_id: 'b', label: 'performance', value: 'performance' },
      { arm_id: 'c', label: 'balanced', value: 'balanced' },
    ],
    control_arm_id: 'a',
    repetitions: 3,
    created_at: new Date().toISOString(),
    target_setting: 'upscaler_mode',
    weather: null,
    ...over,
  }) as AbTest;
const runs = (arm: string, ...fps: number[]): RunRecord[] =>
  fps.map(
    (avg_fps, i) =>
      ({
        id: `${arm}${i}`,
        ab_test_id: 't',
        arm_id: arm,
        scene_name: 'Drive',
        scene_macro_hash: 'h',
        scene_fingerprint: '',
        scene_starting_checkpoint: '',
        settings_snapshot: { upscaler_mode: arm },
        hardware: { cpu_name: 'c', gpu_name: 'g' },
        driver_version: null,
        contaminated: false,
        stats: { avg_fps, low_1pct_fps: 1, frame_ms_p95: 1, hitch_count: 0 },
      }) as unknown as RunRecord,
  );
const settings = [{ key: 'upscaler_mode', label: 'Upscaler mode' }] as SettingRow[];
const title = (t: AbTest, h: RunRecord[]) => testWords(t, h, settings).title;

describe('testWords', () => {
  it('names the fastest and the slowest, whichever came first', () => {
    const h = [...runs('a', 80, 81, 79), ...runs('b', 100, 101, 99), ...runs('c', 90, 91, 89)];
    expect(title(test(), h)).toBe('Upscaler mode: Performance gives you 25% more FPS than Quality');
    expect(testWords(test(), h, settings).about).toBe('Drive, 9 runs, today');
  });

  it('says so when it could be luck', () => {
    const h = [...runs('a', 80, 95, 88), ...runs('b', 90, 78, 97), ...runs('c', 85, 96, 80)];
    expect(title(test(), h)).toBe('Upscaler mode: no real difference');
    const once = testWords(test({ repetitions: 1 }), [...runs('a', 80), ...runs('b', 100), ...runs('c', 90)], settings);
    expect(once.title).toContain('25% more');
    expect(once.about).toContain('it can be luck');
  });

  it('says how far it is, not counting runs that do not compare', () => {
    expect(title(test(), [])).toBe('Upscaler mode: no runs yet');
    const h = [...runs('a', 80, 81), ...runs('b', 100)];
    h[0].contaminated = true;
    expect(testWords(test(), h, settings)).toMatchObject({ title: 'Upscaler mode: 2 of 9 runs done', left: 7, done: false });
    // A side with more than its share doesn't stand in for one with less.
    expect(testWords(test(), runs('a', 1, 2, 3, 4, 5), settings).left).toBe(6);
  });

  it('names what is compared', () => {
    expect(title(test({ weather: 'am_rain' }), [])).toBe('Upscaler mode in rain weather: no runs yet');
    expect(title(test({ axis: 'Weather', target_setting: null }), [])).toBe('Weather: no runs yet');
    const mine = test({
      axis: 'Build',
      target_setting: null,
      arms: [
        { arm_id: 'a', label: 'Old version', value: null },
        { arm_id: 'b', label: 'New version', value: null },
      ],
    });
    expect(title(mine, [])).toBe('Old version or New version: no runs yet');
  });
});

it('daysAgo counts days, not hours', () => {
  const now = new Date(2026, 11, 24, 0, 30);
  expect(daysAgo(new Date(2026, 11, 23, 23, 50).toISOString(), now)).toBe('yesterday');
  expect(daysAgo(new Date(2026, 11, 21, 12).toISOString(), now)).toBe('3 days ago');
  expect(daysAgo(new Date(2026, 11, 24, 0, 5).toISOString(), now)).toBe('today');
  expect(daysAgo('nonsense', now)).toBe('');
});
