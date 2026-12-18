/**
 * Pure-logic tests for the HUD's tileRender helper: how each overlay tile
 * renders from the latest telemetry snapshot and run status. Fixtures mirror
 * the lib/api wire types.
 */
import { describe, expect, it } from 'vitest';

import type { RunStatus, Snapshot } from './lib/api';
import { DEFAULT_HUD, HUD_BASE_HEIGHT, HUD_BASE_WIDTH, tileRender } from './hud';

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
    ...overrides,
  };
}

function runStatus(overrides: Partial<RunStatus> = {}): RunStatus {
  return {
    scene_name: 'Downtown Cruise',
    scene_starting_checkpoint: '',
    scene_requires_mods: [],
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
    expect(HUD_BASE_WIDTH).toBe(220);
    expect(HUD_BASE_HEIGHT).toBe(228);
  });

  it('DEFAULT_HUD matches HudConfig::default() in hud_config.rs', () => {
    expect(DEFAULT_HUD).toEqual({
      corner: 'TopLeft',
      opacity: 1,
      scale: 1,
      tiles: [
        { id: 'Fps', visible: true },
        { id: 'Frame', visible: true },
        { id: 'Cpu', visible: true },
        { id: 'Vram', visible: true },
        { id: 'Ram', visible: true },
        { id: 'Hitches', visible: true },
      ],
    });
  });
});

describe('tileRender with no data (null latest/run)', () => {
  it('every tile falls back to zero', () => {
    expect(tileRender('Fps', null, null)).toEqual({ label: 'FPS', value: '0.0' });
    expect(tileRender('Frame', null, null)).toEqual({ label: 'Frame', value: '0.0 ms' });
    expect(tileRender('Cpu', null, null)).toEqual({ label: 'CPU', value: '0%' });
    expect(tileRender('Vram', null, null)).toEqual({ label: 'VRAM', value: '0 MB' });
    expect(tileRender('Ram', null, null)).toEqual({ label: 'RAM', value: '0 MB' });
    expect(tileRender('Hitches', null, null)).toEqual({ label: 'Hitches', value: '0', tone: 'good' });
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
});

describe('tileRender Hitches tone', () => {
  it('zero hitches reads as good', () => {
    expect(tileRender('Hitches', null, runStatus({ hitch_count: 0 }))).toEqual({
      label: 'Hitches',
      value: '0',
      tone: 'good',
    });
  });

  it('any hitch count above zero reads as warn', () => {
    expect(tileRender('Hitches', null, runStatus({ hitch_count: 1 }))).toEqual({
      label: 'Hitches',
      value: '1',
      tone: 'warn',
    });
    expect(tileRender('Hitches', null, runStatus({ hitch_count: 42 }))).toEqual({
      label: 'Hitches',
      value: '42',
      tone: 'warn',
    });
  });
});
