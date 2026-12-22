/**
 * Static demo data — hardware, build identity, app config, runner info,
 * adapters, scenes, scene templates, and the settings registries pulled from
 * the real vendored registries. Leaf module: only `import type` from the wire
 * types, so nothing here can cycle. Several arrays are mutated by the IPC
 * handlers (scene import/rename/delete), which is why they're exported as
 * `const` arrays rather than frozen.
 */

import type {
  AdapterRow,
  AppConfig,
  BuildIdentity,
  ChoiceRow,
  ContractCheckReport,
  CreatorSettings,
  HardwareInfo,
  LaunchOnlyRow,
  RegistrySource,
  RegistryUpdateCheck,
  Runner,
  RunnerInfo,
  SceneRow,
  SceneState,
  SettingRow,
  SettingsState,
  TemplateRow,
} from '../lib/api';

// ── Static demo data ────────────────────────────────────────────────────

export const HARDWARE: HardwareInfo = {
  cpu_name: 'AMD Ryzen 7 7800X3D 8-Core Processor',
  logical_cores: 16,
  physical_cores: 8,
  ram_total_mb: 32768,
  os: 'Windows 11 Pro',
  gpu_name: 'NVIDIA GeForce RTX 4080',
  gpu_vram_total_mb: 16384,
  tool_version: '0.2.0',
};

export const BUILD: BuildIdentity = {
  git_describe: 'v0.4.2',
  git_commit: '8f3a1c9d2e4b7a6f5c0d9e8b7a6f5c4d3e2b1a09',
  git_dirty: false,
  exe_blake3: 'a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90',
  exe_size_bytes: 15728640,
  exe_modified: '2026-12-10 18:22:41',
  label: 'v0.4.2',
};

export const CONFIG: AppConfig = {
  runner: 'vodka',
  layer_roots: { vodka: 'C:\\Games\\VODKA' },
  vicehook_plugin_dir: 'C:\\Games\\VODKA\\mods\\vicehook-plugin',
  kerosene_addon_dir: 'C:\\Games\\VODKA\\mods\\Kerosene\\addons\\io.github.vicebench.control',
  target_exe: 'game_scarlett_master.exe',
  settings_ini_override: null,
  presentmon_exe: 'C:\\Program Files\\PresentMon\\PresentMon.exe',
  presentmon_template:
    '"{exe}" --process_id {pid} --output_file "{out}" --terminate_on_proc_exit --stop_existing_session',
  hitch_floor_ms: 8,
  hitch_multiplier: 2.0,
  benchmark_duration_s: 120,
  pre_roll_s: 3,
  checkpoint_settle_s: 5,
  // Mirrors `AppConfig::default()` — the manual gate ships as the default;
  // auto-confirm is an explicit opt-in in App settings.
  auto_confirm_checkpoint: false,
  // Mirrors `AppConfig::default()` — the review-then-apply flow is the safe
  // default; additive-only auto-apply is an explicit opt-in in App settings.
  auto_apply_additive: false,
  vram_adapter_index: 0,
  // Mirrors `AppConfig::default()` — the largest-VRAM adapter is auto-picked
  // out of the box on multi-GPU machines.
  auto_detect_vram_adapter: true,
  recording_hotkey: 'Insert',
  // Mirrors `AppConfig::default()` — the HUD-toggle hotkey ships disabled
  // until the person picks a key in App settings.
  hud_hotkey: null,
  // Mirrors `AppConfig::default()` — Home/End ship on, in the same
  // low-conflict cluster "Insert" (the recording hotkey, above) sits in,
  // since freecam authoring needs some way to add/undo a stop out of the
  // box.
  cam_waypoint_hotkey: 'Home',
  undo_cam_waypoint_hotkey: 'End',
  // Mirrors `AppConfig::default()` — PageUp/PageDown/Delete round out the
  // same low-conflict freecam-authoring cluster (Insert/Home/End, above).
  cam_waypoint_leg_increase_hotkey: 'PageUp',
  cam_waypoint_leg_decrease_hotkey: 'PageDown',
  freecam_overlay_detail_hotkey: 'Delete',
  // Mirrors `DEFAULT_FREECAM_EASE` in app_config.rs.
  freecam_ease: 0.18,
  output_dir: 'C:\\Users\\Player\\Documents\\VIceBench\\benchmark-runs',
  scenes_dir: 'C:\\Users\\Player\\Documents\\VIceBench\\scenes',
  reference_scenes_dir: 'C:\\Users\\Player\\Documents\\VIceBench\\reference-scenes',
  route_pack_dir: 'C:\\Users\\Player\\Documents\\VIceBench\\route-pack',
  loop_scene_to_fill_duration: true,
  mid_recording_idle_trim_s: 0,
  // Mirrors `HudConfig::default()` in hud_config.rs — the demo overlay starts
  // with every tile shown, top-left, full opacity and scale.
  hud: {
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
  },
  // The demo starts with the onboarding banner visible (so it's reachable and
  // dismissable); `dismiss_onboarding` flips this. The real backend persists
  // the dismissal — here it only lives for the session.
  onboarding_dismissed: false,
};

