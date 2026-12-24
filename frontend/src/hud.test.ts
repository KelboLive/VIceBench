/**
 * Pure-logic tests for the HUD's helpers: how each overlay tile renders from
 * the latest telemetry snapshot and run status, plus the frametime-graph
 * math (stutter threshold + bar geometry). Fixtures mirror the lib/api wire
 * types.
 */
import { describe, expect, it } from 'vitest';

import type { GraphicsConfig, PendingSummary, RunStatus, Snapshot } from './lib/api';
import {
  DEFAULT_HUD,
  HUD_BASE_HEIGHT,
  HUD_BASE_WIDTH,
  frametimeBars,
  freecamTileContent,
  graphicsPills,
  stutterThreshold,
  tileRender,
} from './hud';
import type { FreecamHotkeyLabels } from './hud';

function pendingSummary(overrides: Partial<PendingSummary> = {}): PendingSummary {
  return {
    duration_s: 0,
    event_count: 0,
    category: 'Freecam',
    requires_mods: [],
    starting_checkpoint: '',
    scene_state: null,
    waypoint_count: 0,
    cam_waypoint_count: 0,
    last_cam_waypoint_leg_ms: null,
    cam_waypoints: [],
    waypoints: [],
    ...overrides,
  };
}

const noHotkeys: FreecamHotkeyLabels = {
  add: null,
  undo: null,
  legIncrease: null,
  legDecrease: null,
  detail: null,
};

function snapshot(overrides: Partial<Snapshot> = {}): Snapshot {
  return {
    t_ms: 1000,
    fps: 60,
    frame_ms: 16.6,
    cpu_process_percent: 25,
    cpu_system_percent: 10,
    ram_process_mb: 4096,
    ram_system_used_mb: 16384,
    vram_used_mb: 6144,
    vram_budget_mb: 8192,
    vram_valid: true,
    gpu: { util_percent: null, power_watts: null, core_clock_mhz: null, mem_clock_mhz: null, temp_c: null },
    ...overrides,
  };
}

function runStatus(overrides: Partial<RunStatus> = {}): RunStatus {
  return {
    scene_name: 'Downtown Cruise',
    scene_starting_checkpoint: '',
    scene_requires_mods: [],
    low_1pct_fps: 48.2,
    low_0_1pct_fps: 39.6,
    elapsed_s: 12,
    target_s: 30,
    progress: 0.4,
    sample_count: 720,
    hitch_count: 0,
    ...overrides,
  };
}

describe('hand-mirrored HUD constants — backend parity guard', () => {
  // These mirror backend constants BY HAND. The backend values live in
  // src-tauri/src/commands.rs (HUD_BASE_WIDTH / HUD_BASE_HEIGHT) and
  // src-tauri/src/hud_config.rs (HudConfig::default()). If a backend change
  // requires a mirror update, update both sides deliberately and update these
  // pins in the same review — an unreviewed change to the mirror fails here.
  it('HUD_BASE_WIDTH / HUD_BASE_HEIGHT match commands.rs', () => {
    expect(HUD_BASE_WIDTH).toBe(232);
    // Grew from 312 to fit the two new live percentile-low rows
    // (Low1Pct/Low01Pct) in the default tile grid.
    expect(HUD_BASE_HEIGHT).toBe(346);
  });

  it('DEFAULT_HUD matches HudConfig::default() in hud_config.rs', () => {
    expect(DEFAULT_HUD).toEqual({
      corner: 'TopLeft',
      opacity: 1,
      scale: 1,
      show_graphics: true,
      tiles: [
        { id: 'Fps', visible: true },
        { id: 'Low1Pct', visible: true },
        { id: 'Low01Pct', visible: true },
        { id: 'Frame', visible: true },
        { id: 'Cpu', visible: true },
        { id: 'Vram', visible: true },
        { id: 'Gpu', visible: true },
        { id: 'Ram', visible: true },
        { id: 'Hitches', visible: true },
        { id: 'Freecam', visible: true },
      ],
    });
  });
});

