/**
 * DEMO MODE — a self-contained fake backend for README screenshots and UI
 * torture-testing, with no real game, no Tauri runtime, and no network.
 *
 * Enable it with `?demo=1` in the URL (the gate lives in `main.tsx`):
 * `installDemo()` replaces `window.__TAURI_INTERNALS__` with a mock that
 * answers every command from coherent synthetic data, and pumps a
 * `telemetry` event every 150 ms so the frame graph animates on its own.
 *
 * Everything is generated from a seeded RNG, so the data is reproducible
 * across reloads — the same screenshot is always reproducible.
 *
 * The live simulation: a benchmark run starts 60 s in (so the graph is
 * already full on load), advances in real time, completes at 120 s (its
 * record lands in History and `finished_run_id` fires once), idles 4 s,
 * then starts the next scene — cycling through all four scenes forever.
 *
 * From the devtools console:
 *   window.__DEMO_EMIT__(telemetryPayload)  // push a custom batch to the UI
 *
 * Nothing in this file is imported at runtime by the production build:
 * `main.tsx` only dynamic-imports it behind the `?demo=1` check, and every
 * wire type here is a `import type` (erased at compile time).
 */

import type {
  AdapterRow,
  AppConfig,
  AppState,
  BuildIdentity,
  ChoiceRow,
  HardwareInfo,
  Hitch,
  LaunchOnlyRow,
  RecordingStatus,
  RunDetail,
  RunRecord,
  RunStatus,
  Runner,
  RunnerInfo,
  SceneRow,
  SettingRow,
  SettingsState,
  Snapshot,
  Stats,
  SuiteStatus,
  Telemetry,
  TemplateRow,
} from './lib/api';

// ── Simulation constants ────────────────────────────────────────────────

/** Sampling rate — the backend's metrics pump runs at 10 Hz. */
const SAMPLE_MS = 100;
/** Telemetry batch period (the real pump emits every 100 ms). */
const BATCH_MS = 150;
/** `RUN_TAIL_LEN` — how many samples a run tail carries. */
const TAIL_LEN = 600;
/** The demo run starts this far in, so the graph is full on load. */
const PRESEEDED_ELAPSED_S = 60;
/** Pause between the end of one run and the start of the next. */
const IDLE_GAP_MS = 4000;

// ── Small helpers ───────────────────────────────────────────────────────