export const RUNNER_INFO: RunnerInfo = {
  pick: 'vodka',
  auto: 'vodka',
  options: [
    {
      id: 'vodka',
      display_name: 'VODKA',
      blurb: 'Runs the title as its own game process; VIceBench watches that process.',
    },
    {
      id: 'larpmorebetter',
      display_name: 'larp-more-better',
      blurb:
        'Maps the title in-process into larp.exe; the general-purpose runtime with the widest settings surface.',
    },
    {
      id: 'larpcity',
      display_name: 'LARPCity',
      blurb: 'Maps the title in-process into larp.exe; VIceBench watches larp.exe.',
    },
  ],
};

/** A healthy `check_contracts` report for the demo's VODKA setup — every
 * pinned contract in place, the complete-setup state the demo represents
 * elsewhere (kerosene installed, half the companion plugins). Mirrors the
 * real report shape row-for-row (marker, launcher config, launcher exe,
 * settings.ini location). */
export const CONTRACT_CHECK: ContractCheckReport = {
  runner: 'vodka',
  root: 'C:\\Games\\VODKA',
  rows: [
    {
      check: 'Install folder marker',
      expected: 'launcher-config.json + vodka.exe or larp-launcher.exe',
      ok: true,
      detail: 'C:\\Games\\VODKA',
    },
    {
      check: 'Launcher config',
      expected: 'launcher-config.json',
      ok: true,
      detail: 'C:\\Games\\VODKA\\launcher-config.json',
    },
    {
      check: 'Launcher executable',
      expected: 'larp-launcher.exe',
      ok: true,
      detail: 'C:\\Games\\VODKA\\larp-launcher.exe',
    },
    {
      check: 'settings.ini location',
      expected: 'resolves under the install folder',
      ok: true,
      detail: 'C:\\Games\\VODKA\\data\\7952987A\\settings.ini — present',
    },
  ],
  all_ok: true,
};

export const ADAPTERS: AdapterRow[] = [
  { index: 0, name: 'NVIDIA GeForce RTX 4080', dedicated_vram_mb: 16384 },
  { index: 1, name: 'AMD Radeon(TM) Graphics', dedicated_vram_mb: 0 },
];

