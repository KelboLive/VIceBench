import { StrictMode, useEffect, useState } from 'react'
import { createRoot } from 'react-dom/client'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { api } from './lib/api'
import { fmtClock } from './lib/format'
import type {
  HudConfig,
  HudTileId,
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
export const HUD_BASE_WIDTH = 220
export const HUD_BASE_HEIGHT = 228

/** Fallback appearance used until the first config lands (a fresh config or
 * a `hud-config` event). Mirrors `HudConfig::default()` in hud_config.rs —
 * exported and pinned by hud.test.ts (hand-mirrored backend constant). */
export const DEFAULT_HUD: HudConfig = {
  corner: 'TopLeft',
  opacity: 1,
  scale: 1,
  tiles: [
    { id: 'Fps', visible: true },
    { id: 'Frame', visible: true },
    { id: 'Cpu', visible: true },
    { id: 'Vram', visible: true },
    { id: 'Ram', visible: true },
    { id: 'Hitches', visible: true },
  ],
}

/** How each tile is rendered from the latest snapshot / run status. The
 * labels mirror the App-settings tile metadata (HUD_TILE_META). */
export function tileRender(id: HudTileId, latest: Snapshot | null, run: RunStatus | null): {
  label: string
  value: string
  tone?: 'good' | 'warn'
} {
  switch (id) {
    case 'Fps':
      return { label: 'FPS', value: (latest?.fps ?? 0).toFixed(1) }
    case 'Frame':
      return { label: 'Frame', value: `${(latest?.frame_ms ?? 0).toFixed(1)} ms` }
    case 'Cpu':
      return { label: 'CPU', value: `${Math.round(latest?.cpu_process_percent ?? 0)}%` }
    case 'Vram':
      return { label: 'VRAM', value: `${Math.round(latest?.vram_used_mb ?? 0)} MB` }
    case 'Ram':
      return { label: 'RAM', value: `${Math.round(latest?.ram_process_mb ?? 0)} MB` }
    case 'Hitches':
      return {
        label: 'Hitches',
        value: String(run?.hitch_count ?? 0),
        tone: (run?.hitch_count ?? 0) === 0 ? 'good' : 'warn',
      }
  }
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

  useEffect(() => {
    let cancelled = false
    let unlisten: (() => void) | undefined
    let unlistenClose: (() => void) | undefined
    let unlistenHudConfig: (() => void) | undefined

    listen<Telemetry>('telemetry', (event) => {
      if (!cancelled) setTelemetry(event.payload)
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
        }
      })
      .catch(() => {})

    return () => {
      cancelled = true
      if (unlisten) unlisten()
      if (unlistenClose) unlistenClose()
      if (unlistenHudConfig) unlistenHudConfig()
    }
  }, [])

  const run: RunStatus | null = telemetry?.run ?? null
  const latest: Snapshot | null = telemetry?.latest ?? null
  const recording: RecordingStatus | null = telemetry?.recording ?? null
  const attached = telemetry?.attached ?? seededAttached
  const isRecording = recording?.active ?? false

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
          <div className="hud-scene">{run.scene_name}</div>

          <div className="hud-grid">
            {visibleTiles.flatMap((tile) => {
              const t = tileRender(tile.id, latest, run)
              return [
                <span key={`${tile.id}-label`} className="hud-label">{t.label}</span>,
                <span
                  key={`${tile.id}-value`}
                  className={`hud-value ${t.tone === 'good' ? 'hud-good' : t.tone === 'warn' ? 'hud-warn' : ''}`}
                >
                  {t.value}
                </span>,
              ]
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
