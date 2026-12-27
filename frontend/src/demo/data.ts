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
  SetupCheck,
  CreatorSettings,
  HardwareInfo,
  LaunchOnlyRow,
  RegistrySource,
  RegistryUpdateCheck,
  RouteWaypointRow,
  Runner,
  RunnerInfo,
  SceneRow,
  SceneState,
  SettingRow,
  SettingsState,
  LocationCatalogEntry,
  TemplateRow,
  VehicleCatalogEntry,
  WeaponCatalogEntry,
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
  target_exe: 'vodka-continued.exe',
  settings_ini_override: null,
  presentmon_exe: 'C:\\Program Files\\PresentMon\\PresentMon.exe',
  window_title_only: false,
  presentmon_template:
    '"{exe}" --process_id {pid} --session_name VIceBench --output_stdout --terminate_on_proc_exit --stop_existing_session',
  hitch_floor_ms: 8,
  hitch_multiplier: 2.0,
  benchmark_duration_s: 120,
  pre_roll_s: 3,
  checkpoint_settle_s: 5,
  cold_launch_settle_s: 20,
  // Mirrors `AppConfig::default()` — the manual gate ships as the default;
  // auto-confirm is an explicit opt-in in App settings.
  auto_confirm_checkpoint: false,
  // Mirrors `AppConfig::default()` — the review-then-apply flow is the safe
  // default; additive-only auto-apply is an explicit opt-in in App settings.
  auto_apply_additive: false,
  check_for_updates: true,
  vram_adapter_index: 0,
  // Mirrors `AppConfig::default()` — the largest-VRAM adapter is auto-picked
  // out of the box on multi-GPU machines.
  auto_detect_vram_adapter: true,
  recording_hotkey: 'Slash',
  // Mirrors `AppConfig::default()` — the HUD-toggle hotkey ships disabled
  // until the person picks a key in App settings.
  hud_hotkey: null,
  game_menu_hotkey: 'BackSlash',
  // Mirrors `AppConfig::default()` — Home/End ship on, in the same
  // low-conflict cluster "Insert" (the recording hotkey, above) sits in,
  // since freecam authoring needs some way to add/undo a stop out of the
  // box.
  cam_waypoint_hotkey: 'Dot',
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
  // Everything's done in the demo, and the app puts the checklist away then.
  onboarding_dismissed: true,
  clashing_hotkeys_moved: true,
  last_layer: null,
  started_with: {},
};