export const SCENES: SceneRow[] = [
  {
    name: 'Downtown Drive',
    category: 'Driving (CPU+GPU)',
    requires_mods: ['Kerosene'],
    starting_checkpoint: 'Downtown bookmark',
    duration_s: 78.4,
    event_count: 14,
    recorded_at: '2026-12-10T21:14:00-05:00',
    content_hash: '9f2c7ab1d3e54068a1c9de7f0b2a4c6d',
    creator_settings: null,
    layer: 'vodka',
    reference: false,
    waypoint_count: 0,
    cam_waypoint_count: 0,
    vehicle_needs_kerosene: false,
    scene_state: {
      x: 1234.5,
      y: -2345.6,
      z: 12.3,
      heading: 1.57,
      weather: 'CLOUDY',
      weather_frozen: true,
      clear_wanted_level: true,
      // Name-authored vehicle: the key stays null and the backend resolves the
      // name at apply time, so no 64-bit key crosses the wire here.
      vehicle_model_key: null,
      vehicle_name: 'Sports Coupe',
      weapon_hash: 2712847316,
      weapon_name: null,
      invincible: true,
    },
  },
  {
    name: 'Port District — Night Cruise',
    category: 'Driving (GPU-heavy)',
    requires_mods: ['Kerosene'],
    starting_checkpoint: 'Port district docks',
    duration_s: 91.2,
    event_count: 21,
    recorded_at: '2026-12-08',
    content_hash: '4d8e2f6a0b1c9375e6f7a8b9c0d1e2f3',
    creator_settings: null,
    layer: 'vodka',
    reference: false,
    waypoint_count: 42,
    cam_waypoint_count: 0,
    vehicle_needs_kerosene: false,
    scene_state: null,
  },
  {
    name: 'Mayhem — Riot Downtown',
    category: 'Mayhem (CPU-heavy, riot+explosives)',
    requires_mods: ['Kerosene'],
    starting_checkpoint: 'Urban core bookmark',
    duration_s: 65.8,
    event_count: 9,
    recorded_at: '2026-12-02T09:41:00-05:00',
    content_hash: '7a1b2c3d4e5f608192a3b4c5d6e7f809',
    creator_settings: null,
    layer: 'vodka',
    reference: false,
    waypoint_count: 0,
    cam_waypoint_count: 0,
    vehicle_needs_kerosene: false,
    scene_state: {
      x: -812.4,
      y: 3456.7,
      z: 8.9,
      heading: 4.71,
      weather: 'EXTRA_SKY',
      weather_frozen: true,
      clear_wanted_level: false,
      vehicle_model_key: null,
      vehicle_name: null,
      weapon_hash: 1953578930,
      weapon_name: null,
      invincible: true,
    },
  },
  {
    name: 'Crowded City Walkthrough',
    category: 'Crowd (GPU-heavy)',
    requires_mods: [],
    starting_checkpoint: 'Market street bookmark',
    duration_s: 84.6,
    event_count: 17,
    recorded_at: null,
    content_hash: '2c4e6a801b3d5f7092a4c6e8b0d1f3a5',
    creator_settings: null,
    layer: 'vodka',
    reference: false,
    waypoint_count: 0,
    cam_waypoint_count: 0,
    vehicle_needs_kerosene: false,
    scene_state: null,
  },
];

/** Verbatim from `scene_templates::SCENE_TEMPLATES`. */
export const TEMPLATES: TemplateRow[] = [
  {
    name: 'Fast Highway Driving',
    category: 'Driving (CPU+GPU)',
    requires: ['Kerosene'],
    targets: 'Vehicle physics, traffic AI, world streaming, and motion/lighting at speed.',
    checklist: [
      'Teleport to your highway bookmark (a long, varied loop — bridges/tunnels/elevation help).',
      'Set a fixed weather + time-of-day preset.',
      'Spawn a fast vehicle; consider indestructible so a crash doesn\'t end the run early.',
      'Leave normal traffic density alone — it\'s part of what this scene measures.',
      'Drive a continuous 60–90s loop, favoring routes with real traffic rather than empty straightaways.',
    ],
  },
  {
    name: 'Mayhem',
    category: 'Mayhem (CPU-heavy, riot+explosives)',
    requires: ['Kerosene'],
    targets: 'Simultaneous combat AI, physics (explosions/ragdolls), and particle/lighting load.',
    checklist: [
      'Teleport to a dense urban bookmark.',
      'Set a fixed weather + time-of-day preset.',
      "Trigger Kerosene's riot mode (Mass world).",
      'Equip explosive or incendiary rounds from the Weapons menu.',
      '60–90s of continuous chaos — fire into the rioting crowd, ideally catching a vehicle or two in it.',
    ],
  },
  {
    name: 'Crowded City Walkthrough',
    category: 'Crowd (GPU-heavy)',
    requires: [],
    targets: 'Pedestrian/crowd AI and animation, and dense character rendering — isolated from driving/combat.',
    checklist: [
      'Teleport to the busiest pedestrian bookmark (a market/downtown core, not a street).',
      'Set a fixed weather + time-of-day preset — midday is usually busiest.',
      "Don't freeze/clear NPCs — crowd density is exactly what's under test.",
      'On foot, not in a vehicle, so the camera stays in the dense area rather than driving past it.',
      'Walk a weaving 60–90s route that keeps many pedestrians on screen.',
    ],
  },
];

// ── Scene helpers ───────────────────────────────────────────────────────

/**
 * A deterministic stand-in for a scene file's content hash. The real backend
 * hashes the scene's timed events with blake3 (64 hex chars); this mixes four
 * 32-bit FNV-style lanes over the name and emits the same 64-char shape, so the
 * History detail panel / watch card show a hash the right length instead of a
 * truncated stub. Deterministic per name (same input → same hash), which is all
 * the demo's `scene_macro_hash` equality checks need.
 */