/** Deterministic PRNG (mulberry32) — same seed, same data, every reload. */
function mulberry32(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function clamp(v: number, lo: number, hi: number): number {
  return Math.min(hi, Math.max(lo, v));
}

function round1(v: number): number {
  return Math.round(v * 10) / 10;
}

function round2(v: number): number {
  return Math.round(v * 100) / 100;
}

/** `run_record::make_run_id` — `2026-12-16_193045_night-market-circuit`. */
function makeRunId(sceneName: string, at: Date): string {
  const pad = (v: number) => String(v).padStart(2, '0');
  const stamp =
    `${at.getFullYear()}-${pad(at.getMonth() + 1)}-${pad(at.getDate())}` +
    `_${pad(at.getHours())}${pad(at.getMinutes())}${pad(at.getSeconds())}`;
  const slug = sceneName
    .toLowerCase()
    .split('')
    .map((c) => (/[a-z0-9]/.test(c) ? c : '-'))
    .join('')
    .replace(/^-+|-+$/g, '');
  return slug ? `${stamp}_${slug}` : stamp;
}

/** `chrono::Local::now().to_rfc3339()` — local time with its UTC offset. */
function toLocalRfc3339(at: Date): string {
  const pad = (v: number) => String(v).padStart(2, '0');
  const offsetMin = -at.getTimezoneOffset();
  const sign = offsetMin >= 0 ? '+' : '-';
  const abs = Math.abs(offsetMin);
  const offset = `${sign}${pad(Math.floor(abs / 60))}:${pad(abs % 60)}`;
  return (
    `${at.getFullYear()}-${pad(at.getMonth() + 1)}-${pad(at.getDate())}` +
    `T${pad(at.getHours())}:${pad(at.getMinutes())}:${pad(at.getSeconds())}${offset}`
  );
}

// ── Sample generation ───────────────────────────────────────────────────

interface SeriesSpec {
  /** Seed for the series' RNG. */
  seed: number;
  /** Center of the frame-time distribution, in ms (~10.5 ≈ 95 fps). */
  frameMsCenter: number;
  /** Per-sample chance of a 20–60 ms spike. */
  spikeChance: number;
  /** How many samples to generate (120 s at 10 Hz = 1200). */
  count: number;
}

interface Series {
  samples: Snapshot[];
  hitches: Hitch[];
}

/**
 * One coherent frame-time series: mostly 8–13 ms with a slow wander,
 * occasional 20–60 ms spikes, and CPU/RAM/VRAM drifting in their ranges.
 * Hitches are detected the way the backend does — a frame more than twice
 * the rolling baseline (and over the 8 ms floor) — so the numbers agree.
 */
function generateSeries(spec: SeriesSpec): Series {
  const rng = mulberry32(spec.seed);
  const samples: Snapshot[] = [];
  const hitches: Hitch[] = [];
  let t = 0;
  let framePhase = rng() * 6.283;
  let cpuPhase = rng() * 6.283;
  let ramPhase = rng() * 6.283;
  let vramPhase = rng() * 6.283;
  let spikeCooldown = 0;
  const recent: number[] = [];

  for (let i = 0; i < spec.count; i++) {
    const wander = Math.sin(framePhase) * 1.1 + Math.sin(framePhase * 2.7) * 0.45;
    framePhase += 0.011;
    let frameMs = spec.frameMsCenter + wander + (rng() - 0.5) * 1.6;
    if (spikeCooldown > 0) {
      spikeCooldown -= 1;
    } else if (rng() < spec.spikeChance) {
      frameMs = 20 + rng() * 40;
      spikeCooldown = 2;
    }
    frameMs = clamp(frameMs, 8, 60);

    recent.push(frameMs);
    if (recent.length > 30) recent.shift();
    let baseline = 0;
    for (const v of recent) baseline += v;
    baseline /= recent.length;
    if (frameMs > Math.max(8, baseline * 2)) {
      hitches.push({ t_ms: t, frame_ms: round2(frameMs), over_baseline_ms: round2(frameMs - baseline) });
    }

    cpuPhase += 0.006;
    ramPhase += 0.0025;
    vramPhase += 0.0035;
    samples.push({
      t_ms: t,
      fps: round1(1000 / frameMs),
      frame_ms: round2(frameMs),
      cpu_process_percent: round1(clamp(46 + Math.sin(cpuPhase) * 9 + (rng() - 0.5) * 7, 35, 60)),
      cpu_system_percent: round1(clamp(29 + Math.sin(cpuPhase * 1.31 + 2.1) * 7 + (rng() - 0.5) * 5, 20, 40)),
      ram_process_mb: Math.round(clamp(7400 + Math.sin(ramPhase) * 1100 + (rng() - 0.5) * 220, 6000, 9000)),
      ram_system_used_mb: Math.round(clamp(15800 + Math.sin(ramPhase * 0.71 + 1.3) * 3200 + (rng() - 0.5) * 380, 12000, 20000)),
      vram_used_mb: Math.round(clamp(7300 + Math.sin(vramPhase) * 1050 + (rng() - 0.5) * 160, 6000, 9000)),
    });
    t += SAMPLE_MS;
  }
  return { samples, hitches };
}

// ── Stats — mirrors `run_record::Stats::compute` ────────────────────────

function percentile(sorted: number[], fraction: number): number {
  return sorted[Math.round((sorted.length - 1) * fraction)];
}

/** The slowest `fraction` of frames, averaged — the "1% low" a player feels. */
function percentileLow(sorted: number[], fraction: number): number {
  const count = Math.max(1, Math.ceil(sorted.length * fraction));
  let sum = 0;
  for (let i = 0; i < count; i++) sum += sorted[i];
  return sum / count;
}

function computeStats(samples: Snapshot[], hitches: Hitch[]): Stats {
  const n = samples.length;
  if (n === 0) {
    return {
      sample_count: 0, duration_s: 0, avg_fps: 0, min_fps: 0, max_fps: 0,
      low_1pct_fps: 0, low_0_1pct_fps: 0, frame_ms_p50: 0, frame_ms_p95: 0, frame_ms_p99: 0,
      avg_cpu_process_percent: 0, peak_cpu_process_percent: 0, avg_cpu_system_percent: 0,
      avg_vram_mb: 0, peak_vram_mb: 0, avg_ram_process_mb: 0, peak_ram_process_mb: 0,
      hitch_count: 0, hitch_total_extra_ms: 0, worst_hitch_ms: 0,
    };
  }
  const fpsSorted = samples.map((s) => s.fps).sort((a, b) => a - b);
  const frameSorted = samples.map((s) => s.frame_ms).sort((a, b) => a - b);
  const mean = (f: (s: Snapshot) => number) => samples.reduce((a, s) => a + f(s), 0) / n;
  const max = (f: (s: Snapshot) => number) => samples.reduce((a, s) => Math.max(a, f(s)), -Infinity);
  return {
    sample_count: n,
    duration_s: round2((samples[n - 1].t_ms - samples[0].t_ms) / 1000),
    avg_fps: round1(mean((s) => s.fps)),
    min_fps: round1(fpsSorted[0]),
    max_fps: round1(fpsSorted[n - 1]),
    low_1pct_fps: round1(percentileLow(fpsSorted, 0.01)),
    low_0_1pct_fps: round1(percentileLow(fpsSorted, 0.001)),
    frame_ms_p50: round2(percentile(frameSorted, 0.5)),
    frame_ms_p95: round2(percentile(frameSorted, 0.95)),
    frame_ms_p99: round2(percentile(frameSorted, 0.99)),
    avg_cpu_process_percent: round1(mean((s) => s.cpu_process_percent)),
    peak_cpu_process_percent: round1(max((s) => s.cpu_process_percent)),
    avg_cpu_system_percent: round1(mean((s) => s.cpu_system_percent)),
    avg_vram_mb: round1(mean((s) => s.vram_used_mb)),
    peak_vram_mb: round1(max((s) => s.vram_used_mb)),
    avg_ram_process_mb: round1(mean((s) => s.ram_process_mb)),
    peak_ram_process_mb: round1(max((s) => s.ram_process_mb)),
    hitch_count: hitches.length,
    hitch_total_extra_ms: round1(hitches.reduce((a, h) => a + h.over_baseline_ms, 0)),
    worst_hitch_ms: round1(hitches.reduce((a, h) => Math.max(a, h.frame_ms), 0)),
  };
}

// ── Static demo data ────────────────────────────────────────────────────

const HARDWARE: HardwareInfo = {
  cpu_name: 'AMD Ryzen 7 7800X3D 8-Core Processor',
  logical_cores: 16,
  physical_cores: 8,
  ram_total_mb: 32768,
  os: 'Windows 11 Pro',
  gpu_name: 'NVIDIA GeForce RTX 4080',
  gpu_vram_total_mb: 16384,
  tool_version: '0.2.0',
};

const BUILD: BuildIdentity = {
  git_describe: 'v0.4.2',
  git_commit: '8f3a1c9d2e4b7a6f5c0d9e8b7a6f5c4d3e2b1a09',
  git_dirty: false,
  exe_blake3: 'a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90',
  exe_size_bytes: 15728640,
  exe_modified: '2026-12-10 18:22:41',
  label: 'v0.4.2',
};

const CONFIG: AppConfig = {
  runner: 'vodka',
  vodka_root: 'C:\\Games\\VODKA',
  larp_more_better_root: null,
  larp_root: null,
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
  vram_adapter_index: 0,
  recording_hotkey: 'F10',
  output_dir: 'C:\\Users\\Player\\Documents\\ViceBench\\benchmark-runs',
  scenes_dir: 'C:\\Users\\Player\\Documents\\ViceBench\\scenes',
  reference_scenes_dir: 'C:\\Users\\Player\\Documents\\ViceBench\\reference-scenes',
  loop_scene_to_fill_duration: true,
  mid_recording_idle_trim_s: 0,
  onboarding_dismissed: true,
};

const RUNNER_INFO: RunnerInfo = {
  pick: 'vodka',
  auto: 'vodka',
  options: [
    {
      id: 'vodka',
      display_name: 'VODKA',
      blurb: 'Runs the title as its own game process; ViceBench watches that process.',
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
      blurb: 'Maps the title in-process into larp.exe; ViceBench watches larp.exe.',
    },
  ],
};

const ADAPTERS: AdapterRow[] = [
  { index: 0, name: 'NVIDIA GeForce RTX 4080', dedicated_vram_mb: 16384 },
  { index: 1, name: 'AMD Radeon(TM) Graphics', dedicated_vram_mb: 0 },
];

const SCENES: SceneRow[] = [
  {
    name: 'Downtown Drive',
    category: 'Driving (CPU+GPU)',
    requires_mods: ['Kerosene'],
    starting_checkpoint: 'Downtown bookmark',
    duration_s: 78.4,
    event_count: 14,
    recorded_at: '2026-12-10T21:14:00-05:00',
    content_hash: '9f2c7ab1d3e54068a1c9de7f0b2a4c6d',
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
      vehicle_name: 'Comet S2',
      weapon_hash: 2712847316,
      invincible: true,
    },
  },
  {
    name: 'Port of Vice City — Night Cruise',
    category: 'Driving (GPU-heavy)',
    requires_mods: ['Kerosene'],
    starting_checkpoint: 'Port district docks',
    duration_s: 91.2,
    event_count: 21,
    recorded_at: '2026-12-08',
    content_hash: '4d8e2f6a0b1c9375e6f7a8b9c0d1e2f3',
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
    scene_state: null,
  },
];

