/**
 * Hover tips carried over from the egui UI (dashboard.rs / mockup), split out
 * of `Dashboard.tsx` so the sibling bar/card components can import them
 * without a circular dependency back into the tab file.
 */

export const HUD_TIP = 'A small window on top of the game with the frame rate, so you never have to switch here.';
export const LOW_1PCT_TIP =
  'The average frame rate of the slowest 1% of the most recent frames — a better stutter indicator than average FPS, since a high average can hide frequent dips. The whole-run figure lands in History once the run is saved.';
export const CPU_TIP = 'How busy the whole PC is, the game and everything else.';
export const VRAM_TIP = 'In use by everything on the PC, out of what the driver gives the game right now.';
export const GPU_TIP = 'How busy the graphics card is. NVIDIA cards only.';
