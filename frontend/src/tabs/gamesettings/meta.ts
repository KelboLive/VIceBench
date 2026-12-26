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
  upscaler: 'Draws smaller, then sharpens',
  upscaler_mode: 'Performance is fastest',
  frame_generation: 'Adds frames in between',
  resolution: 'Fewer pixels, more FPS',
  frame_rate: 'The most FPS it goes for',
  ray_tracing: 'Off is much lighter on the graphics card',
  draw_scale: 'How far away things appear',
  draw_distance: 'How far away things keep their detail',
  object_detail_distance: 'How far away things keep their detail',
  crowd_density: 'How many people are around',
  traffic_density: 'How many cars are around',
  texture_detail: 'Lower it if VRAM fills up',
  full_reflections: 'Sharper reflections, for a lot of FPS',
};
const FPS_ORDER = Object.keys(FPS);

/** The same for what the layers explain at length. */
const SHORT: Record<string, string> = {
  ...FPS,
  display_mode: 'Borderless or in a window',
  hdr: 'For HDR screens, with HDR on in Windows',
  hdr_peak_brightness: 'As bright as your screen goes',
  hdr_black_level: 'Lower for deeper blacks',
  hdr_brightness: 'The whole picture, in HDR',
  hdr_paper_white: 'The HUD and menus, in HDR',
  frame_pacing: 'Evener frames, a little input delay',
  upscaler_sharpening: 'How much it sharpens',
  upscaler_sharpener: 'How it sharpens',
  ray_reconstruction: 'Cleaner reflections and shadows, RTX only',
  raw_reflections: 'Fuller reflections, with Ray Reconstruction',
  neural_rendering: 'DLSS 5 redraws the picture, and costs FPS',
  neural_rendering_scale: 'Lower is faster, with less detail',
  neural_rendering_passes: 'More looks better and costs FPS',
  neural_rendering_style: 'How far it strays from the game’s look',
  neural_rendering_strength: 'How much of it you see',
  neural_rendering_detail: 'How much fine detail it adds',
  neural_rendering_local_tone: 'How much contrast it adds',
  neural_rendering_skin_detail: 'How much detail skin gets',
  neural_rendering_auto_mask: 'Finds characters by itself',
  neural_rendering_preset: 'B is lighter and faster',
  frame_generator: 'Who makes the in-between frames',
  reflex: 'Less input delay, NVIDIA only',
  frame_warp: 'Less delay when aiming, RTX only',
  frame_warp_reach: 'How far a frame may be turned',
  texture_sharpness: 'Soft stops shimmer, Sharp keeps detail',
  anisotropic_filtering: 'Sharper roads and floors in the distance',
  depth_of_field: 'Blurs what’s out of focus',
  first_person: 'See through the character’s eyes',
  first_person_fov: 'How wide you see in first person',
  color_filter: 'Takes the yellow out',
  vignette: 'Darkens the corners',
  aim_vignette: 'Darkens the edges when aiming or fast',
  dark_edges: 'Darkens the edges of the screen',
  heat_haze: 'Shimmering air when it’s hot',
  scaling_mode: 'The game’s own render size',
  taa: 'Smooths edges',
  motion_blur: 'Blurs what moves',
  motion_blur_limit: 'How long the blur gets at most',
  motion_blur_scale: 'How strong the blur is',
  gamma: 'How light the dark parts are',
  sync_interval: 'Screen refreshes per frame',
  rain_fix: 'Turns the layer’s rain fix on or off',
  menu_key: 'Opens the layer’s own settings',
  perf_overlay: 'The layer’s own FPS display',
  panel_scale: 'How big that display is',
  panel_key: 'Shows or hides that display',
  perf_alerts: 'Warns when FPS suffers',
};

/** What a setting does, on one line. The layer's own words are behind the info
 * button: its first sentence stands in for the settings without a line here. */
export function inShort(row: SettingRow): string {
  return SHORT[row.key] ?? /^.*?[.:;](?=\s|$)/.exec(row.about)?.[0].replace(/[.:;]$/, '') ?? row.about;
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

/** Whether the layer says more about a setting than its one line. */
export function saysMore(row: SettingRow): boolean {
  const bare = (text: string) => text.trim().replace(/[.:;]$/, '');
  return row.env !== null || bare(row.about) !== bare(inShort(row));
}
