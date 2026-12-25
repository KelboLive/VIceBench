// @vitest-environment jsdom
/**
 * AbReportCard — the shareable A/B report. Pure render: checks the verdict
 * summary, per-arm numbers and that each non-control arm carries its call
 * pill (reusing `callTone`/the same labels as the live Verdict card).
 */
import { describe, expect, it } from 'vitest';
import { render, screen } from '@testing-library/react';

import { AbReportCard } from './AbReportCard';
import type { AbTest, AbVerdict } from '../lib/api';

const hardware = {
  cpu_name: 'i7-13700K',
  logical_cores: 16,
  physical_cores: 8,
  ram_total_mb: 32768,
  os: 'Windows 11',
  gpu_name: 'RTX 4070',
  gpu_vram_total_mb: 12288,
  tool_version: '0.6.0',
};

function test(overrides: Partial<AbTest> = {}): AbTest {
  return {
    id: '2026-12-17_140512_build-compare',
    axis: 'Build',
    scene_name: 'Downtown chase — Ch. 3',
    scene_macro_hash: 'abc123',
    scene_fingerprint: '',
    scene_starting_checkpoint: 'Downtown bookmark',
    settings_snapshot: {},
    hardware,
    driver_version: '552.12',
    arms: [
      { arm_id: 'a', label: 'Build A', value: null },
      { arm_id: 'b', label: 'Build B', value: null },
    ],
    control_arm_id: 'a',
    repetitions: 5,
    created_at: '2026-12-17T14:05:12-05:00',
    target_setting: null,
    weather: null,
    ...overrides,
  };
}

function verdict(): AbVerdict {
  return {
    test_id: test().id,
    axis: 'Build',
    scene_name: 'Downtown chase — Ch. 3',
    control_arm_id: 'a',
    repetitions: 5,
    fairness: [],
    arms: [
      {
        arm_id: 'a',
        label: 'Build A',
        is_control: true,
        run_count: 5,
        avg_fps_median: 87,
        avg_fps_min: 84,
        avg_fps_max: 90,
        low_1pct_median: 61,
        frame_ms_p95_median: 16.4,
        hitch_count_median: 0,
        below_repetitions: false,
      },
      {
        arm_id: 'b',
        label: 'Build B',
        is_control: false,
        run_count: 3,
        avg_fps_median: 95,
        avg_fps_min: 92,
        avg_fps_max: 98,
        low_1pct_median: 70,
        frame_ms_p95_median: 14.1,
        hitch_count_median: 0,
        below_repetitions: true,
      },
    ],
    deltas: [
      {
        arm_id: 'a',
        label: 'Build A',
        is_control: true,
        avg_fps_delta: 0,
        avg_fps_delta_pct: 0,
        low_1pct_delta: 0,
        frame_ms_p95_delta: 0,
        call: 'Control',
        p_value: null,
        avg_fps_ci_low: null,
        avg_fps_ci_high: null,
        summary: 'Baseline.',
      },
      {
        arm_id: 'b',
        label: 'Build B',
        is_control: false,
        avg_fps_delta: 8,
        avg_fps_delta_pct: 9.2,
        low_1pct_delta: 9,
        frame_ms_p95_delta: -2.3,
        call: 'LikelyReal',
        p_value: 0.01,
        avg_fps_ci_low: 4.2,
        avg_fps_ci_high: 11.8,
        summary: 'Build B is faster beyond run-to-run noise.',
      },
    ],
    summary: 'Build B is faster beyond run-to-run noise.',
  };
}

describe('AbReportCard', () => {
  it('shows the scene name, axis and verdict summary', () => {
    render(<AbReportCard test={test()} verdict={verdict()} />);
    expect(screen.getByText('Downtown chase — Ch. 3')).toBeInTheDocument();
    expect(screen.getByText(/build comparison/)).toBeInTheDocument();
    expect(screen.getByText('Build B is faster beyond run-to-run noise.')).toBeInTheDocument();
  });

  it('shows each arm\'s median avg FPS and run count', () => {
    render(<AbReportCard test={test()} verdict={verdict()} />);
    expect(screen.getByText('87')).toBeInTheDocument();
    expect(screen.getByText('95')).toBeInTheDocument();
    expect(screen.getByText(/3 runs of 5/)).toBeInTheDocument();
  });

  it('shows a call pill for the non-control arm but not the control arm', () => {
    render(<AbReportCard test={test()} verdict={verdict()} />);
    // Canonical Title Case labels (lib/verdict's callLabel) — the report card
    // used to render lowercase, which violated the Pill UI-text rule.
    expect(screen.getByText('Likely real')).toBeInTheDocument();
    expect(screen.queryByText('Baseline')).not.toBeInTheDocument();
  });

  it('shows a "Settings used" panel with the test\'s settings_snapshot overrides', () => {
    render(<AbReportCard test={test({ settings_snapshot: { ShadowQuality: 'Low' } })} verdict={verdict()} />);
    expect(screen.getByText('Settings used')).toBeInTheDocument();
    expect(screen.getByText('ShadowQuality')).toBeInTheDocument();
    expect(screen.getByText('Low')).toBeInTheDocument();
  });

  it('omits the "Settings used" panel when there are no overrides', () => {
    render(<AbReportCard test={test()} verdict={verdict()} />);
    expect(screen.queryByText('Settings used')).not.toBeInTheDocument();
  });
});
