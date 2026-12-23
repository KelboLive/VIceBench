/**
 * Unit tests for the pure Kerosene-suggestion helpers in `helpers.ts`. The
 * `sceneHasVehicle`/`pendingSceneNeedsKerosene` cases mirror
 * `checkpoint::vehicle_needs_kerosene`'s own Rust test module
 * (`src-tauri/src/checkpoint.rs`, `scene-setup vehicle flag (Phase 2)`
 * section) one-for-one, so the two stay in sync.
 */
import { describe, expect, it } from 'vitest';
import type { SceneState } from '../../lib/api';
import {
  appendRequires,
  pendingSceneNeedsKerosene,
  requiresMentions,
  sceneHasVehicle,
} from './helpers';

const baseState: SceneState = {
  x: 0,
  y: 0,
  z: 0,
  heading: 0,
  location_catalog_id: null,
  weather: '',
  weather_frozen: false,
  clear_wanted_level: false,
  captured_wanted_level: null,
  vehicle_model_key: null,
  vehicle_name: null,
  weapon_hash: null,
  weapon_name: null,
  invincible: false,
};

describe('sceneHasVehicle', () => {
  it('flags a captured model key', () => {
    expect(sceneHasVehicle({ ...baseState, vehicle_model_key: '10887769197653048297' })).toBe(
      true,
    );
  });

  it('flags an authored vehicle name', () => {
    expect(sceneHasVehicle({ ...baseState, vehicle_name: 'coquette4' })).toBe(true);
  });

  it('is false with no vehicle at all', () => {
    expect(sceneHasVehicle(baseState)).toBe(false);
  });

  it('treats a blank/whitespace-only name as no vehicle', () => {
    expect(sceneHasVehicle({ ...baseState, vehicle_name: '   ' })).toBe(false);
  });
});

describe('pendingSceneNeedsKerosene', () => {
  it('needs Kerosene when a vehicle is captured and no addon is configured', () => {
    expect(
      pendingSceneNeedsKerosene({ ...baseState, vehicle_name: 'coquette4' }, false),
    ).toBe(true);
  });

  it('does not need Kerosene once the addon folder is configured', () => {
    expect(
      pendingSceneNeedsKerosene({ ...baseState, vehicle_name: 'coquette4' }, true),
    ).toBe(false);
  });

  it('does not need Kerosene with no scene state at all', () => {
    expect(pendingSceneNeedsKerosene(null, false)).toBe(false);
  });

  it('does not need Kerosene with scene state but no vehicle', () => {
    expect(pendingSceneNeedsKerosene(baseState, false)).toBe(false);
  });
});

describe('requiresMentions', () => {
  it('matches an exact mention', () => {
    expect(requiresMentions('Kerosene', 'Kerosene')).toBe(true);
  });

  it('matches case-insensitively', () => {
    expect(requiresMentions('kerosene', 'Kerosene')).toBe(true);
  });

  it('matches one entry in a comma-separated list', () => {
    expect(requiresMentions('Some Mod, Kerosene, Another', 'Kerosene')).toBe(true);
  });

  it('does not match when absent', () => {
    expect(requiresMentions('Some Other Mod', 'Kerosene')).toBe(false);
  });

  it('does not match on an empty draft', () => {
    expect(requiresMentions('', 'Kerosene')).toBe(false);
  });
});

describe('appendRequires', () => {
  it('appends to an empty draft without a leading comma', () => {
    expect(appendRequires('', 'Kerosene')).toBe('Kerosene');
  });

  it('appends after existing entries, comma-separated', () => {
    expect(appendRequires('Some Mod', 'Kerosene')).toBe('Some Mod, Kerosene');
  });

  it('trims a whitespace-only draft to just the term', () => {
    expect(appendRequires('   ', 'Kerosene')).toBe('Kerosene');
  });
});