export function demoContentHash(name: string): string {
  const lanes = [0x811c9dc5, 0x1000193, 0x9e3779b9, 0x85ebca6b];
  for (let i = 0; i < name.length; i++) {
    const c = name.charCodeAt(i);
    lanes[0] = Math.imul(lanes[0] ^ c, 0x01000193) >>> 0;
    lanes[1] = Math.imul(lanes[1] + c, 0x85ebca6b) >>> 0;
    lanes[2] = Math.imul(lanes[2] ^ (c + i), 0x9e3779b9) >>> 0;
    lanes[3] = Math.imul(lanes[3] + (c ^ i), 0x9e3779b1) >>> 0;
  }
  return lanes.map((h) => h.toString(16).padStart(8, '0')).join('');
}

/**
 * A deterministic stand-in for a scene's `scene_fingerprint` — the real one is
 * blake3 over the content hash + start state + starting checkpoint + waypoints
 * (`Macro::scene_fingerprint` in src-tauri/src/input_macro/scene.rs). The demo
 * runs the same lane mixer as `demoContentHash` over the scene's full identity,
 * so two scenes with identical input AND start state fingerprint identically,
 * and a different start state (or route shape) fingerprints differently — what
 * the demo's identity-rule checks (A/B eligibility, watch replacement, drift
 * comparison) need. Deterministic per scene, which is all the demo needs.
 */
export function demoSceneFingerprint(scene: SceneRow): string {
  return demoContentHash(
    [
      scene.content_hash,
      scene.starting_checkpoint,
      scene.scene_state === null ? 'no-start-state' : JSON.stringify(scene.scene_state),
      `waypoints:${scene.waypoint_count}`,
    ].join('|'),
  );
}

/**
 * The file-name form of a scene name — mirrors the backend's
 * `sanitize_filename` (src-tauri/src/input_macro/scene.rs): anything that
 * isn't alphanumeric, `-` or `_` becomes `_`. Used by the demo's save collision
 * guard so "Beach Patrol" and "Beach_Patrol" collide the way they do on disk.
 */
export function sanitizeFilename(name: string): string {
  return name.replace(/[^A-Za-z0-9_-]/g, '_');
}

/** The zeroed `SceneState` the backend's `get_or_insert_with(Default)` yields. */
export function defaultSceneState(): SceneState {
  return {
    x: 0,
    y: 0,
    z: 0,
    heading: 0,
    weather: '',
    weather_frozen: false,
    clear_wanted_level: false,
    vehicle_model_key: null,
    vehicle_name: null,
    weapon_hash: null,
    weapon_name: null,
    invincible: false,
  };
}

// ── Settings — pulled from the real vendored registries ─────────────────

const SWITCH_CHOICES: ChoiceRow[] = [
  { text: 'off', value: 0 },
  { text: 'on', value: 1 },
];
const QUALITY_CHOICES: ChoiceRow[] = [
  { text: 'low', value: 0 },
  { text: 'medium', value: 1 },
  { text: 'high', value: 2 },
  { text: 'ultra', value: 3 },
];
const DRAW_SCALE_CHOICES: ChoiceRow[] = [
  { text: '20%', value: 0.2 }, { text: '30%', value: 0.3 }, { text: '40%', value: 0.4 },
  { text: '50%', value: 0.5 }, { text: '60%', value: 0.6 }, { text: '70%', value: 0.7 },
  { text: '80%', value: 0.8 }, { text: '90%', value: 0.9 }, { text: '100%', value: 1.0 },
  { text: '125%', value: 1.25 }, { text: '150%', value: 1.5 },
];
const DENSITY_CHOICES: ChoiceRow[] = [
  { text: '0%', value: 0 }, { text: '10%', value: 0.1 }, { text: '25%', value: 0.25 },
  { text: '40%', value: 0.4 }, { text: '50%', value: 0.5 }, { text: '65%', value: 0.65 },
  { text: '75%', value: 0.75 }, { text: '85%', value: 0.85 }, { text: '100%', value: 1.0 },
  { text: '125%', value: 1.25 }, { text: '150%', value: 1.5 },
];
const PANEL_SCALE_CHOICES: ChoiceRow[] = [
  { text: '75%', value: 0.75 }, { text: '100%', value: 1.0 }, { text: '125%', value: 1.25 },
  { text: '150%', value: 1.5 }, { text: '200%', value: 2.0 },
];
const HDR_PEAK_CHOICES: ChoiceRow[] = [
  400, 500, 600, 700, 800, 900, 1000, 1100, 1200, 1300, 1400, 1500, 1600, 1700, 1800, 1900,
  2000, 2500, 3000, 4000,
].map((n) => ({ text: String(n), value: n }));
const HDR_LEVEL_CHOICES: ChoiceRow[] = Array.from({ length: 21 }, (_, i) => {
  const n = i * 5;
  return { text: String(n), value: n };
});
const HDR_PAPER_WHITE_CHOICES: ChoiceRow[] = [
  80, 100, 120, 150, 180, 203, 250, 300, 400, 500,
].map((n) => ({ text: String(n), value: n }));
const GAMMA_CHOICES: ChoiceRow[] = Array.from({ length: 31 }, (_, i) => ({
  text: String(i),
  value: i,
}));
const SHARPENING_CHOICES: ChoiceRow[] = [
  { text: 'off', value: 0 },
  ...Array.from({ length: 10 }, (_, i) => {
    const n = (i + 1) / 10;
    return { text: String(n), value: n };
  }),
];

