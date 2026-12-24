/**
 * Hover tips carried over from the egui UI (dashboard.rs / mockup), split out
 * of `Dashboard.tsx` so the sibling bar/card components can import them
 * without a circular dependency back into the tab file.
 */

export const RUNNER_TIP =
  'Active benchmark runner — the compatibility layer the game runs in. Auto-detect picks between VODKA, larp-more-better and LARPCity; pick an additional layer yourself. Switch with the Runner picker in the top bar.';
export const HUD_TIP =
  'Opens a small always-on-top window with live FPS/frame-time/CPU, so you never have to alt-tab here to check progress.';
export const LOW_1PCT_TIP =
  'The average frame rate of the slowest 1% of the most recent frames — a better stutter indicator than average FPS, since a high average can hide frequent dips. The whole-run figure lands in History once the run is saved.';
export const LOW_01PCT_TIP =
  'The average frame rate of the slowest 0.1% of the most recent frames — a sharper stutter indicator than the 1% low, since it isolates the rarest, worst dips rather than averaging across a wider slice. The whole-run figure lands in History once the run is saved.';
export const CPU_TIP = 'Left: just the benchmarked process. Right: the whole system, all processes.';
export const VRAM_TIP =
  'VRAM in use vs. the driver\'s current budget for the local memory segment, system-wide (not strictly per-process) — treat "used" as an upper bound if anything else is using the GPU. The budget isn\'t a hard cap: the driver can grant more under pressure, or claw it back for another process.';
/** Shown instead of VRAM_TIP once a snapshot has actually come back without a
 * real reading — states the reason up front rather than making the user
 * hover to learn the tile isn't broken, just unavailable. Mirrors
 * GPU_UNAVAILABLE_TIP's "no data yet" vs. "genuinely unavailable" split. */
export const VRAM_UNAVAILABLE_TIP =
  'VRAM monitoring is down — the DXGI adapter failed to open, or the last poll failed.';
export const RAM_TIP =
  'System RAM is the total memory in use across the whole machine — browser, game, everything — not just VIceBench or the benchmarked process.';
export const GPU_TIP =
  'NVIDIA-only GPU telemetry read through NVML — utilization, power draw, core/memory clock and temperature. Shows "n/a" without an NVIDIA GPU or driver, or if a reading failed.';
/** Shown instead of GPU_TIP once a snapshot has actually come back "n/a" —
 * states the reason up front rather than making the user hover to learn the
 * tile isn't broken, just unavailable on this machine. */
export const GPU_UNAVAILABLE_TIP =
  'NVIDIA GPUs only — no NVML, a non-NVIDIA GPU, or the reading failed.';

/** The weather conditions a run matrix (or a weather × settings matrix) can
 * vary — ids from the game's own weather list (the same ids a scene's
 * captured state carries, verified against the companion plugin's
 * `set_weather`) with display labels. Shared by the plain run-matrix picker
 * (`run-card.tsx`) and the weather-settings-matrix builder so both read from
 * one list — never invent a second weather-id list. Anything beyond
 * weather/repetitions (time of day / traffic) is aspirational — the plugin
 * has no command for either. */
export const MATRIX_WEATHER_OPTIONS = [
  { id: 'am_clear', label: 'Clear' },
  { id: 'am_sunny', label: 'Sunny' },
  { id: 'am_overcast', label: 'Overcast' },
  { id: 'am_rain', label: 'Rain' },
];
export const MATRIX_DEFAULT_WEATHERS = ['am_clear', 'am_rain'];
export const MATRIX_DEFAULT_REPETITIONS = 2;
export const MATRIX_MAX_REPETITIONS = 10;