describe('tileRender with no data (null latest/run)', () => {
  it('every tile falls back to zero', () => {
    expect(tileRender('Fps', null, null)).toEqual({ label: 'FPS', value: '0.0' });
    expect(tileRender('Low1Pct', null, null)).toEqual({ label: '1% low', value: '0.0' });
    expect(tileRender('Low01Pct', null, null)).toEqual({ label: '0.1% low', value: '0.0' });
    expect(tileRender('Frame', null, null)).toEqual({ label: 'Frame', value: '0.0 ms' });
    expect(tileRender('Cpu', null, null)).toEqual({ label: 'CPU', value: '0%' });
    expect(tileRender('Vram', null, null)).toEqual({ label: 'VRAM', value: '0 MB' });
    expect(tileRender('Gpu', null, null)).toEqual({
      label: 'GPU',
      value: 'n/a / n/a',
      title: 'NVIDIA GPUs only — no NVML, a non-NVIDIA GPU, or the reading failed',
    });
    expect(tileRender('Ram', null, null)).toEqual({ label: 'RAM', value: '0 MB' });
    expect(tileRender('Hitches', null, null)).toEqual({ label: 'Stutters', value: '0', tone: 'good' });
  });
});

describe('tileRender Low1Pct/Low01Pct — run-scoped, not snapshot-scoped', () => {
  it('reads live off RunStatus, recomputed every tick, not off the end-of-run report', () => {
    expect(tileRender('Low1Pct', null, runStatus({ low_1pct_fps: 48.2 }))).toEqual({
      label: '1% low',
      value: '48.2',
    });
    expect(tileRender('Low01Pct', null, runStatus({ low_0_1pct_fps: 39.6 }))).toEqual({
      label: '0.1% low',
      value: '39.6',
    });
  });

  it('a populated snapshot has no bearing on these two — only run matters', () => {
    expect(
      tileRender('Low1Pct', snapshot({ fps: 999 }), runStatus({ low_1pct_fps: 48.2 })),
    ).toEqual({ label: '1% low', value: '48.2' });
  });
});

describe('tileRender with a populated snapshot', () => {
  it('Fps formats to one decimal place', () => {
    expect(tileRender('Fps', snapshot({ fps: 59.94 }), null)).toEqual({ label: 'FPS', value: '59.9' });
  });

  it('Frame appends the ms unit', () => {
    expect(tileRender('Frame', snapshot({ frame_ms: 16.66 }), null)).toEqual({ label: 'Frame', value: '16.7 ms' });
  });

  it('Cpu rounds to a whole percent', () => {
    expect(tileRender('Cpu', snapshot({ cpu_process_percent: 25.4 }), null)).toEqual({ label: 'CPU', value: '25%' });
    expect(tileRender('Cpu', snapshot({ cpu_process_percent: 25.6 }), null)).toEqual({ label: 'CPU', value: '26%' });
  });

  it('Vram and Ram report whole MB', () => {
    expect(tileRender('Vram', snapshot({ vram_used_mb: 6144.2 }), null)).toEqual({ label: 'VRAM', value: '6144 MB' });
    expect(tileRender('Ram', snapshot({ ram_process_mb: 4096.7 }), null)).toEqual({ label: 'RAM', value: '4097 MB' });
  });

  it('Vram shows a warning instead of a degraded 0 when the poll failed', () => {
    expect(tileRender('Vram', snapshot({ vram_used_mb: 0, vram_valid: false }), null)).toEqual({
      label: 'VRAM',
      value: 'n/a',
      tone: 'warn',
    });
  });

  it('Gpu reports whole numbers once telemetry is actually available', () => {
    expect(
      tileRender(
        'Gpu',
        snapshot({ gpu: { util_percent: 42.6, power_watts: 120, core_clock_mhz: 1800, mem_clock_mhz: 7000, temp_c: 67.4 } }),
        null,
      ),
    ).toEqual({ label: 'GPU', value: '43% / 67°C', title: undefined });
  });

  it('Gpu carries the NVIDIA-only title when only one field is unavailable', () => {
    expect(
      tileRender(
        'Gpu',
        snapshot({ gpu: { util_percent: 42.6, power_watts: null, core_clock_mhz: null, mem_clock_mhz: null, temp_c: null } }),
        null,
      ),
    ).toEqual({
      label: 'GPU',
      value: '43% / n/a',
      title: 'NVIDIA GPUs only — no NVML, a non-NVIDIA GPU, or the reading failed',
    });
  });
});

describe('tileRender Hitches tone', () => {
  it('zero hitches reads as good', () => {
    expect(tileRender('Hitches', null, runStatus({ hitch_count: 0 }))).toEqual({
      label: 'Stutters',
      value: '0',
      tone: 'good',
    });
  });

  it('any hitch count above zero reads as warn', () => {
    expect(tileRender('Hitches', null, runStatus({ hitch_count: 1 }))).toEqual({
      label: 'Stutters',
      value: '1',
      tone: 'warn',
    });
    expect(tileRender('Hitches', null, runStatus({ hitch_count: 42 }))).toEqual({
      label: 'Stutters',
      value: '42',
      tone: 'warn',
    });
  });
});

