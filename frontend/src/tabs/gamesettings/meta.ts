/**
 * Group definitions and the grouping rule for the settings editor, split out
 * of `GameSettings.tsx` so the sibling components can import them without a
 * circular dependency back into the tab file. `GameSettings.tsx` re-exports
 * `groupOf` so the existing unit test keeps importing it from there.
 */
import type { SettingRow } from '../../lib/api';

// ── Group definitions (in the order they're shown) ─

interface GroupDef {
  id: string;
  title: string;
  subtitle: string;
}

export const GROUPS: GroupDef[] = [
  { id: 'fps', title: 'Affects your FPS most', subtitle: 'start here' },
  { id: 'picture', title: 'Picture and the rest', subtitle: 'tested on this layer' },
  { id: 'hdr', title: 'HDR tuning', subtitle: 'only matters with HDR10 on' },
  {
    id: 'experimental',
    title: 'Experimental',
    subtitle: 'effect on this host not fully confirmed — change one at a time',
  },
];

/**
 * What moves the frame rate most, in the order worth trying, with what each does
 * in a few words. By the names the layers' files use; a layer has some of them.
 */
const FPS: Record<string, string> = {
  upscaler: 'Draws smaller, then sharpens it up',
  upscaler_mode: 'Performance is faster, Quality is sharper',
  frame_generation: 'Adds made-up frames in between',
  resolution: 'Fewer pixels, more FPS',
  frame_rate: 'The most frames a second the game aims for',
  draw_scale: 'How far away things appear',
  object_detail_distance: 'How far away things keep their detail',
  crowd_density: 'How many people are around',
  traffic_density: 'How many cars are around',
  texture_detail: 'Lower it if your card’s memory fills up',
  full_reflections: 'Sharper reflections, for a lot of FPS',
};
const FPS_ORDER = Object.keys(FPS);

/** What a setting does, on one line. The layer's own words are behind the info
 * button: its first sentence stands in for the settings without a line here. */
export function inShort(row: SettingRow): string {
  return FPS[row.key] ?? /^.*?[.:;](?=\s|$)/.exec(row.about)?.[0].replace(/[.:;]$/, '') ?? row.about;
}

/** What moves the FPS most first, wherever the layer lists it. The HDR settings
 * and the untested ones keep to themselves. */
export function groupOf(row: SettingRow): string {
  if (row.page === 'untested') return 'experimental';
  if (FPS_ORDER.includes(row.key)) return 'fps';
  return row.key.startsWith('hdr') ? 'hdr' : 'picture';
}

/** The rows of a group, in order. */
export function rowsOf(group: string, rows: SettingRow[]): SettingRow[] {
  const own = rows.filter(row => groupOf(row) === group);
  return group === 'fps' ? own.sort((a, b) => FPS_ORDER.indexOf(a.key) - FPS_ORDER.indexOf(b.key)) : own;
}
