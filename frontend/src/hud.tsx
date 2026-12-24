import { StrictMode, useEffect, useRef, useState } from 'react'
import { createRoot } from 'react-dom/client'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { api } from './lib/api'
import { fmtClock } from './lib/format'
import type {
  GraphicsConfig,
  HudConfig,
  HudTileId,
  PendingSummary,
  RecordingStatus,
  RunStatus,
  Snapshot,
  Telemetry,
} from './lib/api'
import './hud.css'

/** Base layout size (logical px) — must match the backend's HUD_BASE_* in
 * commands.rs; the window is resized to `base × scale` and this content is
 * CSS-scaled to match, so the two stay in lockstep. Exported and pinned by
 * hud.test.ts: these are a hand-mirrored copy of backend constants, so any
 * change here must be deliberate and reviewed on both sides. */
export const HUD_BASE_WIDTH = 232
export const HUD_BASE_HEIGHT = 346

/** Fallback appearance used until the first config lands (a fresh config or
 * a `hud-config` event). Mirrors `HudConfig::default()` in hud_config.rs —
 * exported and pinned by hud.test.ts (hand-mirrored backend constant). */
export const DEFAULT_HUD: HudConfig = {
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
}

/** How many frametime samples the hero graph keeps. The backend's metrics pump
 * runs at 10 Hz, so 60 samples is a ~6 s window of recent frames. */
const FRAME_GRAPH_LEN = 60

/** SVG user-space size of the frametime graph. The <svg> stretches to the
 * card width (preserveAspectRatio="none"), so these are just the coordinate
 * system the bars are computed in. */
const GRAPH_VIEW_W = 200
const GRAPH_VIEW_H = 56

/** How each tile is rendered from the latest snapshot / run status. The
 * labels mirror the App-settings tile metadata (HUD_TILE_META). The Freecam
 * tile is deliberately excluded — it's not a perf-snapshot reading, it has
 * its own two-tier (compact/expanded) render path below (freecamTileContent),
 * rendered outside the normal stat grid so it can show regardless of whether
 * a benchmark run is active. */
/** Rounds an NVIDIA GPU telemetry reading for display, or 'n/a' when that
 * field isn't available (no NVIDIA GPU, no NVML, or the query failed) — see
 * `gpu_telemetry::GpuTelemetry`. Mirrors the Vram tile's "n/a" treatment for
 * a degraded reading, just per-field instead of per-sample. */
function fmtGpuField(value: number | null, suffix: string): string {
  return value === null ? 'n/a' : `${Math.round(value)}${suffix}`
}

/** Shown on the GPU tile's row when either field is unavailable, so the
 * overlay says why it reads 'n/a' instead of looking like a broken tile. */
const GPU_UNAVAILABLE_TITLE = 'NVIDIA GPUs only — no NVML, a non-NVIDIA GPU, or the reading failed'