describe('stutterThreshold', () => {
  it('flags nothing until there are at least 3 samples', () => {
    expect(stutterThreshold([])).toBe(Number.POSITIVE_INFINITY);
    expect(stutterThreshold([10])).toBe(Number.POSITIVE_INFINITY);
    expect(stutterThreshold([10, 10])).toBe(Number.POSITIVE_INFINITY);
  });

  it('a flat window has zero spread — the threshold equals the mean', () => {
    expect(stutterThreshold([10, 10, 10, 10])).toBe(10);
  });

  it('is mean + 2σ: a lone 30 ms spike among 10 ms frames is flagged', () => {
    // mean 12, σ 6 → threshold 24: the 30 ms frame exceeds it, 10 ms frames do not.
    expect(stutterThreshold([10, 10, 10, 10, 10, 10, 10, 10, 10, 30])).toBeCloseTo(24, 6);
  });
});

describe('frametimeBars', () => {
  it('an empty window produces no bars', () => {
    expect(frametimeBars([], 200, 56)).toEqual([]);
  });

  it('one bar per sample, ordered left to right, filling the view height', () => {
    const bars = frametimeBars([10, 12, 11, 13], 200, 56);
    expect(bars).toHaveLength(4);
    for (let i = 1; i < bars.length; i++) {
      expect(bars[i].x).toBeGreaterThan(bars[i - 1].x);
    }
    for (const b of bars) {
      expect(b.w).toBeGreaterThan(0);
      expect(b.y).toBeGreaterThanOrEqual(0);
      expect(b.h).toBeGreaterThanOrEqual(0);
      expect(b.y + b.h).toBeCloseTo(56, 6);
    }
  });

  it('a frame at 2.5× the median fills the graph; bigger spikes clamp to the top', () => {
    // median 10 → maxMs 25: the 25 ms bar reaches y=0; a 100 ms spike clamps there too.
    const bars = frametimeBars([10, 10, 25], 200, 56);
    expect(bars[2].y).toBeCloseTo(0, 6);
    expect(bars[2].h).toBeCloseTo(56, 6);
    expect(bars[0].h).toBeCloseTo((10 / 25) * 56, 6);
    const clamped = frametimeBars([10, 10, 100], 200, 56);
    expect(clamped[2].y).toBeCloseTo(0, 6);
  });

  it('bars above the stutter threshold are flagged, the rest are not', () => {
    // mean 12, σ 6 → threshold 24: only the 30 ms frame is a stutter.
    const bars = frametimeBars([10, 10, 10, 10, 10, 10, 10, 10, 10, 30], 200, 56);
    expect(bars.filter((b) => b.stutter)).toHaveLength(1);
    expect(bars[9].stutter).toBe(true);
    expect(bars[0].stutter).toBe(false);
  });
});