/** Verbatim from `scene_templates::SCENE_TEMPLATES`. */
const TEMPLATES: TemplateRow[] = [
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

const SETTINGS_REGISTRY: SettingRow[] = [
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
    about: "Brightest highlights in HDR, in nits. Set it to your display's peak brightness. The game's default is 1000.",
    page: 'picture',
    choices: HDR_PEAK_CHOICES,
    when: { kind: 'now', reason: null },
    env: null,
  },
  {
    key: 'hdr_brightness',
    label: 'HDR brightness',
    about: "Overall brightness of the picture in HDR. Highlights stay under the peak brightness. The game's default is 50.",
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
    label: 'Perf alerts',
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

const SETTINGS_STATE: SettingsState = {
  path: 'C:\\Games\\VODKA\\data\\7952987A\\settings.ini',
  values: {
    display_mode: 'borderless',
    hdr: 'on',
    hdr_peak_brightness: '1000',
    hdr_brightness: '50',
    frame_rate: '60',
    upscaler: 'dlss',
    upscaler_mode: 'quality',
    upscaler_sharpening: '0.3',
    upscaler_sharpener: 'rcas',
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
  },
  pending: {},
  registry: SETTINGS_REGISTRY,
  launch_only: LAUNCH_ONLY,
};

// ── History — four finished runs, each with a real sample series ────────

interface HistoryEntry {
  record: RunRecord;
  samples: Snapshot[];
  hitches: Hitch[];
}

function makeRecord(
  scene: SceneRow,
  startedAt: Date,
  series: Series,
  runner: Runner,
  driverVersion: string | null,
  launchSummary: string | null,
): RunRecord {
  const stats = computeStats(series.samples, series.hitches);
  return {
    id: makeRunId(scene.name, startedAt),
    scene_name: scene.name,
    scene_starting_checkpoint: scene.starting_checkpoint,
    scene_requires_mods: scene.requires_mods,
    scene_macro_hash: scene.content_hash,
    runner,
    started_at: toLocalRfc3339(startedAt),
    duration_s: stats.duration_s,
    frame_source: 'PresentMon',
    target_exe: 'game_scarlett_master.exe',
    build: BUILD,
    hardware: HARDWARE,
    driver_version: driverVersion,
    settings_snapshot: SETTINGS_STATE.values,
    launch_summary: launchSummary,
    stats,
  };
}

function buildHistory(): HistoryEntry[] {
  const now = Date.now();
  const specs: Array<{
    sceneIndex: number;
    hoursAgo: number;
    spec: SeriesSpec;
    runner: Runner;
    driver: string | null;
    launch: string | null;
  }> = [
    {
      // A repeat of scene 0 on a different runner and driver: this pair is
      // what makes the Repeated-runs aggregation panel and the Drivers
      // fairness warning reachable on load (select both scene-0 runs).
      sceneIndex: 0,
      hoursAgo: 1,
      spec: { seed: 505, frameMsCenter: 10.4, spikeChance: 0.009, count: 1200 },
      runner: 'larpcity',
      driver: 'GeForce 566.40',
      launch: 'C:\\Games\\LARPCity\\settings.ini · 14 settings',
    },
    {
      sceneIndex: 0,
      hoursAgo: 3,
      spec: { seed: 101, frameMsCenter: 10.2, spikeChance: 0.008, count: 1200 },
      runner: 'vodka',
      driver: 'GeForce 566.36',
      launch: 'vodka-launcher.exe --data-dir C:\\Games\\VODKA\\data',
    },
    {
      sceneIndex: 1,
      hoursAgo: 27,
      spec: { seed: 202, frameMsCenter: 11.3, spikeChance: 0.012, count: 1200 },
      runner: 'vodka',
      driver: 'GeForce 566.36',
      launch: 'vodka-launcher.exe --data-dir C:\\Games\\VODKA\\data',
    },
    {
      sceneIndex: 2,
      hoursAgo: 53,
      spec: { seed: 303, frameMsCenter: 13.9, spikeChance: 0.02, count: 1200 },
      runner: 'larpmorebetter',
      driver: 'GeForce 566.36',
      launch: 'C:\\Games\\larp-more-better\\settings.ini · 18 settings',
    },
    {
      sceneIndex: 3,
      hoursAgo: 98,
      spec: { seed: 404, frameMsCenter: 9.5, spikeChance: 0.006, count: 1200 },
      runner: 'vodka',
      driver: 'GeForce 566.36',
      launch: 'vodka-launcher.exe --data-dir C:\\Games\\VODKA\\data',
    },
  ];

  // specs are listed newest-first (1 h ago → 98 h ago), matching the run
  // store's started_at-descending sort, so History reads newest-first.
  return specs.map(({ sceneIndex, hoursAgo, spec, runner, driver, launch }) => {
    const series = generateSeries(spec);
    const startedAt = new Date(now - hoursAgo * 3600_000);
    return {
      record: makeRecord(SCENES[sceneIndex], startedAt, series, runner, driver, launch),
      samples: series.samples,
      hitches: series.hitches,
    };
  });
}

// ── Live simulation ─────────────────────────────────────────────────────

interface Sim {
  /** Scene index of the run in flight (or the last one, while idle). */
  sceneIndex: number;
  /** Wall-clock ms when the current run started. */
  runStartedAt: number;
  /** When the idle gap ends (0 while running). */
  idleUntil: number;
  /** The run's full sample/hitch series so far. */
  samples: Snapshot[];
  hitches: Hitch[];
  /** t_ms of the last generated sample (0 when the run has none yet). */
  lastSampleT: number;
  /** Generator state carried between batches. */
  rng: () => number;
  framePhase: number;
  cpuPhase: number;
  ramPhase: number;
  vramPhase: number;
  spikeCooldown: number;
  recentFrames: number[];
  /** The run id of the batch that just finished, if any. */
  finishedRunId: string | null;
}

let sim: Sim | null = null;
let history: HistoryEntry[] = [];
let pumpTimer: number | null = null;
let firstBatchTimer: number | null = null;
let firstBatchDone = false;
/** t_ms of the last hitch already emitted, so batches never re-emit one. */
let lastHitchT = -1;

/** Start (or continue) a run on the given scene, `elapsedS` seconds in. */
function startRun(sceneIndex: number, elapsedS: number, seed: number): void {
  const rng = mulberry32(seed);
  const samples: Snapshot[] = [];
  const hitches: Hitch[] = [];
  let t = 0;
  let framePhase = rng() * 6.283;
  let cpuPhase = rng() * 6.283;
  let ramPhase = rng() * 6.283;
  let vramPhase = rng() * 6.283;
  let spikeCooldown = 0;
  const recent: number[] = [];
  const center = 10.5;
  const spikeChance = 0.008;

  const preCount = Math.floor((elapsedS * 1000) / SAMPLE_MS);
  for (let i = 0; i < preCount; i++) {
    const wander = Math.sin(framePhase) * 1.1 + Math.sin(framePhase * 2.7) * 0.45;
    framePhase += 0.011;
    let frameMs = center + wander + (rng() - 0.5) * 1.6;
    if (spikeCooldown > 0) spikeCooldown -= 1;
    else if (rng() < spikeChance) {
      frameMs = 20 + rng() * 40;
      spikeCooldown = 2;
    }
    frameMs = clamp(frameMs, 8, 60);
    recent.push(frameMs);
    if (recent.length > 30) recent.shift();
    let baseline = 0;
    for (const v of recent) baseline += v;
    baseline /= recent.length;
    if (frameMs > Math.max(8, baseline * 2)) {
      hitches.push({ t_ms: t, frame_ms: round2(frameMs), over_baseline_ms: round2(frameMs - baseline) });
    }
    cpuPhase += 0.006;
    ramPhase += 0.0025;
    vramPhase += 0.0035;
    samples.push({
      t_ms: t,
      fps: round1(1000 / frameMs),
      frame_ms: round2(frameMs),
      cpu_process_percent: round1(clamp(46 + Math.sin(cpuPhase) * 9 + (rng() - 0.5) * 7, 35, 60)),
      cpu_system_percent: round1(clamp(29 + Math.sin(cpuPhase * 1.31 + 2.1) * 7 + (rng() - 0.5) * 5, 20, 40)),
      ram_process_mb: Math.round(clamp(7400 + Math.sin(ramPhase) * 1100 + (rng() - 0.5) * 220, 6000, 9000)),
      ram_system_used_mb: Math.round(clamp(15800 + Math.sin(ramPhase * 0.71 + 1.3) * 3200 + (rng() - 0.5) * 380, 12000, 20000)),
      vram_used_mb: Math.round(clamp(7300 + Math.sin(vramPhase) * 1050 + (rng() - 0.5) * 160, 6000, 9000)),
    });
    t += SAMPLE_MS;
  }

  sim = {
    sceneIndex,
    runStartedAt: Date.now() - elapsedS * 1000,
    idleUntil: 0,
    samples,
    hitches,
    lastSampleT: t,
    rng,
    framePhase,
    cpuPhase,
    ramPhase,
    vramPhase,
    spikeCooldown,
    recentFrames: recent,
    finishedRunId: null,
  };
}

/** Generate the samples due between the last batch and now. */
function advanceSamples(s: Sim, nowMs: number): Snapshot[] {
  const fresh: Snapshot[] = [];
  const targetT = Math.floor((nowMs - s.runStartedAt) / SAMPLE_MS) * SAMPLE_MS;
  while (s.lastSampleT < targetT) {
    const t = s.lastSampleT + SAMPLE_MS;
    const wander = Math.sin(s.framePhase) * 1.1 + Math.sin(s.framePhase * 2.7) * 0.45;
    s.framePhase += 0.011;
    let frameMs = 10.5 + wander + (s.rng() - 0.5) * 1.6;
    if (s.spikeCooldown > 0) s.spikeCooldown -= 1;
    else if (s.rng() < 0.008) {
      frameMs = 20 + s.rng() * 40;
      s.spikeCooldown = 2;
    }
    frameMs = clamp(frameMs, 8, 60);

    s.recentFrames.push(frameMs);
    if (s.recentFrames.length > 30) s.recentFrames.shift();
    let baseline = 0;
    for (const v of s.recentFrames) baseline += v;
    baseline /= s.recentFrames.length;
    if (frameMs > Math.max(8, baseline * 2)) {
      s.hitches.push({ t_ms: t, frame_ms: round2(frameMs), over_baseline_ms: round2(frameMs - baseline) });
    }

    s.cpuPhase += 0.006;
    s.ramPhase += 0.0025;
    s.vramPhase += 0.0035;
    const sample: Snapshot = {
      t_ms: t,
      fps: round1(1000 / frameMs),
      frame_ms: round2(frameMs),
      cpu_process_percent: round1(clamp(46 + Math.sin(s.cpuPhase) * 9 + (s.rng() - 0.5) * 7, 35, 60)),
      cpu_system_percent: round1(clamp(29 + Math.sin(s.cpuPhase * 1.31 + 2.1) * 7 + (s.rng() - 0.5) * 5, 20, 40)),
      ram_process_mb: Math.round(clamp(7400 + Math.sin(s.ramPhase) * 1100 + (s.rng() - 0.5) * 220, 6000, 9000)),
      ram_system_used_mb: Math.round(clamp(15800 + Math.sin(s.ramPhase * 0.71 + 1.3) * 3200 + (s.rng() - 0.5) * 380, 12000, 20000)),
      vram_used_mb: Math.round(clamp(7300 + Math.sin(s.vramPhase) * 1050 + (s.rng() - 0.5) * 160, 6000, 9000)),
    };
    s.samples.push(sample);
    s.lastSampleT = t;
    fresh.push(sample);
  }
  return fresh;
}

function runStatusOf(s: Sim | null): RunStatus | null {
  if (!s || s.idleUntil !== 0) return null;
  const scene = SCENES[s.sceneIndex];
  const elapsedS = (Date.now() - s.runStartedAt) / 1000;
  return {
    scene_name: scene.name,
    scene_starting_checkpoint: scene.starting_checkpoint,
    scene_requires_mods: scene.requires_mods,
    elapsed_s: round2(elapsedS),
    target_s: CONFIG.benchmark_duration_s,
    progress: clamp(elapsedS / CONFIG.benchmark_duration_s, 0, 1),
    sample_count: s.samples.length,
    hitch_count: s.hitches.length,
  };
}

/** Finish the current run: record it, then idle before the next scene. */
function finishRun(s: Sim): void {
  const scene = SCENES[s.sceneIndex];
  const record = makeRecord(
    scene,
    new Date(),
    { samples: s.samples, hitches: s.hitches },
    CONFIG.runner ?? 'vodka',
    'GeForce 566.36',
    null,
  );
  history.unshift({ record, samples: s.samples, hitches: s.hitches });
  if (history.length > 8) history.pop();
  s.idleUntil = Date.now() + IDLE_GAP_MS;
  s.finishedRunId = record.id;
}

const SUITE: SuiteStatus = { active: false, remaining: 0, total: 3, current_scene: null };
const RECORDING: RecordingStatus = { active: false, elapsed_s: 0, event_count: 0 };

function buildState(): AppState {
  const s = sim;
  const tailSamples = s ? s.samples.slice(-TAIL_LEN) : [];
  const tailHitches = s ? s.hitches.slice(-TAIL_LEN) : [];
  return {
    config: CONFIG,
    hardware: HARDWARE,
    runner: RUNNER_INFO,
    scenes: SCENES,
    selected_scene: s ? s.sceneIndex : 0,
    recording_name: '',
    pending: null,
    selected_template: null,
    templates: TEMPLATES,
    history: history.map((e) => e.record),
    settings: SETTINGS_STATE,
    onboarding: null,
    suite: SUITE,
    checkpoint_pending: false,
    auto_apply: null,
    run: runStatusOf(s),
    run_tail: { samples: tailSamples, hitches: tailHitches },
    recording: RECORDING,
    playing: false,
    attached: true,
    frame_source: 'PresentMon',
    frame_time_column_missing: false,
    hotkey_label: 'F10',
    listener_error: null,
    hud_enabled: true,
    plugin_overlay_on: false,
    build_label: 'v0.4.2',
    driver_label: 'NVIDIA 566.36',
    message: null,
  };
}

// ── Telemetry pump ──────────────────────────────────────────────────────

function emitToListeners(eventName: string, payload: unknown): void {
  for (const entry of [...listenersByEvent.get(eventName) ?? []]) {
    const cb = callbacks.get(entry.callbackId);
    if (!cb) continue;
    cb.fn({ payload, event: eventName, id: entry.eventId, windowLabel: 'main' });
    if (cb.once) callbacks.delete(entry.callbackId);
  }
}

function emitBatch(): void {
  const s = sim;
  if (!s) return;
  const now = Date.now();
  let newSamples: Snapshot[] = [];
  let newHitches: Hitch[] = [];
  let finishedRunId: string | null = null;

  if (s.idleUntil !== 0) {
    if (now >= s.idleUntil) {
      startRun((s.sceneIndex + 1) % SCENES.length, 0, 5000 + s.sceneIndex);
      finishedRunId = null;
    }
  } else {
    const elapsedS = (now - s.runStartedAt) / 1000;
    if (elapsedS >= CONFIG.benchmark_duration_s) {
      finishRun(s);
      finishedRunId = s.finishedRunId;
      s.finishedRunId = null;
    } else {
      newSamples = advanceSamples(s, now);
      // Hitches produced since the previous batch: those newer than the
      // last emitted one. Track by t_ms so duplicates never re-emit.
      newHitches = s.hitches.filter((h) => h.t_ms > lastHitchT);
      if (newHitches.length > 0) lastHitchT = newHitches[newHitches.length - 1].t_ms;
    }
  }

  const batch: Telemetry = {
    attached: true,
    run: runStatusOf(sim),
    latest: sim && sim.samples.length > 0 ? sim.samples[sim.samples.length - 1] : null,
    new_samples: newSamples,
    new_hitches: newHitches,
    recording: RECORDING,
    playing: false,
    pending: null,
    toast: null,
    onboarding: null,
    finished_run_id: finishedRunId,
    checkpoint_pending: false,
    auto_apply: null,
    suite: SUITE,
  };
  emitToListeners('telemetry', batch);
}

function startPump(): void {
  if (pumpTimer !== null) return;
  pumpTimer = window.setInterval(emitBatch, BATCH_MS);
  firstBatchTimer = window.setTimeout(() => {
    firstBatchTimer = null;
    emitBatch();
  }, 200);
}

// ── The IPC mock ────────────────────────────────────────────────────────

interface ListenerEntry {
  eventId: number;
  callbackId: number;
}

const listenersByEvent = new Map<string, ListenerEntry[]>();
const callbacks = new Map<number, { fn: (event: unknown) => void; once: boolean }>();
let callbackSeq = 0;
let eventSeq = 0;

function handleInvoke(cmd: string, args: Record<string, unknown>): unknown {
  switch (cmd) {
    case 'get_state':
      return buildState();
    case 'list_adapters':
      return ADAPTERS;
    case 'pick_folder':
      return 'C:\\Games\\VODKA';
    case 'pick_file':
      return 'C:\\Program Files\\PresentMon\\PresentMon.exe';
    case 'plugin_status':
      // Demo: one plugin installed, one not — exercises both pill states.
      // `install_companion_plugin` falls through to the default branch (an
      // inert mutation returning the current AppState, like the rest).
      return {
        game_dir: 'C:\\Games\\Grand Theft Auto VI',
        game_dir_source: 'running process',
        natives: {
          installed: true,
          asi_path: 'C:\\Games\\Grand Theft Auto VI\\mods\\ViceBenchNatives.asi',
        },
        control: {
          installed: false,
          asi_path: 'C:\\Games\\Grand Theft Auto VI\\mods\\ViceBenchControl.asi',
        },
      };
    case 'get_run_detail': {
      const id = typeof args.id === 'string' ? args.id : '';
      const entry = history.find((e) => e.record.id === id) ?? history[0];
      if (!entry) return buildState();
      const detail: RunDetail = {
        record: entry.record,
        samples: entry.samples,
        hitches: entry.hitches,
      };
      return detail;
    }
    case 'plugin:event|listen': {
      const eventName = typeof args.event === 'string' ? args.event : 'unknown';
      const handler = typeof args.handler === 'number' ? args.handler : -1;
      if (!callbacks.has(handler)) return eventSeq;
      const eventId = ++eventSeq;
      const list = listenersByEvent.get(eventName) ?? [];
      list.push({ eventId, callbackId: handler });
      listenersByEvent.set(eventName, list);
      // The first telemetry listener gets a batch right away, so the UI
      // never waits a full pump period for its first frame data.
      if (eventName === 'telemetry' && !firstBatchDone) {
        firstBatchDone = true;
        emitBatch();
      }
      return eventId;
    }
    case 'plugin:event|unlisten': {
      const eventName = typeof args.event === 'string' ? args.event : '';
      const eventId = typeof args.eventId === 'number' ? args.eventId : -1;
      const list = listenersByEvent.get(eventName);
      if (list) {
        const next = list.filter((e) => e.eventId !== eventId);
        if (next.length > 0) listenersByEvent.set(eventName, next);
        else listenersByEvent.delete(eventName);
      }
      return null;
    }
    case 'plugin:event|emit':
    case 'plugin:event|emit_to':
      return null;
    case 'resolve_vehicle_name':
      // The real command returns the 64-bit model key as a decimal string (it
      // exceeds JS safe-integer range). Demo: every name "resolves" to a fixed
      // key; the value only confirms the name is valid and is never stored.
      return '10887769197653048297';
    default:
      // Every other command returns the current AppState, like the real
      // surface does for mutations.
      return buildState();
  }
}

/**
 * Install the fake backend. Call once, before the app renders.
 * Idempotent: a second call is a no-op.
 */
export function installDemo(): void {
  if ((window as unknown as { __DEMO_EMIT__?: unknown }).__DEMO_EMIT__ !== undefined) return;

  history = buildHistory();
  // The demo run starts 60 s in, so the graph is already full on load.
  startRun(0, PRESEEDED_ELAPSED_S, 7);
  lastHitchT = sim ? (sim.hitches.length > 0 ? sim.hitches[sim.hitches.length - 1].t_ms : -1) : -1;

  const internals = {
    invoke: (cmd: string, args?: Record<string, unknown>) =>
      Promise.resolve(handleInvoke(cmd, args ?? {})),
    transformCallback: (fn: (event: unknown) => void, once = false) => {
      const id = ++callbackSeq;
      callbacks.set(id, { fn, once });
      return id;
    },
    unregisterCallback: (id: number) => {
      callbacks.delete(id);
    },
    convertFileSrc: (path: string) => path,
    metadata: { currentWindow: { label: 'main' } },
  };
  (window as unknown as { __TAURI_INTERNALS__: unknown }).__TAURI_INTERNALS__ = internals;
  (window as unknown as { __TAURI_EVENT_PLUGIN_INTERNALS__: unknown }).__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: () => {},
  };

  // Devtools hook: push a custom batch to every telemetry listener.
  (window as unknown as { __DEMO_EMIT__: (payload: Telemetry) => void }).__DEMO_EMIT__ = (
    payload: Telemetry,
  ) => {
    emitToListeners('telemetry', payload);
  };

  // Start the pump; the first batch also fires when the first telemetry
  // listener registers (see `plugin:event|listen` above), so nothing is lost.
  startPump();

  // Guard the interval against leaks: stop it when the page goes away.
  window.addEventListener('beforeunload', () => {
    if (pumpTimer !== null) window.clearInterval(pumpTimer);
    if (firstBatchTimer !== null) window.clearTimeout(firstBatchTimer);
  });
}