// @vitest-environment jsdom
/**
 * `queue_weather_settings_matrix`'s demo IPC case: gates mirror
 * `queue_weather_settings_matrix_inner`'s (busy/checkpoint/suite-active,
 * unknown scene, unknown/Start-only setting, empty values), and the happy
 * path queues `weathers.length * values.length * repetitions` passes and
 * marks the suite so `advanceSuite`'s completion line names the setting key.
 */
import { afterEach, describe, expect, it } from 'vitest';

import { handleInvoke } from './ipc';
import { demo } from './state';
import { SCENES } from './data';

function resetSuite() {
  demo.suiteActive = false;
  demo.suiteQueue = [];
  demo.suiteTotal = 0;
  demo.checkpointPending = false;
  demo.playing = false;
  demo.suiteIsWeatherMatrix = false;
  demo.weatherMatrixSettingKey = '';
  demo.message = null;
}

describe('demo queue_weather_settings_matrix', () => {
  afterEach(resetSuite);

  it('refuses an unknown scene', () => {
    expect(() =>
      handleInvoke('queue_weather_settings_matrix', {
        sceneName: 'No Such Scene',
        settingKey: 'display_mode',
        values: ['windowed'],
        weathers: ['am_clear'],
        repetitions: 1,
      }),
    ).toThrow(/not found/);
  });

  it('refuses an unknown setting key', () => {
    expect(() =>
      handleInvoke('queue_weather_settings_matrix', {
        sceneName: SCENES[0].name,
        settingKey: 'no_such_setting',
        values: ['windowed'],
        weathers: ['am_clear'],
        repetitions: 1,
      }),
    ).toThrow(/isn't a setting/);
  });

  it('refuses a Start-only setting', () => {
    expect(() =>
      handleInvoke('queue_weather_settings_matrix', {
        sceneName: SCENES[0].name,
        settingKey: 'hdr',
        values: ['on'],
        weathers: ['am_clear'],
        repetitions: 1,
      }),
    ).toThrow(/relaunch/);
  });

  it('refuses an empty matrix (no weathers, values, or repetitions)', () => {
    expect(() =>
      handleInvoke('queue_weather_settings_matrix', {
        sceneName: SCENES[0].name,
        settingKey: 'display_mode',
        values: ['windowed'],
        weathers: [],
        repetitions: 1,
      }),
    ).toThrow(/at least one weather/);
  });

  it('queues weathers x values x repetitions passes and tags the suite', () => {
    handleInvoke('queue_weather_settings_matrix', {
      sceneName: SCENES[0].name,
      settingKey: 'display_mode',
      values: ['windowed', 'borderless'],
      weathers: ['am_clear', 'am_rain'],
      repetitions: 2,
    });
    expect(demo.suiteActive).toBe(true);
    expect(demo.suiteTotal).toBe(8); // 2 weathers x 2 values x 2 reps
    expect(demo.suiteIsWeatherMatrix).toBe(true);
    expect(demo.weatherMatrixSettingKey).toBe('display_mode');
  });

  it('refuses while a suite is already active', () => {
    demo.suiteActive = true;
    expect(() =>
      handleInvoke('queue_weather_settings_matrix', {
        sceneName: SCENES[0].name,
        settingKey: 'display_mode',
        values: ['windowed'],
        weathers: ['am_clear'],
        repetitions: 1,
      }),
    ).toThrow(/suite is already running/);
  });
});