export const SETTINGS_REGISTRY: SettingRow[] = [
  {
    key: 'display_mode',
    label: 'Window mode',
    about: 'Borderless: fills the whole monitor with Direct Flip and instant Alt+Tab (default). Windowed: standard movable window with a frame. Alt+Enter toggles while playing.',
    page: 'picture',
    choices: [
      { text: 'borderless', value: 1 },
      { text: 'windowed', value: 0 },
    ],
    when: { kind: 'now', reason: null },
    env: 'LARP_DISPLAY_MODE',
  },
  {
    key: 'hdr',
    label: 'HDR10',
    about: 'HDR10 output (BT.2020 PQ). Requires Windows HDR turned on for your display; falls back cleanly to SDR otherwise.',
    page: 'picture',
    choices: [
      { text: 'off', value: 0 },
      { text: 'on', value: 1 },
    ],
    when: { kind: 'start', reason: 'the title queries HDR capability once at startup' },
    env: 'LARP_HDR',
  },
  {
    key: 'hdr_peak_brightness',
    label: 'HDR peak brightness',
    about: "Brightest highlights in HDR, in nits. Set it to your display's peak brightness. the game's default is 1000.",
    page: 'picture',
    choices: HDR_PEAK_CHOICES,
    when: { kind: 'now', reason: null },
    env: null,
  },
  {
    key: 'hdr_brightness',
    label: 'HDR brightness',
    about: "Overall brightness of the picture in HDR. Highlights stay under the peak brightness. the game's default is 50.",
    page: 'picture',
    choices: HDR_LEVEL_CHOICES,
    when: { kind: 'now', reason: null },
    env: null,
  },
  {
    key: 'hdr_paper_white',
    label: 'HDR HUD brightness',
    about: "Brightness of the HUD, the game's menus and the F9 and F10 overlays in HDR, in nits. The default is 150.",
    page: 'picture',
    choices: HDR_PAPER_WHITE_CHOICES,
    when: { kind: 'now', reason: null },
    env: 'LARP_HDR_PAPER_WHITE',
  },
  {
    key: 'frame_rate',
    label: 'Frame-rate cap',
    about: 'Frames a second the title aims for: the frame interval it asks for and the least step of its game clock.',
    page: 'picture',
    choices: [
      { text: '20', value: 20 }, { text: '30', value: 30 },
      { text: '40', value: 40 }, { text: '60', value: 60 },
    ],
    when: { kind: 'now', reason: null },
    env: 'LARP_FRAME_RATE',
  },
  {
    key: 'upscaler',
    label: 'Upscaler',
    about: "Game Default (TAAU) uses the game's upscaler. At 1920x1080 it renders at 1280x720. Select DLSS, FSR or XeSS to change the render scale.",
    page: 'picture',
    choices: [
      { text: 'off', value: 0 }, { text: 'dlss', value: 1 },
      { text: 'fsr', value: 2 }, { text: 'xess', value: 3 },
    ],
    when: { kind: 'reset', reason: null },
    env: 'LARP_UPSCALER',
  },
  {
    key: 'upscaler_mode',
    label: 'Upscaler mode',
    about: 'Series S defaults to Quality (1280x720 at 1920x1080), Series X to Performance. Native DLAA on Series S is experimental up to 2560x1440.',
    page: 'picture',
    choices: [
      { text: 'native', value: 1 },
      { text: 'ultra quality', value: 0.77 },
      { text: 'quality', value: 2 / 3 },
      { text: 'balanced', value: 0.58 },
      { text: 'performance', value: 0.5 },
      { text: 'ultra performance', value: 1 / 3 },
    ],
    when: { kind: 'reset', reason: null },
    env: 'LARP_UPSCALER_SCALE',
  },
  {
    key: 'upscaler_sharpening',
    label: 'Upscaler sharpening',
    about: "Sharpening strength for the upscaled picture (off to 1.0): runs AMD RCAS or CAS under DLSS, FSR's own RCAS under FSR, none with the title's own upscaler.",
    page: 'picture',
    choices: SHARPENING_CHOICES,
    when: { kind: 'now', reason: null },
    env: 'LARP_SHARPENING',
  },
  {
    key: 'upscaler_sharpener',
    label: 'DLSS sharpener',
    about: 'Sharpening filter used with DLSS: AMD RCAS (anti-ringing + denoise, default) or AMD CAS (contrast-adaptive micro-contrast). Switches live.',
    page: 'picture',
    choices: [
      { text: 'rcas', value: 0 },
      { text: 'cas', value: 1 },
    ],
    when: { kind: 'now', reason: null },
    env: 'LARP_SHARPENER',
  },
  {
    key: 'reflex',
    label: 'NVIDIA Reflex',
    about: "The driver starts each frame's game tick as late as the card can take the frame, so what the pad does shows sooner. Boost also holds the card at its highest clock. NVIDIA cards.",
    page: 'picture',
    choices: [
      { text: 'off', value: 0 }, { text: 'on', value: 1 }, { text: 'boost', value: 2 },
    ],
    when: { kind: 'now', reason: null },
    env: 'LARP_REFLEX',
  },
  {
    key: 'frame_generation',
    label: 'Frame generation',
    about: "Pictures generated between the title's frames: one, two or three to each (2x to 4x; FSR is 2x; XeSS is 2x on NVIDIA/AMD and up to 4x on Intel Arc). Needs DLSS, FSR or XeSS upscaling.",
    page: 'picture',
    choices: [
      { text: 'off', value: 0 }, { text: '2x', value: 1 },
      { text: '3x', value: 2 }, { text: '4x', value: 3 },
    ],
    when: { kind: 'now', reason: null },
    env: 'LARP_FRAME_GENERATION',
  },
  {
    key: 'texture_detail',
    label: 'Texture detail',
    about: "Streamed textures one or two levels coarser than the title asks for, at every distance: each level down takes about three quarters off the nearest textures' memory on the card. For a card whose memory fills (the VRAM row of the panel, F9).",
    page: 'picture',
    choices: [
      { text: 'full', value: 0 },
      { text: '1 level down', value: 1 },
      { text: '2 levels down', value: 2 },
    ],
    when: { kind: 'now', reason: null },
    env: 'LARP_TEXTURE_DETAIL',
  },
  {
    key: 'draw_scale',
    label: 'Draw distance scale',
    about: 'Scales object and grass detail distances and raises small-object culling below 100% to cut CPU draw calls live.',
    page: 'picture',
    choices: DRAW_SCALE_CHOICES,
    when: { kind: 'now', reason: null },
    env: 'LARP_DRAW_SCALE',
  },
  {
    key: 'crowd_density',
    label: 'Crowd density',
    about: 'Scales ambient pedestrian and scenario spawn density live (0% to 150%) to cut CPU AI and draw load (1.0.2.1).',
    page: 'picture',
    choices: DENSITY_CHOICES,
    when: { kind: 'now', reason: null },
    env: 'LARP_CROWD_DENSITY',
  },
  {
    key: 'traffic_density',
    label: 'Traffic density',
    about: 'Scales road and parked vehicle spawn density live (0% to 150%) to cut CPU simulation and draw load (1.0.2.1).',
    page: 'picture',
    choices: DENSITY_CHOICES,
    when: { kind: 'now', reason: null },
    env: 'LARP_TRAFFIC_DENSITY',
  },
  {
    key: 'taa',
    label: 'Temporal anti-aliasing',
    about: "The title's temporal anti-aliasing: 0 turns it off, above 0 on (1 is the title's default).",
    page: 'picture',
    choices: [
      { text: '0', value: 0 }, { text: '1', value: 1 }, { text: '2', value: 2 },
    ],
    when: { kind: 'reset', reason: null },
    env: null,
  },
  {
    key: 'motion_blur',
    label: 'Motion blur',
    about: "The title's motion blur.",
    page: 'picture',
    choices: SWITCH_CHOICES,
    when: { kind: 'reset', reason: null },
    env: null,
  },
  {
    key: 'gamma',
    label: 'Gamma',
    about: "The picture's gamma, 2.4 at the title's default of 15 (gamma x 0.0533 + 1.6).",
    page: 'picture',
    choices: GAMMA_CHOICES,
    when: { kind: 'now', reason: null },
    env: null,
  },
  {
    key: 'sync_interval',
    label: 'Sync interval',
    about: 'Display refreshes a frame; it sets the frame rate only while the frame-rate cap is 0.',
    page: 'picture',
    choices: [
      { text: '1', value: 1 }, { text: '2', value: 2 },
      { text: '3', value: 3 }, { text: '4', value: 4 },
    ],
    when: { kind: 'reset', reason: null },
    env: null,
  },
  {
    key: 'panel_scale',
    label: 'Performance overlay size',
    about: 'Resize the F9 performance overlay and its text. Large sizes shrink to fit the screen.',
    page: 'picture',
    choices: PANEL_SCALE_CHOICES,
    when: { kind: 'now', reason: null },
    env: 'LARP_PANEL_SCALE',
  },
  {
    key: 'perf_alerts',
    label: 'Perf Alerts',
    about: 'Auto warns only when VRAM, memory or shader compiling hurts FPS (F11 hides it). Always shows what limits FPS at the top. Off: none.',
    page: 'picture',
    choices: [
      { text: 'auto', value: 1 }, { text: 'always', value: 2 }, { text: 'off', value: 0 },
    ],
    when: { kind: 'now', reason: null },
    env: null,
  },
  {
    key: 'directional_shadow_quality',
    label: 'Sun shadow quality',
    about: "Quality of the sun's shadows.",
    page: 'untested',
    choices: QUALITY_CHOICES,
    when: { kind: 'reset', reason: null },
    env: null,
  },
  {
    key: 'reflection_quality',
    label: 'Reflection quality',
    about: 'Quality of reflections.',
    page: 'untested',
    choices: QUALITY_CHOICES,
    when: { kind: 'start', reason: 'a crash was reported after changing reflections during play' },
    env: null,
  },
  {
    key: 'water_quality',
    label: 'Water quality',
    about: 'Quality of water.',
    page: 'untested',
    choices: QUALITY_CHOICES,
    when: { kind: 'reset', reason: null },
    env: null,
  },
];

