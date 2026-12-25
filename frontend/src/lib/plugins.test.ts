import { describe, expect, it } from 'vitest';
import { pluginNamed, pluginToInstall } from './plugins';

describe('pluginNamed', () => {
  it('knows what VIceBench can install, however it is written', () => {
    expect(pluginNamed('Kerosene')).toBe('plugin-kerosene');
    expect(pluginNamed('kerosene 1.2')).toBe('plugin-kerosene');
    expect(pluginNamed('ViceBenchNatives')).toBe('plugin-natives');
    expect(pluginNamed('ViceBenchControl')).toBe('plugin-control');
    expect(pluginNamed('Some other mod')).toBeNull();
  });
});

describe('pluginToInstall', () => {
  // As `plugin_install::needs_plugin` words them.
  it('reads it from a message that asks for one', () => {
    expect(pluginToInstall('Capturing a vehicle needs Kerosene. Install it in App settings.')).toBe('plugin-kerosene');
    expect(
      pluginToInstall("Saved as the scene's start. Teleporting there needs the VIceBench plugin. Install it in App settings."),
    ).toBe('plugin-natives');
    expect(
      pluginToInstall("Couldn't apply: the scene's vehicle needs Kerosene. Install it in App settings."),
    ).toBe('plugin-kerosene');
  });

  it('knows an old one in the game', () => {
    expect(pluginToInstall('The plugin in your game is from another version of VIceBench. Close the game and update it in App settings.')).toBe('plugin-natives');
  });

  it('leaves other messages alone', () => {
    expect(pluginToInstall('Kerosene installed.')).toBeNull();
    expect(pluginToInstall('Pick a runner in App settings first.')).toBeNull();
  });
});