export function tileRender(
  id: Exclude<HudTileId, 'Freecam'>,
  latest: Snapshot | null,
  run: RunStatus | null,
): {
  label: string
  value: string
  tone?: 'good' | 'warn'
  /** Row tooltip — set only when the value needs explaining (e.g. an 'n/a'
   * reading), not on every tile. */
  title?: string
} {
  switch (id) {
    case 'Fps':
      return { label: 'FPS', value: (latest?.fps ?? 0).toFixed(1) }
    case 'Low1Pct':
      // Run-scoped, not snapshot-scoped: recomputed live every telemetry
      // tick from every sample the run has collected so far (see
      // RunStatus.low_1pct_fps's doc comment on the Rust side).
      return { label: '1% low', value: (run?.low_1pct_fps ?? 0).toFixed(1) }
    case 'Low01Pct':
      return { label: '0.1% low', value: (run?.low_0_1pct_fps ?? 0).toFixed(1) }
    case 'Frame':
      return { label: 'Frame', value: `${(latest?.frame_ms ?? 0).toFixed(1)} ms` }
    case 'Cpu':
      return { label: 'CPU', value: `${Math.round(latest?.cpu_process_percent ?? 0)}%` }
    case 'Vram':
      // A tick whose VRAM poll failed carries a degraded 0.0 — show it as a
      // warning instead of a plausible-looking reading.
      return latest && !latest.vram_valid
        ? { label: 'VRAM', value: 'n/a', tone: 'warn' }
        : { label: 'VRAM', value: `${Math.round(latest?.vram_used_mb ?? 0)} MB` }
    case 'Gpu': {
      // NVIDIA-only (see `gpu_telemetry.rs`) — utilization is the headline
      // figure here, with temperature alongside; either half degrades to
      // 'n/a' independently instead of a plausible-looking 0.
      const unavailable =
        latest === null || latest.gpu.util_percent === null || latest.gpu.temp_c === null
      return {
        label: 'GPU',
        value: latest
          ? `${fmtGpuField(latest.gpu.util_percent, '%')} / ${fmtGpuField(latest.gpu.temp_c, '°C')}`
          : 'n/a / n/a',
        title: unavailable ? GPU_UNAVAILABLE_TITLE : undefined,
      }
    }
    case 'Ram':
      return { label: 'RAM', value: `${Math.round(latest?.ram_process_mb ?? 0)} MB` }
    case 'Hitches':
      return {
        label: 'Stutters',
        value: String(run?.hitch_count ?? 0),
        tone: (run?.hitch_count ?? 0) === 0 ? 'good' : 'warn',
      }
  }
}

/** Stutter threshold for the frametime graph: the window mean plus two
 * standard deviations, so only frames genuinely ≥2σ slower than the recent
 * norm are flagged. Returns +∞ until there's enough data to judge (<3
 * samples), which flags nothing. Exported and pinned by hud.test.ts. */
export function stutterThreshold(samples: number[]): number {
  if (samples.length < 3) return Number.POSITIVE_INFINITY
  const mean = samples.reduce((sum, v) => sum + v, 0) / samples.length
  const variance = samples.reduce((sum, v) => sum + (v - mean) ** 2, 0) / samples.length
  return mean + 2 * Math.sqrt(variance)
}

interface FrametimeBar {
  x: number
  y: number
  w: number
  h: number
  /** True when this frame is slower than the stutter threshold. */
  stutter: boolean
}

/** Maps a rolling frametime window onto SVG bar geometry. The vertical scale
 * anchors on the median (a frame at 2.5× the median fills the graph) so a
 * single huge spike can't squash everything else; bars above the stutter
 * threshold are flagged to render in warn-orange. Exported and pinned by
 * hud.test.ts. */
export function frametimeBars(samples: number[], viewW: number, viewH: number): FrametimeBar[] {
  if (samples.length === 0) return []
  const threshold = stutterThreshold(samples)
  const sorted = [...samples].sort((a, b) => a - b)
  const median = sorted[Math.floor(sorted.length / 2)]
  const maxMs = Math.max(median * 2.5, 1)
  const n = samples.length
  const slot = viewW / n
  const bw = Math.max(1, slot - Math.min(1, slot * 0.25))
  const yOf = (v: number) => {
    const clamped = Math.min(Math.max(v, 0), maxMs)
    return viewH - (clamped / maxMs) * viewH
  }
  return samples.map((v, i) => {
    const y = yOf(v)
    return {
      x: i * slot + (slot - bw) / 2,
      y,
      w: bw,
      h: viewH - y,
      stutter: v > threshold,
    }
  })
}

/** Registry tokens that name an upscaler or frame generator ("off" is not
 * one). Shared by both pills' display mapping. */
const GENERATOR_TOKENS: Record<string, string> = { dlss: 'DLSS', fsr: 'FSR', xess: 'XeSS' }

/** Title-case a mode token: "ultra quality" → "Ultra Quality". DLSS at
 * native resolution is what everyone calls DLAA, so that one gets the name;
 * another upscaler's native mode is just "Native". */