/** VODKA's only launch-only setting — Resolution, passed via `LARP_RESOLUTION`. */
const LAUNCH_ONLY: LaunchOnlyRow[] = [
  {
    label: 'Resolution',
    about: 'Output size the title renders at: its window, its back buffers and the targets sized from the output (the render size is a part of it).',
    env: 'LARP_RESOLUTION',
  },
];

// The settings.ini values the demo starts from. Extracted so `pending` can be
// seeded as a clone of it below.
const SETTINGS_VALUES: Record<string, string> = {
  display_mode: 'borderless',
  hdr: 'on',
  hdr_peak_brightness: '1000',
  hdr_brightness: '50',
  frame_rate: '60',
  upscaler: 'dlss',
  upscaler_mode: 'quality',
  upscaler_sharpening: '0.3',
  upscaler_sharpener: 'rcas',
  frame_generation: '2x',
  frame_generator: 'dlss',
  reflex: 'on',
  texture_detail: 'full',
  draw_scale: '100%',
  crowd_density: '100%',
  traffic_density: '100%',
  taa: '1',
  motion_blur: 'on',
  gamma: '15',
  sync_interval: '1',
  panel_scale: '100%',
  perf_alerts: 'auto',
};

export const SETTINGS_STATE: SettingsState = {
  path: 'C:\\Games\\VODKA\\data\\7952987A\\settings.ini',
  values: { ...SETTINGS_VALUES },
  // Seed pending as a clone of values, mirroring the backend (app.rs seeds
  // `settings_pending` as a clone of `settings_values`): a fresh `{}` pending
  // would make GameSettings' whole-map dirty check read all 20 keys as
  // unsaved changes — a spurious "unsaved changes" state + restart banner on
  // load, and a Reset that looks like a no-op.
  pending: { ...SETTINGS_VALUES },
  registry: SETTINGS_REGISTRY,
  launch_only: LAUNCH_ONLY,
  // The demo has a single built-in-style registry, so the typed editor is the
  // one shown — same as a built-in layer.
  has_registry: true,
};

