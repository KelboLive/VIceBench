/**
 * The rule for anything that needs a plugin: say which one, and make that a
 * link to where it's installed. These find the plugin a text is about, so scene
 * tags and the backend's messages follow the rule without carrying a link.
 */
import { FOCUS_PLUGIN_ROWS } from './focus';

export type PluginRow = (typeof FOCUS_PLUGIN_ROWS)[keyof typeof FOCUS_PLUGIN_ROWS];

/** The plugin a name means, as people write them in a scene's "Requires".
 * `null` for a mod VIceBench doesn't install. */
export function pluginNamed(name: string): PluginRow | null {
  if (/kerosene/i.test(name)) return FOCUS_PLUGIN_ROWS.kerosene;
  if (/vicebench\s*control/i.test(name)) return FOCUS_PLUGIN_ROWS.control;
  if (/vicebench|vicehook/i.test(name)) return FOCUS_PLUGIN_ROWS.natives;
  if (/presentmon/i.test(name)) return FOCUS_PLUGIN_ROWS.presentmon;
  return null;
}

/** The plugin a message asks to install (the backend's `needs_plugin`). */
export function pluginToInstall(message: string): PluginRow | null {
  if (/plugin in your game is from another version/.test(message)) return FOCUS_PLUGIN_ROWS.natives;
  const asked = /needs ([^.]+)\. Install it in App settings\./.exec(message);
  return asked === null ? null : pluginNamed(asked[1]);
}