function modeLabel(upscaler: string, mode: string): string {
  if (mode === 'native') return upscaler === 'DLSS' ? 'DLAA' : 'Native'
  return mode
    .split(' ')
    .map((w) => w.charAt(0).toUpperCase() + w.slice(1))
    .join(' ')
}

/** The two HUD graphics pills, ready to render — the display mapping from
 * raw settings.ini tokens (see [`GraphicsConfig`]) to what the pills show. */
export interface GraphicsPills {
  /** Pill 1 — upscaler name + mode chip. */
  upscaler: {
    /** True when an upscaler is configured — bright pill; false = muted. */
    active: boolean
    /** "DLSS" / "FSR" / "XeSS", or "No upscaling" when off or absent. */
    name: string
    /** The mode chip ("Quality", "DLAA", …), null when no mode is set. */
    mode: string | null
    /** The tooltip. */
    title: string
  }
  /** Pill 2 — frame-generation multiplier + generator chip. */
  frameGen: {
    /** True when frame generation is on — bright pill; false = muted. */
    active: boolean
    /** "2x" / "3x" / "4x", or "off" when off or absent. */
    multiplier: string
    /** The generator chip ("DLSS" / "FSR" / "XeSS"), null when absent or off. */
    generator: string | null
    /** The tooltip. */
    title: string
  }
}

/** Map the configured graphics onto the two pills. Absent or "off" keys are
 * the game's own defaults — the pills go muted instead of hiding, so the
 * overlay always says what it's NOT doing as well as what it is. Exported
 * and pinned by hud.test.ts. */
export function graphicsPills(g: GraphicsConfig | null): GraphicsPills {
  const upToken = g?.upscaler ?? null
  // ?? null is runtime defense: an unexpected token must not render "undefined".
  const upName = upToken !== null ? (GENERATOR_TOKENS[upToken] ?? null) : null
  const modeToken = g?.upscaler_mode ?? null
  const upscaler = {
    active: upName !== null,
    name: upName ?? 'No upscaling',
    mode: upName !== null && modeToken !== null ? modeLabel(upName, modeToken) : null,
    title:
      upName === null
        ? 'No upscaling configured — the game uses its own default'
        : modeToken !== null
          ? `${upName} upscaling at ${modeLabel(upName, modeToken)} mode`
          : `${upName} upscaling`,
  }

  const fgToken = g?.frame_generation ?? null
  const fgOn = fgToken !== null && fgToken !== 'off'
  const fgLabel = fgOn ? (fgToken ?? 'off') : 'off'
  const genToken = g?.frame_generator ?? null
  const genName = fgOn && genToken !== null ? (GENERATOR_TOKENS[genToken] ?? null) : null
  const frameGen = {
    active: fgOn,
    multiplier: fgLabel,
    generator: genName,
    title: fgOn
      ? genName !== null
        ? `Frame generation ${fgLabel}, generated by ${genName}`
        : `Frame generation ${fgLabel}`
      : 'Frame generation off',
  }

  return { upscaler, frameGen }
}

/** The 5 freecam-authoring hotkey labels the expanded Freecam tile legends —
 * seeded once from AppState on mount, same as the rest of this file's
 * one-shot seeding (hotkey labels rarely change mid-session). `null` means
 * that hotkey is unset, and is skipped in the legend rather than shown as an
 * empty binding. */
export interface FreecamHotkeyLabels {
  add: string | null
  undo: string | null
  legIncrease: string | null
  legDecrease: string | null
  detail: string | null
}

/** What the Freecam HUD tile shows, compact and (when expanded) in more
 * detail. `compact: null` means the tile renders nothing at all — there's no
 * freecam flythrough being authored, so it stays out of the way of an
 * ordinary benchmarking session. Exported and pinned by hud.test.ts. */
export interface FreecamTileContent {
  compact: string | null
  /** Extra lines shown only when the detail hotkey has expanded the tile;
   * null when there's nothing to expand into (mirrors `compact === null`). */
  expanded: string[] | null
}