/**
 * Synthesizes the `CreatorSettings` picture `save_scene` bakes into a saved
 * scene, mirroring the backend's unconditional best-effort capture at save
 * time (`commands/scenes.rs`): whichever runner is in effect when the scene
 * is saved gets its current settings.ini values captured into the scene,
 * independent of whether a registry override is active. `runner` and
 * `registry` are supplied by the caller (`demo/ipc.ts`'s `save_scene`
 * handler) rather than read from mutable demo state here, so this leaf
 * module stays free of the state/ipc import cycle.
 */
export function demoCreatorSettings(
  runner: Runner,
  registry: RegistrySource,
  capturedAt: string,
): CreatorSettings {
  return {
    runner,
    values: { ...SETTINGS_STATE.values },
    registry,
    captured_at: capturedAt,
  };
}

// ── Runtime registry updates (demo mirror of registry_update.rs) ─────────
//
// The demo has no network, so the check returns a canned diff against the
// demo registry: one added setting, one changed setting (frame_rate gains a
// 120 Hz cap — the real VODKA drift), and one removed setting. Apply flips
// `registry_override` so the status card shows the override active.

/** The demo's fake upstream source URL (mirrors the real fetch's shape). */
const DEMO_SOURCE_URL = 'https://raw.githubusercontent.com/skuza-oss/vodka/main/crates/larp-game/src/settings.rs';