export const RUNNER_INFO: RunnerInfo = {
  pick: 'vodka',
  auto: 'vodka',
  options: [
    {
      id: 'vodka',
      display_name: 'VODKA Continued',
      blurb: 'Carries on VODKA, which was shut down. A folder with the last VODKA in it works too.',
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
    {
      id: 'darner',
      display_name: 'Darner',
      blurb: 'Runs the title in darner.exe. Start it yourself once, and VIceBench remembers how.',
    },
  ],
};

/** The demo's setup as the check finds it: a PC somebody has just installed
 * VIceBench on, so every kind of answer is there. */
export const SETUP_CHECK: SetupCheck = {
  rows: [
    { id: 'Layer', state: 'Good', says: 'VODKA Continued, in C:\\Games\\VODKA', fix: null },
    { id: 'Settings', state: 'Good', says: 'VIceBench can read and change them.', fix: null },
    { id: 'Plugins', state: 'Warn', says: 'Not installed. Benchmarks work, but scenes need them.', fix: 'InstallPlugins' },
    { id: 'Saving', state: 'Good', says: 'Everything is kept in C:\\Games\\VIceBench', fix: null },
    {
      id: 'FrameTimes',
      state: 'Bad',
      says: 'Windows doesn\'t let this account record every frame yet. Allow it, and sign out of Windows and in again. Until then they come from the game\'s window title, which is less exact.',
      fix: 'AllowFrameTimes',
    },
    { id: 'Graphics', state: 'Good', says: 'NVIDIA GeForce RTX 4080, with everything it reports.', fix: null },
    { id: 'Game', state: 'Good', says: 'Running.', fix: null },
    { id: 'InGame', state: 'Waiting', says: 'Needs the plugins first.', fix: null },
  ],
};

/**
 * Demo stand-ins for the vehicle/weapon picker — the full verified catalogs,
 * converted straight from the same `src-tauri/data/*.txt` source files the
 * backend embeds (see `vehicle_catalog.rs`/`weapon_catalog.rs`), so demo mode
 * exercises the picker at its real scale (361 vehicle rows, 260 weapon rows)
 * with the same resolvable/capture-only split a real build would show.
 */
export const VEHICLE_CATALOG: VehicleCatalogEntry[] = [
  { name: "emerus", display: "Emerus", category: "Super", resolvable: false },
  { name: "furia", display: "Furia", category: "Super", resolvable: false },
  { name: "tempesta", display: "Tempesta", category: "Super", resolvable: false },
  { name: "thrax", display: "Thrax", category: "Super", resolvable: false },
  { name: "vitello", display: "Vitello", category: "Super", resolvable: false },
  { name: "zorrusso", display: "Zorrusso", category: "Super", resolvable: false },
  { name: "coquette4", display: "Coquette (Wrapped)", category: "Super", resolvable: true },
  { name: "tempesta", display: "Tempesta (Wrapped)", category: "Super", resolvable: true },
  { name: "tempesta", display: "Tempesta (Black)", category: "Super", resolvable: true },
  { name: "banshee", display: "Banshee", category: "Sports", resolvable: false },
  { name: "carbonizzare", display: "Carbonizzare", category: "Sports", resolvable: false },
  { name: "comet7", display: "Comet S2", category: "Sports", resolvable: false },
  { name: "cometretro", display: "Comet (1988)", category: "Sports", resolvable: false },
  { name: "coquette", display: "Coquette", category: "Sports", resolvable: false },
  { name: "coquette4", display: "Coquette D10", category: "Sports", resolvable: false },
  { name: "elegy", display: "Elegy (1990)", category: "Sports", resolvable: false },
  { name: "growler", display: "Growler", category: "Sports", resolvable: false },
  { name: "italirsx", display: "Itali RSX", category: "Sports", resolvable: false },
  { name: "jugular", display: "Jugular", category: "Sports", resolvable: false },
  { name: "neon", display: "Neon", category: "Sports", resolvable: false },
  { name: "cheetah2", display: "Cheetah (1995)", category: "Sports Classics", resolvable: false },
  { name: "coquette2", display: "Coquette (1964)", category: "Sports Classics", resolvable: false },
  { name: "devanity", display: "Devanity (1959)", category: "Sports Classics", resolvable: false },
  { name: "impaler6", display: "Impaler (1980)", category: "Sports Classics", resolvable: false },
  { name: "infernus2", display: "Infernus (1996)", category: "Sports Classics", resolvable: false },
  { name: "lasso", display: "Lasso (1990)", category: "Sports Classics", resolvable: false },
  { name: "mambagt", display: "Mamba GT (1964)", category: "Sports Classics", resolvable: false },
  { name: "manana", display: "Manana (1977)", category: "Sports Classics", resolvable: false },
  { name: "parkland", display: "Parkland (1971)", category: "Sports Classics", resolvable: false },
  { name: "sentinelclassic2", display: "Sentinel (1985)", category: "Sports Classics", resolvable: false },
  { name: "stanier55", display: "Stanier (1955)", category: "Sports Classics", resolvable: false },
  { name: "sungrazer", display: "Sungrazer (1961)", category: "Sports Classics", resolvable: false },
  { name: "woodland", display: "Woodland (1985)", category: "Sports Classics", resolvable: false },
  { name: "wymankitcar", display: "Kit Car", category: "Sports Classics", resolvable: false },
  { name: "buccaneer", display: "Buccaneer (1965)", category: "Muscle", resolvable: false },
  { name: "chino", display: "Chino (1965)", category: "Muscle", resolvable: false },
  { name: "deviant", display: "Deviant (1972)", category: "Muscle", resolvable: false },
  { name: "dominator", display: "Dominator", category: "Muscle", resolvable: false },
  { name: "dominator9", display: "Dominator GT", category: "Muscle", resolvable: false },
  { name: "dominatorclassic", display: "Dominator (1965)", category: "Muscle", resolvable: false },
  { name: "gauntlet4", display: "Gauntlet Hellfire", category: "Muscle", resolvable: false },
  { name: "gauntlet5", display: "Gauntlet Custom (1969)", category: "Muscle", resolvable: false },
  { name: "phoenix", display: "Phoenix (1977)", category: "Muscle", resolvable: false },
  { name: "ruiner", display: "Ruiner (1982)", category: "Muscle", resolvable: false },
  { name: "stallion", display: "Stallion (1968)", category: "Muscle", resolvable: false },
  { name: "transgressor", display: "Transgressor (1967)", category: "Muscle", resolvable: false },
  { name: "tulip", display: "Tulip (1972)", category: "Muscle", resolvable: false },
  { name: "tulip2", display: "Tulip M-100 (1978)", category: "Muscle", resolvable: false },
  { name: "vamos", display: "Vamos (1974)", category: "Muscle", resolvable: false },
  { name: "akane", display: "Akane", category: "Coupes & Sedans", resolvable: false },
  { name: "animus", display: "Animus", category: "Coupes & Sedans", resolvable: false },
  { name: "arcturus", display: "Arcturus (1993)", category: "Coupes & Sedans", resolvable: false },
  { name: "asterope2", display: "Asterope GZ", category: "Coupes & Sedans", resolvable: false },
  { name: "blista2", display: "Blista (1985)", category: "Coupes & Sedans", resolvable: false },
  { name: "bogan", display: "Bogan", category: "Coupes & Sedans", resolvable: false },
  { name: "buffalo", display: "Buffalo (2007)", category: "Coupes & Sedans", resolvable: false },
  { name: "buffalo6", display: "Buffalo (2019)", category: "Coupes & Sedans", resolvable: false },
  { name: "chavosxs", display: "Chavos XS", category: "Coupes & Sedans", resolvable: false },
  { name: "cypher", display: "Cypher", category: "Coupes & Sedans", resolvable: false },
  { name: "dominator7", display: "Dominator ASP", category: "Coupes & Sedans", resolvable: false },
  { name: "drafter", display: "8F Drafter", category: "Coupes & Sedans", resolvable: false },
  { name: "emperor", display: "Emperor (1985)", category: "Coupes & Sedans", resolvable: false },
  { name: "feroci", display: "Feroci (1998)", category: "Coupes & Sedans", resolvable: false },
  { name: "fr36", display: "FR36", category: "Coupes & Sedans", resolvable: false },
  { name: "futo", display: "Futo (1985)", category: "Coupes & Sedans", resolvable: false },
  { name: "greta", display: "Greta", category: "Coupes & Sedans", resolvable: false },
  { name: "grouse", display: "Grouse (1992)", category: "Coupes & Sedans", resolvable: false },
  { name: "hermes", display: "Hermes (1950)", category: "Coupes & Sedans", resolvable: false },
  { name: "hustler", display: "Hustler (1932)", category: "Coupes & Sedans", resolvable: false },
  { name: "impaler5", display: "Impaler SZ (1995)", category: "Coupes & Sedans", resolvable: false },
  { name: "intruder", display: "Intruder", category: "Coupes & Sedans", resolvable: false },
  { name: "jubilee", display: "Jubilee", category: "Coupes & Sedans", resolvable: false },
  { name: "lowline", display: "Lowline", category: "Coupes & Sedans", resolvable: false },
  { name: "meritlx", display: "Impaler (2020)", category: "Coupes & Sedans", resolvable: false },
  { name: "paragon", display: "Paragon", category: "Coupes & Sedans", resolvable: false },
  { name: "penumbra", display: "Penumbra", category: "Coupes & Sedans", resolvable: false },
  { name: "penumbraff", display: "Penumbra FF (1997)", category: "Coupes & Sedans", resolvable: false },
  { name: "pmp700", display: "PMP 700", category: "Coupes & Sedans", resolvable: false },
  { name: "primo", display: "Primo", category: "Coupes & Sedans", resolvable: false },
  { name: "raiden", display: "Raiden", category: "Coupes & Sedans", resolvable: false },
  { name: "schafter3", display: "Schafter V12", category: "Coupes & Sedans", resolvable: false },
  { name: "schafters", display: "Schafter S", category: "Coupes & Sedans", resolvable: false },
  { name: "schutzen", display: "Schutzen", category: "Coupes & Sedans", resolvable: false },
  { name: "slamvan", display: "Slamvan (1956)", category: "Coupes & Sedans", resolvable: false },
  { name: "stanier", display: "Stanier (1998)", category: "Coupes & Sedans", resolvable: false },
  { name: "stanierg2", display: "Stanier G2", category: "Coupes & Sedans", resolvable: false },
  { name: "sugoi", display: "Sugoi", category: "Coupes & Sedans", resolvable: false },
  { name: "sultan", display: "Sultan", category: "Coupes & Sedans", resolvable: false },
  { name: "tailgater2", display: "Tailgater S", category: "Coupes & Sedans", resolvable: false },
  { name: "vectre", display: "Vectre", category: "Coupes & Sedans", resolvable: false },
  { name: "vigero3", display: "Vigero ZX Convertible", category: "Coupes & Sedans", resolvable: false },
  { name: "vstr", display: "V-STR", category: "Coupes & Sedans", resolvable: false },
  { name: "willard", display: "Willard", category: "Coupes & Sedans", resolvable: false },
  { name: "windsor2", display: "Windsor Drop", category: "Coupes & Sedans", resolvable: false },
  { name: "zion2", display: "APOC", category: "Coupes & Sedans", resolvable: false },
  { name: "aleutian", display: "Aleutian", category: "SUVs & Pickups", resolvable: false },
  { name: "allander", display: "Allander", category: "SUVs & Pickups", resolvable: false },
  { name: "astron", display: "Astron", category: "SUVs & Pickups", resolvable: false },
  { name: "baller2", display: "Baller", category: "SUVs & Pickups", resolvable: false },
  { name: "baller8", display: "Baller ST-D", category: "SUVs & Pickups", resolvable: false },
  { name: "bison", display: "Bison", category: "SUVs & Pickups", resolvable: false },
  { name: "bison1800", display: "Bison 1800", category: "SUVs & Pickups", resolvable: false },
  { name: "bison3800", display: "Bison 3800", category: "SUVs & Pickups", resolvable: false },
  { name: "bison900", display: "Bison 900 (1995)", category: "SUVs & Pickups", resolvable: false },
  { name: "bobcatxl", display: "Bobcat XL (1984)", category: "SUVs & Pickups", resolvable: false },
  { name: "caracara4x4", display: "Caracara 4x4", category: "SUVs & Pickups", resolvable: false },
  { name: "cavalcade3", display: "Cavalcade XL", category: "SUVs & Pickups", resolvable: false },
  { name: "contender", display: "Contender", category: "SUVs & Pickups", resolvable: false },
  { name: "crawler", display: "Crawler (1982)", category: "SUVs & Pickups", resolvable: false },
  { name: "declasse500", display: "Bobcat 500 (1955)", category: "SUVs & Pickups", resolvable: false },
  { name: "dorado", display: "Dorado", category: "SUVs & Pickups", resolvable: false },
  { name: "dubsta", display: "Dubsta", category: "SUVs & Pickups", resolvable: false },
  { name: "ganado", display: "Ganado (1970)", category: "SUVs & Pickups", resolvable: false },
  { name: "granger", display: "Granger", category: "SUVs & Pickups", resolvable: false },
  { name: "granger3600lx", display: "Granger 3600LX", category: "SUVs & Pickups", resolvable: false },
  { name: "gresleyxt", display: "Gresley XT", category: "SUVs & Pickups", resolvable: false },
  { name: "hellion", display: "Hellion (1995)", category: "SUVs & Pickups", resolvable: false },
  { name: "kamacho", display: "Kamacho", category: "SUVs & Pickups", resolvable: false },
  { name: "landstalker2", display: "Landstalker XL", category: "SUVs & Pickups", resolvable: false },
  { name: "montagne", display: "Montagne", category: "SUVs & Pickups", resolvable: false },
  { name: "montagnepu", display: "Montagne Pickup", category: "SUVs & Pickups", resolvable: false },
  { name: "montagnexl", display: "Montagne XL", category: "SUVs & Pickups", resolvable: false },
  { name: "picador", display: "Picador (1972)", category: "SUVs & Pickups", resolvable: false },
  { name: "rancher", display: "Rancher (1986)", category: "SUVs & Pickups", resolvable: false },
  { name: "rebel", display: "Rebel (1984)", category: "SUVs & Pickups", resolvable: false },
  { name: "reblagts", display: "Rebla GTS", category: "SUVs & Pickups", resolvable: false },
  { name: "reclaimer", display: "Reclaimer", category: "SUVs & Pickups", resolvable: false },
  { name: "reclaimerclassic", display: "Reclaimer (1970)", category: "SUVs & Pickups", resolvable: false },
  { name: "riata", display: "Riata", category: "SUVs & Pickups", resolvable: false },
  { name: "riataclassic", display: "Riata (1970)", category: "SUVs & Pickups", resolvable: false },
  { name: "sandking_4dr", display: "Sandking XL", category: "SUVs & Pickups", resolvable: false },
  { name: "sandkingxt", display: "Sandking XT", category: "SUVs & Pickups", resolvable: false },
  { name: "toros", display: "Toros", category: "SUVs & Pickups", resolvable: false },
  { name: "walton", display: "Walton (1981)", category: "SUVs & Pickups", resolvable: false },
  { name: "xls", display: "XLS", category: "SUVs & Pickups", resolvable: false },
  { name: "yosemite", display: "Yosemite (1967)", category: "SUVs & Pickups", resolvable: false },
  { name: "yosemite1500", display: "Yosemite 1500", category: "SUVs & Pickups", resolvable: false },
  { name: "bandito", display: "Bandito (1977)", category: "Off-Road", resolvable: false },
  { name: "bfinjection4", display: "Injection (1973)", category: "Off-Road", resolvable: false },
  { name: "bison4", display: "Bison (1995)", category: "Off-Road", resolvable: false },
  { name: "blast", display: "Blast", category: "Off-Road", resolvable: false },
  { name: "blazer4", display: "Street Blazer", category: "Off-Road", resolvable: false },
  { name: "dominatorbuggy", display: "Dominator Buggy (1967)", category: "Off-Road", resolvable: false },
  { name: "marshall", display: "Marshall", category: "Off-Road", resolvable: false },
  { name: "mesa", display: "Mesa", category: "Off-Road", resolvable: false },
  { name: "outlaw", display: "Outlaw", category: "Off-Road", resolvable: false },
  { name: "swamp", display: "Swamp Blaster", category: "Off-Road", resolvable: false },
  { name: "verus", display: "Verus", category: "Off-Road", resolvable: false },
  { name: "wastelander", display: "Wastelander", category: "Off-Road", resolvable: false },
  { name: "alvinov1", display: "Alvino V1", category: "Motorcycles & Bicycles", resolvable: false },
  { name: "aphid", display: "Aphid", category: "Motorcycles & Bicycles", resolvable: false },
  { name: "avarus", display: "Avarus", category: "Motorcycles & Bicycles", resolvable: false },
  { name: "bmx", display: "BMX", category: "Motorcycles & Bicycles", resolvable: false },
  { name: "carbonrs", display: "Carbon RS", category: "Motorcycles & Bicycles", resolvable: false },
  { name: "cliffhanger", display: "Cliffhanger (1972)", category: "Motorcycles & Bicycles", resolvable: false },
  { name: "cruiser", display: "Cruiser", category: "Motorcycles & Bicycles", resolvable: false },
  { name: "crusher", display: "Crusher", category: "Motorcycles & Bicycles", resolvable: false },
  { name: "double", display: "Double-T", category: "Motorcycles & Bicycles", resolvable: false },
  { name: "eboost", display: "FAN-E", category: "Motorcycles & Bicycles", resolvable: false },
  { name: "enduro", display: "Enduro (1972)", category: "Motorcycles & Bicycles", resolvable: false },
  { name: "erode", display: "Erode", category: "Motorcycles & Bicycles", resolvable: false },
  { name: "esskey", display: "Esskey", category: "Motorcycles & Bicycles", resolvable: false },
  { name: "fcr", display: "FCR 1000", category: "Motorcycles & Bicycles", resolvable: false },
  { name: "lectro", display: "Lectro", category: "Motorcycles & Bicycles", resolvable: false },
  { name: "lombike", display: "Lombike", category: "Motorcycles & Bicycles", resolvable: false },
  { name: "manchez", display: "Manchez", category: "Motorcycles & Bicycles", resolvable: false },
  { name: "mobilityscooter", display: "Boomazoom", category: "Motorcycles & Bicycles", resolvable: false },
  { name: "nightblade2", display: "Nightblade", category: "Motorcycles & Bicycles", resolvable: false },
  { name: "nimbe", display: "Nimbe", category: "Motorcycles & Bicycles", resolvable: false },
  { name: "pulsebike", display: "Pulsebike", category: "Motorcycles & Bicycles", resolvable: false },
  { name: "ragno", display: "Ragno", category: "Motorcycles & Bicycles", resolvable: false },
  { name: "sanchez", display: "Sanchez", category: "Motorcycles & Bicycles", resolvable: false },
  { name: "scorcher", display: "Scorcher", category: "Motorcycles & Bicycles", resolvable: false },
  { name: "sfb1000", display: "SFB 1000", category: "Motorcycles & Bicycles", resolvable: false },
  { name: "sovereign107", display: "Sovereign 107", category: "Motorcycles & Bicycles", resolvable: false },
  { name: "tribike", display: "Aerobike", category: "Motorcycles & Bicycles", resolvable: false },
  { name: "wheelchair", display: "Wheelchair", category: "Motorcycles & Bicycles", resolvable: false },
  { name: "zombieb", display: "Zombie Bobber", category: "Motorcycles & Bicycles", resolvable: false },
  { name: "ambulance", display: "Ambulance", category: "Emergency & Military", resolvable: false },
  { name: "ambulance2", display: "Ambulance", category: "Emergency & Military", resolvable: false },
  { name: "apc", display: "APC", category: "Emergency & Military", resolvable: false },
  { name: "brigade", display: "Brigade", category: "Emergency & Military", resolvable: false },
  { name: "cargobob", display: "Cargobob", category: "Emergency & Military", resolvable: false },
  { name: "coastguard", display: "Garda", category: "Emergency & Military", resolvable: false },
  { name: "crake", display: "Crake", category: "Emergency & Military", resolvable: false },
  { name: "firetruk2", display: "Pumper", category: "Emergency & Military", resolvable: false },
  { name: "lazer", display: "P-996 LAZER", category: "Emergency & Military", resolvable: false },
  { name: "patriot3", display: "Patriot (1992)", category: "Emergency & Military", resolvable: false },
  { name: "polmav", display: "Police Maverick", category: "Emergency & Military", resolvable: false },
  { name: "rhino", display: "Rhino Tank", category: "Emergency & Military", resolvable: false },
  { name: "ridgway", display: "Ridgway", category: "Emergency & Military", resolvable: false },
  { name: "riot", display: "Police Riot", category: "Emergency & Military", resolvable: false },
  { name: "stockade", display: "Stockade (1999)", category: "Emergency & Military", resolvable: false },
  { name: "stockade", display: "Gruppe Sechs Stockade", category: "Emergency & Military", resolvable: true },
  { name: "valkyrie", display: "Valkyrie", category: "Emergency & Military", resolvable: false },
  { name: "buzzard", display: "Buzzard", category: "Helicopters", resolvable: false },
  { name: "maverick", display: "Maverick", category: "Helicopters", resolvable: false },
  { name: "seasparrow", display: "Sea Sparrow", category: "Helicopters", resolvable: false },
  { name: "supervolito", display: "SuperVolito", category: "Helicopters", resolvable: false },
  { name: "swift", display: "Swift", category: "Helicopters", resolvable: false },
  { name: "volatus", display: "Volatus", category: "Helicopters", resolvable: false },
  { name: "216cstreamer", display: "Streamer 216-C", category: "Planes", resolvable: false },
  { name: "dodo", display: "Dodo", category: "Planes", resolvable: false },
  { name: "duster", display: "Duster", category: "Planes", resolvable: false },
  { name: "duster2", display: "300-H", category: "Planes", resolvable: false },
  { name: "dzy200", display: "DZY 200", category: "Planes", resolvable: false },
  { name: "dzy80", display: "DZY 80", category: "Planes", resolvable: false },
  { name: "jet", display: "020", category: "Planes", resolvable: false },
  { name: "jet2", display: "015A", category: "Planes", resolvable: false },
  { name: "mallard", display: "Mallard", category: "Planes", resolvable: false },
  { name: "mammatus", display: "Mammatus", category: "Planes", resolvable: false },
  { name: "nimbus", display: "Nimbus", category: "Planes", resolvable: false },
  { name: "shamal", display: "Shamal", category: "Planes", resolvable: false },
  { name: "airgator", display: "Airgator", category: "Boats", resolvable: false },
  { name: "azure", display: "Azure", category: "Boats", resolvable: false },
  { name: "blade500", display: "500", category: "Boats", resolvable: false },
  { name: "bombora", display: "Bombora", category: "Boats", resolvable: false },
  { name: "calder", display: "Calder", category: "Boats", resolvable: false },
  { name: "clarion", display: "Clarion", category: "Boats", resolvable: false },
  { name: "cretacean", display: "Cretacean", category: "Boats", resolvable: false },
  { name: "dibnah", display: "Dibnah", category: "Boats", resolvable: false },
  { name: "dinghy", display: "Como", category: "Boats", resolvable: false },
  { name: "flatdeck", display: "Flatdeck", category: "Boats", resolvable: false },
  { name: "fortune", display: "Fortune", category: "Boats", resolvable: false },
  { name: "hemming", display: "Hemming (1985)", category: "Boats", resolvable: false },
  { name: "inflatableflamingo", display: "Inflatable Flamingo", category: "Boats", resolvable: false },
  { name: "inflatabletowring", display: "Inflatable Towring", category: "Boats", resolvable: false },
  { name: "kayak", display: "Kayak", category: "Boats", resolvable: false },
  { name: "lurepredator", display: "L35P", category: "Boats", resolvable: false },
  { name: "marquis", display: "Marquis", category: "Boats", resolvable: false },
  { name: "nepa", display: "Nepa", category: "Boats", resolvable: false },
  { name: "pontoon", display: "Pontoon", category: "Boats", resolvable: false },
  { name: "rhode", display: "Rhode", category: "Boats", resolvable: false },
  { name: "seacab", display: "Seacab", category: "Boats", resolvable: false },
  { name: "seaenchantress", display: "Sea Enchantress", category: "Boats", resolvable: false },
  { name: "seashark", display: "Seashark", category: "Boats", resolvable: false },
  { name: "sedna", display: "Sedna", category: "Boats", resolvable: false },
  { name: "shasa", display: "Shasa", category: "Boats", resolvable: false },
  { name: "skivvy", display: "L20S", category: "Boats", resolvable: false },
  { name: "speeder700gt", display: "700 GT", category: "Boats", resolvable: false },
  { name: "squalo", display: "Squalo", category: "Boats", resolvable: false },
  { name: "tao", display: "Tao", category: "Boats", resolvable: false },
  { name: "torlan", display: "Torlan", category: "Boats", resolvable: false },
  { name: "yakuruna", display: "Yakuruna", category: "Boats", resolvable: false },
  { name: "airtug", display: "Airtug", category: "Industrial & Utility", resolvable: false },
  { name: "baletrailer", display: "Bale Trailer", category: "Industrial & Utility", resolvable: false },
  { name: "benson", display: "Benson (1997)", category: "Industrial & Utility", resolvable: false },
  { name: "biff", display: "Biff", category: "Industrial & Utility", resolvable: false },
  { name: "bulldozer", display: "Bulldozer", category: "Industrial & Utility", resolvable: false },
  { name: "caddy", display: "Caddy", category: "Industrial & Utility", resolvable: false },
  { name: "caddy2", display: "Caddy (1982)", category: "Industrial & Utility", resolvable: false },
  { name: "crane", display: "CR5013", category: "Industrial & Utility", resolvable: false },
  { name: "digger", display: "B3000 Excavator", category: "Industrial & Utility", resolvable: false },
  { name: "dump", display: "Dump", category: "Industrial & Utility", resolvable: false },
  { name: "forklift", display: "Lifta", category: "Industrial & Utility", resolvable: false },
  { name: "furrowtc2350", display: "Furrow TC 2350", category: "Industrial & Utility", resolvable: false },
  { name: "golfcarthotrod", display: "Golfer (1932)", category: "Industrial & Utility", resolvable: false },
  { name: "graintrailer", display: "Grain Trailer", category: "Industrial & Utility", resolvable: false },
  { name: "guardiantx2", display: "Guardian TX2", category: "Industrial & Utility", resolvable: false },
  { name: "hauler", display: "Hauler", category: "Industrial & Utility", resolvable: false },
  { name: "iota", display: "Iota", category: "Industrial & Utility", resolvable: false },
  { name: "mb210", display: "MB2-10", category: "Industrial & Utility", resolvable: false },
  { name: "muckspreader", display: "Mucker", category: "Industrial & Utility", resolvable: false },
  { name: "mule", display: "Mule", category: "Industrial & Utility", resolvable: false },
  { name: "packer", display: "Packer", category: "Industrial & Utility", resolvable: false },
  { name: "phantom3", display: "Phantom Custom (1981)", category: "Industrial & Utility", resolvable: false },
  { name: "ripley", display: "Ripley", category: "Industrial & Utility", resolvable: false },
  { name: "rubble", display: "Rubble", category: "Industrial & Utility", resolvable: false },
  { name: "sprayer", display: "Sprayer", category: "Industrial & Utility", resolvable: false },
  { name: "spreader", display: "Spreader", category: "Industrial & Utility", resolvable: false },
  { name: "telehandler", display: "TH42 Telehandler", category: "Industrial & Utility", resolvable: false },
  { name: "tiptruck", display: "D7700", category: "Industrial & Utility", resolvable: false },
  { name: "towtruck", display: "Yankee (1980)", category: "Industrial & Utility", resolvable: false },
  { name: "tractor2", display: "Fieldmaster (1999)", category: "Industrial & Utility", resolvable: false },
  { name: "airbus", display: "Airport Bus", category: "Vans & Buses", resolvable: false },
  { name: "boxville", display: "Boxville", category: "Vans & Buses", resolvable: false },
  { name: "burrito", display: "Burrito (1998)", category: "Vans & Buses", resolvable: false },
  { name: "bus2", display: "Bus", category: "Vans & Buses", resolvable: false },
  { name: "bus2_dmg", display: "Bus (Damaged)", category: "Vans & Buses", resolvable: false },
  { name: "bus2_frag", display: "Bus (Wrecked)", category: "Vans & Buses", resolvable: false },
  { name: "coach", display: "Dashound", category: "Vans & Buses", resolvable: false },
  { name: "journey", display: "Journey (1978)", category: "Vans & Buses", resolvable: false },
  { name: "minivan", display: "Sojourn", category: "Vans & Buses", resolvable: false },
  { name: "moocher", display: "Moocher (1983)", category: "Vans & Buses", resolvable: false },
  { name: "rentalbus", display: "Rental Bus", category: "Vans & Buses", resolvable: false },
  { name: "rumpo", display: "Rumpo", category: "Vans & Buses", resolvable: false },
  { name: "shifter", display: "Shifter", category: "Vans & Buses", resolvable: false },
  { name: "shuttle", display: "Shuttle", category: "Vans & Buses", resolvable: false },
  { name: "speedo", display: "Speedo", category: "Vans & Buses", resolvable: false },
  { name: "spritz", display: "Spritz", category: "Vans & Buses", resolvable: false },
  { name: "taco", display: "Taco Van", category: "Vans & Buses", resolvable: false },
  { name: "trotter", display: "Trotter (1995)", category: "Vans & Buses", resolvable: false },
  { name: "vivanite", display: "Vivanite", category: "Vans & Buses", resolvable: false },
  { name: "voyager", display: "Voyager", category: "Vans & Buses", resolvable: false },
  { name: "youga2", display: "Youga (1974)", category: "Vans & Buses", resolvable: false },
  { name: "yougaxl", display: "Youga XL (1979)", category: "Vans & Buses", resolvable: false },
  { name: "airmule", display: "Airmule", category: "Trailers & Trains", resolvable: false },
  { name: "freight", display: "Freight Train", category: "Trailers & Trains", resolvable: false },
  { name: "freightcar", display: "Freight Car", category: "Trailers & Trains", resolvable: false },
  { name: "freightgrain", display: "Freight Container", category: "Trailers & Trains", resolvable: false },
  { name: "freighttrailer", display: "Freight Trailer", category: "Trailers & Trains", resolvable: false },
  { name: "metromule", display: "Metromule", category: "Trailers & Trains", resolvable: false },
  { name: "metrotrain2", display: "Metrotrain", category: "Trailers & Trains", resolvable: false },
  { name: "quadtrailer", display: "Quad Trailer", category: "Trailers & Trains", resolvable: false },
  { name: "tankercar", display: "TR5000", category: "Trailers & Trains", resolvable: false },
  { name: "traileradvert", display: "Advert Trailer", category: "Trailers & Trains", resolvable: false },
  { name: "trailerbaggage1", display: "Baggage Trailer", category: "Trailers & Trains", resolvable: false },
  { name: "trailerbaggage2", display: "Baggage Trailer", category: "Trailers & Trains", resolvable: false },
  { name: "trailerboats1", display: "Boat Trailer", category: "Trailers & Trains", resolvable: false },
  { name: "trailerboats2", display: "Boat Trailer", category: "Trailers & Trains", resolvable: false },
  { name: "trailerboats3", display: "Trailer", category: "Trailers & Trains", resolvable: false },
  { name: "trailerboats4", display: "Boat Trailer", category: "Trailers & Trains", resolvable: false },
  { name: "trailerboats5", display: "Boat Trailer", category: "Trailers & Trains", resolvable: false },
  { name: "trailerbox", display: "Trailer", category: "Trailers & Trains", resolvable: false },
  { name: "trailercar", display: "Trailer", category: "Trailers & Trains", resolvable: false },
  { name: "trailerfood", display: "Trailer", category: "Trailers & Trains", resolvable: false },
  { name: "trailerfuel", display: "Trailer", category: "Trailers & Trains", resolvable: false },
  { name: "trailergenerator", display: "Trailer", category: "Trailers & Trains", resolvable: false },
  { name: "trailergooseneck", display: "Gooseneck Trailer", category: "Trailers & Trains", resolvable: false },
  { name: "trailerjetfuel", display: "Trailer", category: "Trailers & Trains", resolvable: false },
  { name: "trailerlivestock", display: "Trailer", category: "Trailers & Trains", resolvable: false },
  { name: "trailermotorbike", display: "Trailer", category: "Trailers & Trains", resolvable: false },
  { name: "trailers", display: "Trailers", category: "Trailers & Trains", resolvable: false },
  { name: "trailersmall", display: "Trailer", category: "Trailers & Trains", resolvable: false },
  { name: "trailersmoker", display: "Trailer", category: "Trailers & Trains", resolvable: false },
  { name: "trailertip", display: "Trailer", category: "Trailers & Trains", resolvable: false },
  { name: "traileruld1", display: "Trailer", category: "Trailers & Trains", resolvable: false },
  { name: "traileruld2", display: "Trailer", category: "Trailers & Trains", resolvable: false },
  { name: "trailerwyman", display: "Wyman Trailer", category: "Trailers & Trains", resolvable: false },
  { name: "train", display: "AML 205", category: "Trailers & Trains", resolvable: false },
  { name: "traincar2", display: "AML C2", category: "Trailers & Trains", resolvable: false },
  { name: "apc", display: "Police APC", category: "Police & Service", resolvable: true },
  { name: "bison1800", display: "Police Bison 1800", category: "Police & Service", resolvable: true },
  { name: "blast", display: "Police Blast", category: "Police & Service", resolvable: true },
  { name: "brigade", display: "Police Brigade", category: "Police & Service", resolvable: true },
  { name: "buffalo6", display: "Police Buffalo", category: "Police & Service", resolvable: true },
  { name: "buffalo", display: "Police Buffalo Classic", category: "Police & Service", resolvable: true },
  { name: "buzzard", display: "Police Buzzard", category: "Police & Service", resolvable: true },
  { name: "coquette4", display: "Police Coquette", category: "Police & Service", resolvable: true },
  { name: "gauntlet4", display: "Police Gauntlet", category: "Police & Service", resolvable: true },
  { name: "granger", display: "Police Granger", category: "Police & Service", resolvable: true },
  { name: "landstalker2", display: "Police Landstalker", category: "Police & Service", resolvable: true },
  { name: "lowline", display: "Police Lowline", category: "Police & Service", resolvable: true },
  { name: "lurepredator", display: "Police Lurepredator (boat)", category: "Police & Service", resolvable: true },
  { name: "montagne", display: "Police Montagne", category: "Police & Service", resolvable: true },
  { name: "riot", display: "Police Riot", category: "Police & Service", resolvable: true },
  { name: "stanierg2", display: "Police Stanier", category: "Police & Service", resolvable: true },
  { name: "tempesta", display: "Valiant Tempesta (Police)", category: "Police & Service", resolvable: true },
  { name: "granger3600lx", display: "Coast Guard Granger 3600LX", category: "Police & Service", resolvable: true },
  { name: "patriot3", display: "Military Patriot", category: "Police & Service", resolvable: true },
  { name: "minivan", display: "Taxi Minivan", category: "Police & Service", resolvable: true },
  { name: "stanierg2", display: "Taxi Stanier", category: "Police & Service", resolvable: true },
  { name: "ambulance2", display: "Ambulance (Version 2)", category: "Police & Service", resolvable: false },
  { name: "coastguard", display: "Police Garda", category: "Police & Service", resolvable: false },
  { name: "dinghy", display: "Police Como", category: "Police & Service", resolvable: false },
  { name: "rhode", display: "Police Rhode", category: "Police & Service", resolvable: false },
  { name: "verus", display: "Lifeguard Verus", category: "Police & Service", resolvable: false },
  { name: "verus", display: "Police Verus", category: "Police & Service", resolvable: false },
  { name: "bus2", display: "Bus (Version 2)", category: "Special Versions", resolvable: false },
  { name: "packer", display: "Packer (Version 2)", category: "Special Versions", resolvable: false },
  { name: "scorcher", display: "Scorcher (Version 2)", category: "Special Versions", resolvable: false },
];

export const WEAPON_CATALOG: WeaponCatalogEntry[] = [
  { name: "Duke 1922", category: "Pistols", maker: "Duke", class: "Heavy Pistol", caliber: ".45 Cal", resolvable: true },
  { name: "Fairview Kalinga .50", category: "Pistols", maker: "Fairview Firearms", class: ".50 Cal Pistol", caliber: ".50 Magnum", resolvable: true },
  { name: "Girardi ES9", category: "Pistols", maker: "Girardi", class: "Military Pistol", caliber: "9mm", resolvable: true },
  { name: "Girardi ES18", category: "Pistols", maker: "Girardi", class: "Burst Pistol", caliber: "9mm", resolvable: true },
  { name: "Klose K17", category: "Pistols", maker: "Klose", class: "Service Pistol", caliber: "9mm", resolvable: true },
  { name: "Klose K17 MCD", category: "Pistols", maker: "Klose", class: "Automatic Pistol", caliber: "9mm", resolvable: true },
  { name: "Schlamm DRX", category: "Pistols", maker: "Schlamm", class: "Tactical Pistol", caliber: "9mm", resolvable: true },
  { name: "Scorpio Nipper .38", category: "Pistols", maker: "Scorpio", class: "Compact Pistol", caliber: ".380 Cal", resolvable: true },
  { name: "Duke Mustang .357", category: "Revolvers", maker: "Duke", class: "Magnum Revolver", caliber: ".357 Magnum", resolvable: true },
  { name: "Hawk & Little .38", category: "Revolvers", maker: "Hawk & Little", class: "Double Action Revolver", caliber: ".38 Special", resolvable: true },
  { name: "Hawk & Little Morgan", category: "Revolvers", maker: "Hawk & Little", class: "Special Revolver", caliber: ".44 Magnum", resolvable: true },
  { name: "Scorpio Akulus", category: "Revolvers", maker: "Scorpio", class: "Heavy Revolver", caliber: ".44 Magnum", resolvable: true },
  { name: "Wortham WCR1", category: "Revolvers", maker: "Wortham", class: "Compact Revolver", caliber: ".38 Special", resolvable: true },
  { name: "AdB PD-90", category: "SMGs", maker: "Armurerie de Belgique", class: "Assault SMG", caliber: "5.7×28mm", resolvable: true },
  { name: "BZI Vatra", category: "SMGs", maker: "Bohemia Zbraň Industries", class: "Heavy SMG", caliber: "9mm", resolvable: true },
  { name: "Deever Tech DSG", category: "SMGs", maker: "Deever Tech", class: "Tactical SMG", caliber: "9mm", resolvable: true },
  { name: "Schlamm DW-9", category: "SMGs", maker: "Schlamm", class: "Combat SMG", caliber: "9mm", resolvable: true },
  { name: "Vom Feuer VF5", category: "SMGs", maker: "Vom Feuer", class: "Military SMG", caliber: "9mm", resolvable: true },
  { name: "Vom Feuer VF5C", category: "SMGs", maker: "Vom Feuer", class: "Compact Military SMG", caliber: "9mm", resolvable: true },
  { name: "Wortham W-10", category: "SMGs", maker: "Wortham", class: "Micro SMG", caliber: "9mm", resolvable: true },
  { name: "Zhang Wu Type 9", category: "SMGs", maker: "Zhang Wu", class: "Machine Pistol", caliber: "9mm", resolvable: true },
  { name: "AdB FRA", category: "Assault Rifles", maker: "Armurerie de Belgique", class: "Battle Rifle", caliber: "7.62×51mm", resolvable: true },
  { name: "Duke 556", category: "Assault Rifles", maker: "Duke", class: "Carbine Rifle", caliber: "5.56×45mm", resolvable: true },
  { name: "Hillinger Heathen", category: "Assault Rifles", maker: "Hillinger", class: "Bullpup Rifle", caliber: "5.56×45mm", resolvable: true },
  { name: "Kozlov Hind", category: "Assault Rifles", maker: "Kozlov", class: "Compact Assault Rifle", caliber: "7.62×39mm", resolvable: true },
  { name: "Kozlov KZ-59", category: "Assault Rifles", maker: "Kozlov", class: "Assault Rifle", caliber: "7.62×39mm", resolvable: true },
  { name: "Vom Feuer VF-G1", category: "Assault Rifles", maker: "Vom Feuer", class: "Special Carbine", caliber: "5.56×45mm", resolvable: true },
  { name: "Hawk & Little Mediator", category: "Rifles", maker: "Hawk & Little", class: "Tactical Rifle", caliber: "9mm", resolvable: true },
  { name: "Hillinger M306", category: "Rifles", maker: "Hillinger", class: "Marksman Rifle", caliber: "7.62×51mm", resolvable: true },
  { name: "Hillinger M306 TMR", category: "Rifles", maker: "Hillinger", class: "Marksman Elite Rifle", caliber: "7.62×51mm", resolvable: true },
  { name: "Wortham W-14", category: "Rifles", maker: "Wortham", class: "Combat Rifle", caliber: "5.56×45mm", resolvable: true },
  { name: "Wortham W-22", category: "Rifles", maker: "Wortham", class: "Small Game Rifle", caliber: ".22 LR", resolvable: true },
  { name: "Fortune & Son Gorse 425", category: "Shotguns", maker: "Fortune & Son", class: "Stubby Shotgun", caliber: "12-Gauge", resolvable: true },
  { name: "Fortune & Son Moreland 850", category: "Shotguns", maker: "Fortune & Son", class: "Pump Action Shotgun", caliber: "12-Gauge", resolvable: true },
  { name: "Girardi AZ1200", category: "Shotguns", maker: "Girardi", class: "Semi-Auto Shotgun", caliber: "12-Gauge", resolvable: true },
  { name: "Girardi Super400", category: "Shotguns", maker: "Girardi", class: "Heavy Shotgun", caliber: "12-Gauge", resolvable: true },
  { name: "Girardi Verro", category: "Shotguns", maker: "Girardi", class: "Semi-Auto Stubby Shotgun", caliber: "12-Gauge", resolvable: true },
  { name: "Goodwin Comshot 12", category: "Shotguns", maker: "Goodwin", class: "Combat Shotgun", caliber: "12-Gauge", resolvable: true },
  { name: "Kozlov KVGA-12", category: "Shotguns", maker: "Kozlov", class: "Auto Shotgun", caliber: "12-Gauge", resolvable: true },
  { name: "Mason & Keen Longshot", category: "Shotguns", maker: "Mason & Keen", class: "Sporting Shotgun", caliber: "12-Gauge", resolvable: true },
  { name: "Mason & Keen Shortstraw", category: "Shotguns", maker: "Mason & Keen", class: "Sporting Sawed-Off", caliber: "12-Gauge", resolvable: true },
  { name: "Shrewsbury Drifter", category: "Shotguns", maker: "Shrewsbury", class: "Double Barrel Shotgun", caliber: "12-Gauge", resolvable: true },
  { name: "Shrewsbury Hobo", category: "Shotguns", maker: "Shrewsbury", class: "Double Barrel Sawed-Off", caliber: "12-Gauge", resolvable: true },
  { name: "Fairview FF-50", category: "Sniper Rifles", maker: "Fairview Firearms", class: "Heavy Sniper Rifle", caliber: ".50 BFG", resolvable: true },
  { name: "Fairview FF-SR", category: "Sniper Rifles", maker: "Fairview Firearms", class: "Combat Sniper Rifle", caliber: ".338 Magnum", resolvable: true },
  { name: "Fortune & Son Laird 350", category: "Sniper Rifles", maker: "Fortune & Son", class: "Sporting Sniper Rifle", caliber: "6.5mm", resolvable: true },
  { name: "Shrewsbury SM-69", category: "Sniper Rifles", maker: "Shrewsbury", class: "Hunting Sniper Rifle", caliber: "7.62×51mm", resolvable: true },
  { name: "Shrewsbury SMS-01", category: "Sniper Rifles", maker: "Shrewsbury", class: "Advanced Sniper Rifle", caliber: "7.62×51mm", resolvable: true },
  { name: "AdB M350", category: "Machine Guns", maker: "Armurerie de Belgique", class: "Combat Machine Gun", caliber: "5.56×45mm", resolvable: true },
  { name: "Goodwin LMG 6", category: "Machine Guns", maker: "Goodwin", class: "Assault Machine Gun", caliber: "7.62×51mm", resolvable: true },
  { name: "Deever Tech GLR40", category: "Launchers", maker: "Deever Tech", class: "Rotary Grenade Launcher", caliber: "40mm Grenade", resolvable: true },
  { name: "Hauners H-AT", category: "Launchers", maker: "Hauners Industries", class: "Rocket Launcher", caliber: "66mm Rocket", resolvable: true },
  { name: "Hillinger Boomer", category: "Launchers", maker: "Hillinger", class: "Compact Grenade Launcher", caliber: "40mm Grenade", resolvable: true },
  { name: "Arras Bullhead", category: "Special Guns", maker: "Arras", class: null, caliber: null, resolvable: true },
  { name: "Arras Flasher", category: "Special Guns", maker: "Arras", class: null, caliber: null, resolvable: true },
  { name: "Coil Shocker", category: "Special Guns", maker: "Coil", class: null, caliber: null, resolvable: true },
  { name: "Flash Grenade", category: "Throwables", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Frag Grenade", category: "Throwables", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Molotov", category: "Throwables", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Sticky Bomb", category: "Throwables", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Bushcraft Knife", category: "Knives & Blades", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Chef's Knife", category: "Knives & Blades", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Cleaver", category: "Knives & Blades", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Combat Knife", category: "Knives & Blades", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Diving Knife", category: "Knives & Blades", maker: null, class: null, caliber: null, resolvable: true },
  { name: "EDC Knife", category: "Knives & Blades", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Fillet Knife", category: "Knives & Blades", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Hunting Knife", category: "Knives & Blades", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Machete", category: "Knives & Blades", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Survival Knife", category: "Knives & Blades", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Switchblade", category: "Knives & Blades", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Vegetable Knife", category: "Knives & Blades", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Aluminum Bat", category: "Bats, Clubs & Tools", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Baseball Bat", category: "Bats, Clubs & Tools", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Baton", category: "Bats, Clubs & Tools", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Brass Knuckles", category: "Bats, Clubs & Tools", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Claw Hammer", category: "Bats, Clubs & Tools", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Claw Hammer #2", category: "Bats, Clubs & Tools", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Claw Hammer #3", category: "Bats, Clubs & Tools", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Club Hammer", category: "Bats, Clubs & Tools", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Crowbar", category: "Bats, Clubs & Tools", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Mallet", category: "Bats, Clubs & Tools", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Pipe", category: "Bats, Clubs & Tools", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Pipe Wrench", category: "Bats, Clubs & Tools", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Pipe Wrench #2", category: "Bats, Clubs & Tools", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Pool Cue", category: "Bats, Clubs & Tools", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Shovel", category: "Bats, Clubs & Tools", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Shovel #2", category: "Bats, Clubs & Tools", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Shovel #3", category: "Bats, Clubs & Tools", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Sledgehammer", category: "Bats, Clubs & Tools", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Spade", category: "Bats, Clubs & Tools", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Torque Wrench", category: "Bats, Clubs & Tools", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Wrench", category: "Bats, Clubs & Tools", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Wrench #2", category: "Bats, Clubs & Tools", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Basketball", category: "Sports & Toys", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Easter Egg", category: "Sports & Toys", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Football", category: "Sports & Toys", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Golf Club (Driver)", category: "Sports & Toys", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Golf Club (Iron)", category: "Sports & Toys", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Golf Club (Mini Putter)", category: "Sports & Toys", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Golf Club (Putter)", category: "Sports & Toys", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Golf Club (Wedge)", category: "Sports & Toys", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Mini Football", category: "Sports & Toys", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Tennis Racket", category: "Sports & Toys", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Volleyball", category: "Sports & Toys", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Wheee Disc", category: "Sports & Toys", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Binoculars", category: "Gadgets", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Binoculars #2", category: "Gadgets", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Camera", category: "Gadgets", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Fishing Rod", category: "Gadgets", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Flashlight", category: "Gadgets", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Gas Can", category: "Gadgets", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Metal Detector", category: "Gadgets", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Assault Rifle (Story Version)", category: "Story & NPC Versions", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Hauners H-AT (Story Version)", category: "Story & NPC Versions", maker: "Hauners Industries", class: "Rocket Launcher", caliber: "66mm Rocket", resolvable: true },
  { name: "Pistol (Story Version)", category: "Story & NPC Versions", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Shotgun (Story Version)", category: "Story & NPC Versions", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Unarmed Variant 1", category: "Hidden & Unused", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Unarmed Variant 2", category: "Hidden & Unused", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Unarmed Variant 3", category: "Hidden & Unused", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Unarmed Variant 4", category: "Hidden & Unused", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Unarmed Variant 5", category: "Hidden & Unused", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Unarmed Variant 6", category: "Hidden & Unused", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Unarmed Variant 7", category: "Hidden & Unused", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Unarmed Variant 8", category: "Hidden & Unused", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Unarmed Variant 9", category: "Hidden & Unused", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Unarmed Variant 10", category: "Hidden & Unused", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Unarmed Variant 11", category: "Hidden & Unused", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Unarmed Variant 12", category: "Hidden & Unused", maker: null, class: null, caliber: null, resolvable: true },
  { name: "Unnamed Throwable", category: "Hidden & Unused", maker: null, class: null, caliber: null, resolvable: true },
  { name: "The Silver 1922", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Brainwasher 1922", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Brian's 1922", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Deadringer 1922", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Martha's 1922", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Money Bag 1922", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Monty's 1922", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Raul's 1922", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Russo's 1922", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Black Eagle Import Kalinga .50", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Convict Kalinga .50", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Gil's Kalinga .50", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Sand Storm ES9", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Duval Signature ES9", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Quarter Mile ES9", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "The Guardian ES18", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Nite Raptor K17", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Caminos Signature K17", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "DWNPLY's K17", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "EJ's K17", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "PTT Youngin$ K17", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "San4San K17", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Dumpster K17 MCD", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Stoner K17 MCD", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Rogue Alpha DRX", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "The Patriarch DRX", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Mahi Nipper .38", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Assassin Nipper .38", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Low Point Nipper .38", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Turnt Nipper .38", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Zodiac Nipper .38", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Honky Tonk Mustang .357", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Couch Potato Mustang .357", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Jack Sheepe H&L .38", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Cargo H&L .38", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Donnie's H&L .38", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Lyle's H&L .38", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Ride Free H&L .38", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Kingfishers Akulus", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Swamp Bait Akulus", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Iron & Oak WCR1", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Spangled Vatra", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Chronic Vatra", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Double Cross Vatra", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Kolt & Associates Vatra", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Pocketblast DSG", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Eris Fresh DSG", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Dazzler DW-9", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Furry DW-9", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Crabshack VF5", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Guardia Brothers VF5", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Midlife Crisis VF5", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Scrapper VF5C", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Moneymaker W-10", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Bae-Luxe's W-10", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Chromium W-10", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Little Friend W-10", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Roxy's W-10", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Tyrone's W-10", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Neon Sunset Type 9", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Conspiracist Type 9", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Marabunta Grande Type 9", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Guardia Brothers FRA", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Star Spangled 556", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Clunker 556", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Cockroach Xtreme 556", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Cold War 556", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "GRX 556", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Kolt & Associates 556", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Raul's CQB 556", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Raul's Heist 556", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Vice City Heathen", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Kingpin Heathen", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Little Cuba Hind", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Nightmare KZ-59", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Drug Mule KZ-59", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "La Polilla Negra KZ-59", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Marabunta Grande KZ-59", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Pete's KZ-59", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "San4San KZ-59", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "La Polilla Negra VF-G1", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Mossy Mediator", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Black Eagle Import M306 TMR", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Shack Attack W-14", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Copperheads W-14", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Kingfishers W-22", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Redneck W-22", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Basher Gorse 425", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "San4San Gorse 425", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Smuggler Gorse 425", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Watcher Pro Moreland 850", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "CPD Moreland 850", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Gutterball Moreland 850", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Nitepower AZ1200", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Bruiser Super400", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Hostile Super400", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Throttler Verro", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Hellspawn Comshot 12", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Unpacked Comshot 12", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Final Chapter KVGA-12", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Woodhatch Longshot", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Final Chapter Shortstraw", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Darknite Drifter", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Dirty Drifter", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Backdoor Hobo", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Marabunta Grande Hobo", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Island Poacher FF-50", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Internal Affairs FF-SR", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Fincredible Laird 350", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Hunter's Laird 350", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Kingfishers Laird 350", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Mister Mangrove Laird 350", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Twin's Laird 350", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Firebreak SM-69", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Cruel Huntsman's SM-69", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "FIB SM-69", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Killtelligence SM-69", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Gun Nut SMS-01", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "IAA SMS-01", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Francisco's LMG 6", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Mercenary LMG 6", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Cursed Knife", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Donnie's Knife", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Tallaloko Knife", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Soldier's Combat Knife", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Explorer's Knife", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Shark Knife", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Bae-Luxe's Bat", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Buntosaurus Bat", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
  { name: "Candy Suxxx Bat", category: "Unique variants", maker: null, class: null, caliber: null, resolvable: false },
];

/**
 * Demo stand-in for the location picker — a representative 50-row slice of
 * the real bundled catalog (src-tauri/data/locations.txt, 1,899 rows after
 * the known-name filter — see `location_catalog.rs`'s module docs), covering
 * every category, an unregioned row, a few unpositioned rows, and one
 * `confirmed` row so the status badge and the muted "no position" row both
 * have something to show in demo mode. Not the full catalog: demo mode
 * doesn't need the real scale to exercise the picker's region/category
 * grouping, search, and status badge.
 */
export const LOCATION_CATALOG: LocationCatalogEntry[] = [
  { region: 'Leonida', raw_address: null, category: 'landmark', name: 'Fairyland Forest', x: null, y: null, status: 'Confirmed', source_id: 'gtadb:L534' },
  { region: 'Leonida', raw_address: null, category: 'landmark', name: 'Fountain of Youth', x: null, y: null, status: 'Approximate', source_id: 'gtadb:L834' },
  { region: 'Leonida', raw_address: null, category: 'landmark', name: 'Ancient Labyrinth', x: null, y: null, status: 'Approximate', source_id: 'gtadb:L889' },
  { region: 'Leonida', raw_address: null, category: 'landmark', name: 'Shooting Death Memorial', x: null, y: null, status: 'Approximate', source_id: 'gtadb:L891' },
  { region: null, raw_address: null, category: 'nature', name: 'Gulf of Leonida', x: -9832.097, y: 1219.093, status: 'Approximate', source_id: 'gtadb:L1556' },
  { region: null, raw_address: null, category: 'nature', name: 'Atlantic Ocean', x: 3147.430, y: 1206.829, status: 'Approximate', source_id: 'gtadb:L1557' },
  { region: null, raw_address: null, category: 'nature', name: 'Leonida Straits', x: -2609.004, y: -8000.000, status: 'Approximate', source_id: 'gtadb:L1558' },
  { region: 'Vice Beach', raw_address: null, category: 'business', name: 'Vice Regal Hotel', x: 1409.401, y: 2803.214, status: 'Approximate', source_id: 'gtadb:L1' },
  { region: 'Vice Beach', raw_address: null, category: 'business', name: 'Brandy Carmine', x: 1541.925, y: 2562.866, status: 'Approximate', source_id: 'gtadb:L3' },
  { region: 'Vice Beach', raw_address: null, category: 'business', name: 'The Wash Haus', x: 1721.990, y: 2185.971, status: 'Approximate', source_id: 'gtadb:L6' },
  { region: 'Vice Beach', raw_address: null, category: 'business', name: 'Albany Hotel', x: 1964.562, y: 1815.010, status: 'Approximate', source_id: 'gtadb:L13' },
  { region: 'Vice Beach', raw_address: null, category: 'business', name: 'Y Vice City', x: 1958.130, y: 1590.778, status: 'Approximate', source_id: 'gtadb:L16' },
  { region: 'Vice Beach', raw_address: null, category: 'business', name: 'Crystal Beach Club', x: 1985.050, y: 1361.326, status: 'Approximate', source_id: 'gtadb:L17' },
  { region: 'Vice Beach', raw_address: null, category: 'business', name: 'Sachem', x: 1953.452, y: 1283.345, status: 'Approximate', source_id: 'gtadb:L18' },
  { region: 'Vice Beach', raw_address: null, category: 'business', name: 'The Atoll', x: 1957.379, y: 1136.629, status: 'Approximate', source_id: 'gtadb:L20' },
  { region: 'Vice Beach', raw_address: null, category: 'business', name: 'Eden Grove', x: 1983.500, y: 1091.500, status: 'Approximate', source_id: 'gtadb:L21' },
  { region: 'Vice Beach', raw_address: null, category: 'business', name: 'Bayfront Heights', x: 2053.026, y: 1042.877, status: 'Approximate', source_id: 'gtadb:L22' },
  { region: 'Vice Beach', raw_address: null, category: 'business', name: 'Ocean Bay Apartments', x: 2038.199, y: 973.477, status: 'Approximate', source_id: 'gtadb:L24' },
  { region: 'Vice Beach', raw_address: null, category: 'business', name: 'Dominion Hotel', x: 2001.064, y: 908.153, status: 'Approximate', source_id: 'gtadb:L25' },
  { region: 'Vice Beach', raw_address: null, category: 'landmark', name: 'Aichi', x: 1491.645, y: 2633.302, status: 'Approximate', source_id: 'gtadb:L2' },
  { region: 'Vice Beach', raw_address: null, category: 'landmark', name: 'Crimson Palms Condominiums', x: 1621.892, y: 2511.364, status: 'Approximate', source_id: 'gtadb:L4' },
  { region: 'Vice Beach', raw_address: null, category: 'landmark', name: 'Maison Estaque', x: 1673.935, y: 2402.762, status: 'Approximate', source_id: 'gtadb:L5' },
  { region: 'Vice Beach', raw_address: null, category: 'landmark', name: 'Jiā', x: 1763.611, y: 2161.094, status: 'Approximate', source_id: 'gtadb:L7' },
  { region: 'Vice Beach', raw_address: null, category: 'landmark', name: 'The Azure', x: 1801.152, y: 2120.779, status: 'Approximate', source_id: 'gtadb:L8' },
  { region: 'Vice Beach', raw_address: null, category: 'landmark', name: 'The Zaffre', x: 1850.584, y: 2053.782, status: 'Approximate', source_id: 'gtadb:L9' },
  { region: 'Vice Beach', raw_address: null, category: 'landmark', name: 'La Vilette', x: 1878.993, y: 1935.639, status: 'Approximate', source_id: 'gtadb:L10' },
  { region: 'Vice Beach', raw_address: null, category: 'landmark', name: 'Lampedusa', x: 1979.455, y: 1926.542, status: 'Approximate', source_id: 'gtadb:L11' },
  { region: 'Vice Beach', raw_address: null, category: 'landmark', name: 'The Egret Hotel', x: 1871.224, y: 1804.372, status: 'Approximate', source_id: 'gtadb:L12' },
  { region: 'Vice Beach', raw_address: null, category: 'landmark', name: 'Amphitrite Apartments', x: 1881.531, y: 1752.911, status: 'Approximate', source_id: 'gtadb:L14' },
  { region: 'Vice Beach', raw_address: null, category: 'landmark', name: 'Elliott Design Museum', x: 2009.990, y: 605.279, status: 'Approximate', source_id: 'gtadb:L38' },
  { region: 'Vice Beach', raw_address: null, category: 'landmark', name: 'The Banana Hole', x: 1924.173, y: 492.477, status: 'Approximate', source_id: 'gtadb:L43' },
  { region: 'Vice Beach', raw_address: null, category: 'transport', name: 'Vice Beach Marina', x: 1356.691, y: -111.860, status: 'Approximate', source_id: 'gtadb:L120' },
  { region: 'Belville', raw_address: null, category: 'transport', name: 'Parking Lot', x: -787.453, y: 2824.786, status: 'Approximate', source_id: 'gtadb:L166' },
  { region: 'Vice City', raw_address: null, category: 'transport', name: 'Fleeca Field Metro Station', x: -1531.508, y: 1178.140, status: 'Approximate', source_id: 'gtadb:L197' },
  { region: 'Vice City International Airport', raw_address: null, category: 'transport', name: 'Autograph Hangar 2', x: -2508.094, y: -92.242, status: 'Approximate', source_id: 'gtadb:L216' },
  { region: 'Vice City', raw_address: null, category: 'transport', name: 'VCIA Metro Mover Station', x: -1555.352, y: -291.018, status: 'Approximate', source_id: 'gtadb:L218' },
  { region: 'Mariana County', raw_address: null, category: 'transport', name: '"Stiltsville Bridge"', x: -645.932, y: -3249.656, status: 'Approximate', source_id: 'gtadb:L255' },
  { region: 'Port Gellhorn', raw_address: null, category: 'transport', name: 'Bridge', x: -5887.650, y: 4875.358, status: 'Approximate', source_id: 'gtadb:L312' },
  { region: 'Port Gellhorn', raw_address: null, category: 'transport', name: 'Bocamar Bridge', x: -6729.364, y: 4563.281, status: 'Approximate', source_id: 'gtadb:L317' },
  { region: 'Key Lento', raw_address: null, category: 'transport', name: 'Brian\'s Boat Works & Marina', x: -2538.588, y: -5858.323, status: 'Approximate', source_id: 'gtadb:L326' },
  { region: 'Vice City International Airport', raw_address: null, category: 'transport', name: 'VCIA Control Tower', x: -2382.898, y: -775.312, status: 'Approximate', source_id: 'gtadb:L345' },
  { region: 'Rialto Islands', raw_address: null, category: 'transport', name: 'Rivo Bridge', x: -106.518, y: 1067.134, status: 'Approximate', source_id: 'gtadb:L422' },
  { region: 'Vice City', raw_address: null, category: 'transport', name: 'Port Vice City Tunnel', x: 284.685, y: 246.495, status: 'Approximate', source_id: 'gtadb:L432' },
  { region: 'Mariana County', raw_address: null, category: 'nature', name: 'Sunrise RV Park', x: -3476.746, y: -4496.519, status: 'Approximate', source_id: 'gtadb:L265' },
  { region: 'Vice City', raw_address: null, category: 'nature', name: 'Three Toe Lake', x: -3935.822, y: -360.464, status: 'Approximate', source_id: 'gtadb:L346' },
  { region: 'Kelly County', raw_address: null, category: 'nature', name: '"Mount Waffles"', x: -5263.354, y: 5578.976, status: 'Approximate', source_id: 'gtadb:L528' },
  { region: 'Kelly County', raw_address: null, category: 'nature', name: '"Mount Mountain"', x: -4476.206, y: 5312.783, status: 'Approximate', source_id: 'gtadb:L529' },
  { region: 'Lummox County', raw_address: null, category: 'nature', name: 'Mount Kalaga', x: -3430.483, y: 6370.646, status: 'Approximate', source_id: 'gtadb:L530' },
  { region: 'Kelly County', raw_address: null, category: 'nature', name: '"Easy Hill"', x: -5691.913, y: 3966.924, status: 'Approximate', source_id: 'gtadb:L532' },
  { region: 'Vice City', raw_address: null, category: 'nature', name: 'Vice City River', x: -1265.606, y: -224.026, status: 'Approximate', source_id: 'gtadb:L634' },
];

export const ADAPTERS: AdapterRow[] = [
  { index: 0, name: 'NVIDIA GeForce RTX 4080', dedicated_vram_mb: 16384 },
  { index: 1, name: 'AMD Radeon(TM) Graphics', dedicated_vram_mb: 0 },
];

/**
 * Synthesizes a plausible-looking route for the demo's one scouted scene —
 * the demo has no real position sampler to have recorded these from, but
 * the "Drivable route" path diagram needs *something* to render. A loose
 * oval loop, walked at an even pace, with each point's heading set to the
 * loop's own direction of travel at that point (not a fixed value), so the
 * diagram's direction ticks read as a coherent route rather than noise.
 */
function demoRouteWaypoints(count: number): RouteWaypointRow[] {
  const centerX = 1200;
  const centerY = -2300;
  const radiusX = 800;
  const radiusY = 500;
  const points: RouteWaypointRow[] = [];
  for (let i = 0; i < count; i++) {
    const theta = (i / count) * Math.PI * 2;
    // Direction of travel as theta increases, converted into this app's
    // heading convention (0° = world +Y, clockwise) — see
    // `waypoint-path-diagram.tsx`'s own tick-direction doc comment for why.
    const headingDeg = ((-theta * 180) / Math.PI + 360) % 360;
    points.push({
      x: centerX + radiusX * Math.cos(theta),
      y: centerY + radiusY * Math.sin(theta),
      z: 10 + Math.sin(theta * 2) * 3,
      heading_deg: headingDeg,
    });
  }
  return points;
}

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
    waypoints: [],
    cam_waypoint_count: 0,
    on_foot: false,
    needs_heights: false,
    vehicle_needs_kerosene: false,
    scene_state: {
      x: 1234.5,
      y: -2345.6,
      z: 12.3,
      heading: 1.57,
      location_catalog_id: null,
      weather: 'CLOUDY',
      weather_frozen: true,
      clear_wanted_level: true,
      captured_wanted_level: 2,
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
    waypoints: demoRouteWaypoints(42),
    cam_waypoint_count: 0,
    on_foot: false,
    needs_heights: false,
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
    waypoints: [],
    cam_waypoint_count: 0,
    on_foot: false,
    needs_heights: false,
    vehicle_needs_kerosene: false,
    scene_state: {
      x: -812.4,
      y: 3456.7,
      z: 8.9,
      heading: 4.71,
      location_catalog_id: null,
      weather: 'EXTRA_SKY',
      weather_frozen: true,
      clear_wanted_level: false,
      captured_wanted_level: null,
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
    waypoints: [],
    cam_waypoint_count: 0,
    on_foot: false,
    needs_heights: false,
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
    about: "Brightness of the HUD, the game's menus and the performance and settings overlays in HDR, in nits. The default is 150.",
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
    about: 'Sharpening strength for the upscaled picture (off to 1.0): RCAS or NIS with DLSS and FSR, CAS with DLSS only.',
    page: 'picture',
    choices: SHARPENING_CHOICES,
    when: { kind: 'now', reason: null },
    env: 'LARP_SHARPENING',
  },
  {
    key: 'upscaler_sharpener',
    label: 'Sharpening filter',
    about: 'RCAS (default) or NIS with DLSS and FSR. CAS requires DLSS. Switches live.',
    page: 'picture',
    choices: [
      { text: 'rcas', value: 0 },
      { text: 'cas', value: 1 },
      { text: 'nis', value: 2 },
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
    about: "Streamed textures one or two levels coarser than the title asks for, at every distance: each level down takes about three quarters off the nearest textures' memory on the card. For a card whose memory fills (the VRAM row of the performance overlay).",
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
    about: 'Resize the performance overlay and its text. Large sizes shrink to fit the screen.',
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
const DEMO_SOURCE_URL = 'https://git.gtahub.st/mr.undead/vodka-continued/raw/branch/main/crates/larp-game/src/settings.rs';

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
/** What a problem report looks like, cut short. */
export const PROBLEM_REPORT = `VIceBench 0.9.0 problem report
2026-12-25 21:40 -05:00
Windows:  Windows 11 (26100)
CPU:      AMD Ryzen 7 7800X3D 8-Core Processor (8 cores)
Memory:   32 GB
Graphics: NVIDIA GeForce RTX 4080 (16 GB), driver 32.0.15.9000

== Setup check ==
Good     Layer: VODKA Continued, in C:\\Games\\VODKA
Warn     Plugins: Not installed. Benchmarks work, but scenes need them.
Bad      FrameTimes: Windows doesn't let this account record every frame yet.

== VIceBench's log ==
[2026-12-25T21:31:02-05:00] WARN [metrics] PresentMon exited. It said: access denied

== VIceBench's settings ==
{
  "output_dir": "benchmark-runs",
  "vodka_root": "C:\\\\Users\\\\[user]\\\\Games\\\\VODKA"
}
`;