/** Pure render logic for the Freecam tile — see FreecamTileContent. `ease` is
 * always the app-wide default (`AppConfig.freecam_ease`): the HUD has no way
 * to know a saved scene's own override before it's actually flying (and even
 * then the backend doesn't surface it back out), so the expanded line says
 * "(app default)" rather than implying a precision this doesn't have. */
export function freecamTileContent(
  pending: PendingSummary | null,
  ease: number,
  labels: FreecamHotkeyLabels,
  detailExpanded: boolean,
): FreecamTileContent {
  if (pending === null || pending.cam_waypoint_count === 0) return { compact: null, expanded: null }

  const count = pending.cam_waypoint_count
  const compact =
    count === 1
      ? '1 stop · add another to set pacing'
      : `${count} stops · last leg ${((pending.last_cam_waypoint_leg_ms ?? 0) / 1000).toFixed(1)}s`

  if (!detailExpanded) return { compact, expanded: null }

  const legend: string[] = []
  if (labels.add !== null) legend.push(`${labels.add}: add stop`)
  if (labels.undo !== null) legend.push(`${labels.undo}: undo`)
  if (labels.legIncrease !== null) legend.push(`${labels.legIncrease}: longer leg`)
  if (labels.legDecrease !== null) legend.push(`${labels.legDecrease}: shorter leg`)
  if (labels.detail !== null) legend.push(`${labels.detail}: more/less`)

  return { compact, expanded: [`Ease: ${ease.toFixed(2)} (app default)`, ...legend] }
}