/** The demo's fake fetch time — deterministic so tests can pin it. */
const DEMO_FETCHED_AT = '2026-12-19T12:00:00+00:00';

/** A demo "upstream" row: the demo registry row with a changed about text. */
function demoUpstreamRow(key: string, about: string, choices?: ChoiceRow[]): RegistryUpdateCheck['diff']['changed'][number]['after'] {
  const row = SETTINGS_REGISTRY.find((s) => s.key === key);
  if (!row) throw new Error(`demo: unknown settings key "${key}"`);
  return {
    key: row.key,
    label: row.label,
    about,
    page: row.page,
    choices: choices ?? row.choices,
    when: row.when,
    env: row.env,
  };
}

/** The canned check result the demo's `check_registry_update` returns. */
export function demoRegistryCheck(): RegistryUpdateCheck {
  const frameRate = SETTINGS_REGISTRY.find((s) => s.key === 'frame_rate');
  if (!frameRate) throw new Error('demo: frame_rate is missing from the demo registry');
  return {
    source_url: DEMO_SOURCE_URL,
    fetched_at: DEMO_FETCHED_AT,
    setting_count: SETTINGS_REGISTRY.length + 1,
    diff: {
      added: [
        {
          key: 'ray_tracing',
          label: 'Ray tracing',
          about: 'Hardware ray tracing for reflections and shadows (demo addition).',
          page: 'picture',
          choices: [
            { text: 'off', value: 0 },
            { text: 'on', value: 1 },
          ],
          when: { kind: 'start', reason: 'the title queries ray-tracing capability once at startup' },
          env: 'LARP_RAY_TRACING',
        },
      ],
      removed: [
        {
          key: 'taa',
          label: 'Temporal anti-aliasing',
          about: "The title's temporal anti-aliasing: 0 turns it off, above 0 on (1 is the title's default).",
          page: 'picture',
          choices: [
            { text: '0', value: 0 },
            { text: '1', value: 1 },
            { text: '2', value: 2 },
          ],
          when: { kind: 'reset', reason: null },
          env: null,
        },
      ],
      changed: [
        {
          key: 'frame_rate',
          before: {
            key: frameRate.key,
            label: frameRate.label,
            about: frameRate.about,
            page: frameRate.page,
            choices: frameRate.choices,
            when: frameRate.when,
            env: frameRate.env,
          },
          after: demoUpstreamRow('frame_rate', frameRate.about, [
            ...frameRate.choices,
            { text: '120', value: 120 },
          ]),
          fields: ['choices'],
        },
      ],
      renamed_added: [],
      renamed_removed: [],
      // The canned demo diff always carries an addition/removal/change, so
      // it never reads as empty — mirrors `RegistryDiff::is_empty()`.
      is_empty: false,
    },
  };
}

/** The demo's applied-override marker (what `apply_registry_update` sets). */
export interface DemoRegistryOverride {
  sourceUrl: string;
  fetchedAt: string;
}

/** The demo's pending-check marker (what `check_registry_update` sets). */
export interface DemoPendingCheck {
  check: RegistryUpdateCheck;
}