describe('graphicsPills — the HUD\'s two graphics pills', () => {
  const none: GraphicsConfig = {
    upscaler: null,
    upscaler_mode: null,
    frame_generation: null,
    frame_generator: null,
  };

  it('a fully configured pair renders bright pills with chips', () => {
    const p = graphicsPills({
      upscaler: 'dlss',
      upscaler_mode: 'quality',
      frame_generation: '3x',
      frame_generator: 'dlss',
    });
    expect(p.upscaler).toEqual({
      active: true,
      name: 'DLSS',
      mode: 'Quality',
      title: 'DLSS upscaling at Quality mode',
    });
    expect(p.frameGen).toEqual({
      active: true,
      multiplier: '3x',
      generator: 'DLSS',
      title: 'Frame generation 3x, generated by DLSS',
    });
  });

  it('absent keys are the game defaults: muted pills, no chips', () => {
    const p = graphicsPills(none);
    expect(p.upscaler.active).toBe(false);
    expect(p.upscaler.name).toBe('No upscaling');
    expect(p.upscaler.mode).toBeNull();
    expect(p.frameGen.active).toBe(false);
    expect(p.frameGen.multiplier).toBe('off');
    expect(p.frameGen.generator).toBeNull();
  });

  it('frame generation off drops the generator chip even when set', () => {
    const p = graphicsPills({ ...none, frame_generation: 'off', frame_generator: 'dlss' });
    expect(p.frameGen.active).toBe(false);
    expect(p.frameGen.multiplier).toBe('off');
    expect(p.frameGen.generator).toBeNull();
  });

  it('DLSS at native mode reads DLAA; another upscaler reads Native', () => {
    expect(
      graphicsPills({ ...none, upscaler: 'dlss', upscaler_mode: 'native' }).upscaler.mode,
    ).toBe('DLAA');
    expect(
      graphicsPills({ ...none, upscaler: 'fsr', upscaler_mode: 'native' }).upscaler.mode,
    ).toBe('Native');
  });

  it('mode tokens title-case', () => {
    expect(
      graphicsPills({ ...none, upscaler: 'xess', upscaler_mode: 'ultra performance' }).upscaler
        .mode,
    ).toBe('Ultra Performance');
  });

  it('an upscaler without a mode shows no chip', () => {
    const p = graphicsPills({ ...none, upscaler: 'fsr' });
    expect(p.upscaler.mode).toBeNull();
    expect(p.upscaler.title).toBe('FSR upscaling');
  });

  it('an unknown token never renders undefined', () => {
    const p = graphicsPills({ ...none, upscaler: 'nonsense', frame_generation: '9x' });
    expect(p.upscaler.name).toBe('No upscaling');
    expect(p.frameGen.multiplier).toBe('9x');
  });
});

describe('freecamTileContent — the HUD\'s Freecam tile', () => {
  it('renders nothing when there is no pending freecam flythrough', () => {
    expect(freecamTileContent(null, 0.18, noHotkeys, false)).toEqual({ compact: null, expanded: null });
    expect(freecamTileContent(pendingSummary({ cam_waypoint_count: 0 }), 0.18, noHotkeys, false)).toEqual({
      compact: null,
      expanded: null,
    });
  });

  it('a single stop prompts for a second one, with no leg to show yet', () => {
    const content = freecamTileContent(
      pendingSummary({ cam_waypoint_count: 1, last_cam_waypoint_leg_ms: null }),
      0.18,
      noHotkeys,
      false,
    );
    expect(content.compact).toBe('1 stop · add another to set pacing');
    expect(content.expanded).toBeNull();
  });

  it('multiple stops show the count and the last leg, in seconds to one decimal', () => {
    const content = freecamTileContent(
      pendingSummary({ cam_waypoint_count: 3, last_cam_waypoint_leg_ms: 2500 }),
      0.18,
      noHotkeys,
      false,
    );
    expect(content.compact).toBe('3 stops · last leg 2.5s');
    expect(content.expanded).toBeNull();
  });

  it('stays compact-only until the detail hotkey expands it', () => {
    const pending = pendingSummary({ cam_waypoint_count: 2, last_cam_waypoint_leg_ms: 3000 });
    expect(freecamTileContent(pending, 0.18, noHotkeys, false).expanded).toBeNull();
    const expanded = freecamTileContent(pending, 0.18, noHotkeys, true).expanded;
    expect(expanded).not.toBeNull();
  });

  it('the expanded view leads with the app-default ease, labelled as such', () => {
    const pending = pendingSummary({ cam_waypoint_count: 2, last_cam_waypoint_leg_ms: 3000 });
    const expanded = freecamTileContent(pending, 0.25, noHotkeys, true).expanded;
    expect(expanded?.[0]).toBe('Ease: 0.25 (app default)');
  });

  it('the expanded legend lists only the hotkeys that are actually set', () => {
    const pending = pendingSummary({ cam_waypoint_count: 2, last_cam_waypoint_leg_ms: 3000 });
    const labels: FreecamHotkeyLabels = {
      add: 'Home',
      undo: null,
      legIncrease: 'PageUp',
      legDecrease: null,
      detail: 'Delete',
    };
    const expanded = freecamTileContent(pending, 0.18, labels, true).expanded ?? [];
    expect(expanded.some(l => l.includes('Home'))).toBe(true);
    expect(expanded.some(l => l.includes('PageUp'))).toBe(true);
    expect(expanded.some(l => l.includes('Delete'))).toBe(true);
    // undo and legDecrease are unset (null) — nothing in the legend names them.
    expect(expanded.some(l => l.toLowerCase().includes('undo'))).toBe(false);
    expect(expanded.some(l => l.includes('shorter'))).toBe(false);
  });
});