function Hud() {
  const [telemetry, setTelemetry] = useState<Telemetry | null>(null)
  // Seed for the attached flag before the first telemetry batch lands (the
  // pump emits every 100 ms, so this only covers the first ~100 ms of life).
  const [seededAttached, setSeededAttached] = useState(false)
  // The overlay's appearance (corner/opacity/scale/tiles). Seeded from the
  // persisted config on mount and updated live by the "hud-config" event the
  // backend emits when app settings are saved while this window is open.
  const [hud, setHud] = useState<HudConfig>(DEFAULT_HUD)
  // Rolling frametime window for the hero graph, accumulated from each batch's
  // `new_samples`. Reset when the run changes (new scene, or sample_count goes
  // backwards = a fresh run) or when idle, so a new benchmark starts clean.
  const [frames, setFrames] = useState<number[]>([])
  const runKeyRef = useRef<{ scene: string; count: number } | null>(null)
  // Flipped by the "freecam-overlay-detail-toggle" hotkey event — a pure
  // display concern of this window alone, so unlike every other
  // freecam-authoring hotkey it's not routed through a command/AppState at
  // all (see telemetry.rs's doc comment on take_freecam_overlay_detail_toggle).
  const [detailExpanded, setDetailExpanded] = useState(false)
  // Seeded once on mount from AppState (see the getState().then below) —
  // hotkey labels and the app-wide ease default rarely change mid-session.
  const [freecamLabels, setFreecamLabels] = useState<FreecamHotkeyLabels>({
    add: null,
    undo: null,
    legIncrease: null,
    legDecrease: null,
    detail: null,
  })
  const [freecamEase, setFreecamEase] = useState(0.18)

  useEffect(() => {
    let cancelled = false
    let unlisten: (() => void) | undefined
    let unlistenClose: (() => void) | undefined
    let unlistenHudConfig: (() => void) | undefined
    let unlistenFreecamDetail: (() => void) | undefined

    listen<Telemetry>('telemetry', (event) => {
      const t = event.payload
      if (cancelled) return
      setTelemetry(t)

      const run = t.run
      if (run === null) {
        // Idle: drop the frametime window so the next run starts fresh.
        runKeyRef.current = null
        setFrames((prev) => (prev.length === 0 ? prev : []))
        return
      }
      const key = runKeyRef.current
      const freshRun =
        key === null || key.scene !== run.scene_name || run.sample_count < key.count
      runKeyRef.current = { scene: run.scene_name, count: run.sample_count }
      setFrames((prev) => {
        const base = freshRun ? [] : prev
        const next = base.concat(t.new_samples.map((s) => s.frame_ms))
        return next.length > FRAME_GRAPH_LEN ? next.slice(next.length - FRAME_GRAPH_LEN) : next
      })
    }).then((fn) => {
      // If the component already unmounted before the listener registered,
      // tear it down immediately so we never leak it.
      if (cancelled) {
        fn()
      } else {
        unlisten = fn
      }
    }).catch((err) => {
      // Only rejects outside the Tauri runtime (no event bridge); the
      // packaged app always resolves it. Log, don't leave it unhandled.
      console.error('ViceBench HUD: telemetry listen failed', err)
    })

    // Live appearance updates: the backend emits "hud-config" whenever app
    // settings are saved while this window is open (geometry is applied to
    // the window itself; tiles/opacity arrive through here).
    listen<HudConfig>('hud-config', (event) => {
      if (!cancelled) setHud(event.payload)
    }).then((fn) => {
      if (cancelled) {
        fn()
      } else {
        unlistenHudConfig = fn
      }
    }).catch((err) => {
      console.error('ViceBench HUD: hud-config listen failed', err)
    })

    // The Freecam tile's own detail toggle — flips local state directly,
    // no command call, no AppState involved (see the doc comment above).
    listen('freecam-overlay-detail-toggle', () => {
      if (!cancelled) setDetailExpanded((d) => !d)
    }).then((fn) => {
      if (cancelled) {
        fn()
      } else {
        unlistenFreecamDetail = fn
      }
    }).catch((err) => {
      console.error('ViceBench HUD: freecam-overlay-detail-toggle listen failed', err)
    })

    // Tell the backend when the window is dismissed through its own ✕ (the OS
    // title bar can't run a command otherwise), so `hud_enabled` never goes
    // stale. Fire-and-forget: the window is going away with this handler.
    getCurrentWindow()
      .onCloseRequested(() => {
        void api.hudClosed()
      })
      .then((fn) => {
        if (cancelled) {
          fn()
        } else {
          unlistenClose = fn
        }
      })
      .catch((err) => {
        console.error('ViceBench HUD: close-requested listen failed', err)
      })

    // Seed the attached flag AND the appearance from the app state so the HUD
    // doesn't flash "Game not attached" (or the default tiles) during the
    // first ~100 ms before telemetry lands. Non-blocking: if the fetch fails,
    // or resolves after the first batch, telemetry / hud-config overrides it.
    api
      .getState()
      .then((next) => {
        if (!cancelled) {
          setSeededAttached(next.attached)
          setHud(next.config.hud)
          setFreecamEase(next.config.freecam_ease)
          setFreecamLabels({
            add: next.cam_waypoint_hotkey_label,
            undo: next.undo_cam_waypoint_hotkey_label,
            legIncrease: next.cam_waypoint_leg_increase_hotkey_label,
            legDecrease: next.cam_waypoint_leg_decrease_hotkey_label,
            detail: next.freecam_overlay_detail_hotkey_label,
          })
        }
      })
      .catch(() => {})

    return () => {
      cancelled = true
      if (unlisten) unlisten()
      if (unlistenClose) unlistenClose()
      if (unlistenHudConfig) unlistenHudConfig()
      if (unlistenFreecamDetail) unlistenFreecamDetail()
    }
  }, [])

  const run: RunStatus | null = telemetry?.run ?? null
  const latest: Snapshot | null = telemetry?.latest ?? null
  const recording: RecordingStatus | null = telemetry?.recording ?? null
  const attached = telemetry?.attached ?? seededAttached
  const isRecording = recording?.active ?? false
  const pills = graphicsPills(telemetry?.graphics ?? null)

  const progressPct =
    run && run.target_s > 0
      ? Math.min(100, Math.max(0, (run.elapsed_s / run.target_s) * 100))
      : 0

  // Scale/opacity are CSS-side: the window is resized by the backend to
  // `base × scale`, so the content is scaled to fill it. The origin is the
  // top-left corner — the window's anchor — so scaling never shifts content
  // out from under the corner placement.
  const scale = Math.min(2, Math.max(0.5, hud.scale))
  const opacity = Math.min(1, Math.max(0.2, hud.opacity))
  const visibleTiles = hud.tiles.filter((t) => t.visible)
  // FPS is the hero headline, not a grid row — the grid shows the remaining
  // tiles. The hero number itself honours the FPS tile's visibility toggle.
  const fpsVisible = visibleTiles.some((t) => t.id === 'Fps')
  // Freecam isn't a perf-snapshot reading (see tileRender's doc comment) —
  // pulled out of the grid the same way Fps is pulled out for the hero line,
  // and rendered through its own two-tier compact/expanded path below.
  const freecamVisible = visibleTiles.some((t) => t.id === 'Freecam')
  const gridTiles = visibleTiles.filter(
    (t): t is { id: Exclude<HudTileId, 'Freecam'>; visible: boolean } => t.id !== 'Fps' && t.id !== 'Freecam',
  )
  const bars = frametimeBars(frames, GRAPH_VIEW_W, GRAPH_VIEW_H)
  const freecam = freecamVisible
    ? freecamTileContent(telemetry?.pending ?? null, freecamEase, freecamLabels, detailExpanded)
    : { compact: null, expanded: null }

  return (
    <div
      className="hud"
      style={{
        width: HUD_BASE_WIDTH,
        height: HUD_BASE_HEIGHT,
        transform: `scale(${scale})`,
        transformOrigin: 'top left',
        opacity,
      }}
    >
      {isRecording && recording && (
        <div className="hud-recording">
          <span className="hud-rec-dot" aria-hidden="true" />
          <span className="hud-rec-text">Recording… {fmtClock(recording.elapsed_s)}</span>
        </div>
      )}

      {run === null ? (
        <div className="hud-idle">
          {isRecording
            ? 'Capturing input — play the scene, then hit the hotkey again to stop.'
            : attached
              ? 'Waiting for a benchmark to start…'
              : 'Game not attached'}
        </div>
      ) : (
        <div className="hud-run">
          <div className="hud-status">
            <span className="hud-dot" aria-hidden="true" />
            <span className="hud-scene">{run.scene_name}</span>
          </div>

          {/* The configured graphics the game launches with — the upscaler +
              its mode, and frame generation + its generator. Muted pills say
              what's NOT configured; the tooltips carry the same reading. The
              whole row is hidden by the HUD card's graphics toggle. */}
          {hud.show_graphics && (
            <div className="hud-gfx-row">
              <span className={`hud-gfx${pills.upscaler.active ? '' : ' muted'}`} title={pills.upscaler.title}>
                <svg className="gfx-ico" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                  <path d="M12 2l2.3 7L21 11.3l-6.7 2.3L12 21l-2.3-7.4L3 11.3l6.7-2.3z" />
                </svg>
                <span className="gfx-up">{pills.upscaler.name}</span>
                {pills.upscaler.mode !== null && <span className="gfx-mode">{pills.upscaler.mode}</span>}
              </span>
              <span className={`hud-gfx fg${pills.frameGen.active ? '' : ' off'}`} title={pills.frameGen.title}>
                <span className="gfx-fg-label">FG</span>
                <span className="gfx-fg-num">{pills.frameGen.multiplier}</span>
                {pills.frameGen.generator !== null && <span className="gfx-fg-gen">{pills.frameGen.generator}</span>}
              </span>
            </div>
          )}

          <div className="hud-hero">
            {fpsVisible && (
              <div className="hud-fps-line">
                <span className="hud-fps-num">{(latest?.fps ?? 0).toFixed(1)}</span>
                <span className="hud-fps-unit">fps</span>
              </div>
            )}
            <div className="hud-graph">
              <svg
                className="hud-graph-svg"
                viewBox={`0 0 ${GRAPH_VIEW_W} ${GRAPH_VIEW_H}`}
                preserveAspectRatio="none"
                aria-hidden="true"
              >
                {bars.map((b, i) => (
                  <rect
                    key={i}
                    x={b.x}
                    y={b.y}
                    width={b.w}
                    height={b.h}
                    rx={0.8}
                    className={b.stutter ? 'hud-bar hud-bar-stutter' : 'hud-bar'}
                  />
                ))}
              </svg>
              <div className="hud-graph-cap">
                <span>frametime</span>
                <span className="hud-graph-cap-stutter">stutter</span>
              </div>
            </div>
          </div>

          <div className="hud-grid">
            {gridTiles.map((tile) => {
              const t = tileRender(tile.id, latest, run)
              return (
                <div key={tile.id} className="hud-row" title={t.title}>
                  <span className="hud-label">{t.label}</span>
                  <span
                    className={`hud-value ${t.tone === 'good' ? 'hud-good' : t.tone === 'warn' ? 'hud-warn' : ''}`}
                  >
                    {t.value}
                  </span>
                </div>
              )
            })}
          </div>

          <div className="hud-progress">
            <div className="hud-progress-track">
              <div className="hud-progress-fill" style={{ width: `${progressPct}%` }} />
            </div>
            <span className="hud-progress-label">
              {Math.round(run.elapsed_s)}s / {Math.round(run.target_s)}s
            </span>
          </div>
        </div>
      )}

      {/* Freecam-authoring status — rendered regardless of whether a
          benchmark run is active, since authoring (walking around adding
          waypoints) happens while idle. Renders nothing at all when no
          freecam flythrough is pending (see freecamTileContent). */}
      {freecam.compact !== null && (
        <div className="hud-freecam">
          <h4 className="hud-freecam-title">
            {/* Simplified camera glyph — inline SVG, same fill="currentColor"
                convention the graphics pills above already use (gfx-ico), so
                this standalone overlay window never needs an icon-font
                dependency. */}
            <svg className="hud-freecam-ico" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
              <path d="M9 4L7.5 6H5a2 2 0 0 0-2 2v10a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-2.5L15 4H9zm3 5a5 5 0 1 1 0 10 5 5 0 0 1 0-10zm0 2a3 3 0 1 0 0 6 3 3 0 0 0 0-6z" />
            </svg>
            Freecam
          </h4>
          <span className="hud-freecam-compact">{freecam.compact}</span>
          {freecam.expanded !== null && (
            <div className="hud-freecam-expanded">
              {freecam.expanded.map((line, i) => (
                <span key={i} className="hud-freecam-line">{line}</span>
              ))}
            </div>
          )}
        </div>
      )}
    </div>
  )
}

function render() {
  createRoot(document.getElementById('hud-root')!).render(
    <StrictMode>
      <Hud />
    </StrictMode>,
  )
}

// DEMO MODE — `?demo=1` installs the same fake backend as the main window
// (see demo.ts) so this HUD can be previewed and screenshotted with no game
// and no Tauri runtime; its telemetry pump drives the live-run state below.
// Dynamic-imported behind the check, so the production HUD bundle never
// pulls demo.ts in. The `typeof window` guard keeps this module importable
// outside a browser (vitest's node environment has no `window`); in the
// browser `window` is always defined, so the demo behavior is unchanged.
if (typeof window !== 'undefined' && new URLSearchParams(window.location.search).get('demo') === '1') {
  void import('./demo').then(({ installDemo }) => {
    installDemo()
    render()
  })
} else if (typeof document !== 'undefined') {
  // The `typeof document` guard keeps this module importable outside a
  // browser (vitest's node environment has no `document`); in the browser
  // `document` is always defined, so mounting is unchanged.
  render()
}