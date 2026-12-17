import { StrictMode, useEffect, useState } from 'react'
import { createRoot } from 'react-dom/client'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { api } from './lib/api'
import type { RecordingStatus, RunStatus, Snapshot, Telemetry } from './lib/api'
import './hud.css'

/** Format seconds as M:SS (seconds zero-padded), matching the egui HUD. */
function formatClock(elapsedS: number): string {
  const total = Math.max(0, Math.floor(elapsedS))
  const mins = Math.floor(total / 60)
  const secs = total % 60
  return `${mins}:${String(secs).padStart(2, '0')}`
}

function Hud() {
  const [telemetry, setTelemetry] = useState<Telemetry | null>(null)
  // Seed for the attached flag before the first telemetry batch lands (the
  // pump emits every 100 ms, so this only covers the first ~100 ms of life).
  const [seededAttached, setSeededAttached] = useState(false)

  useEffect(() => {
    let cancelled = false
    let unlisten: (() => void) | undefined
    let unlistenClose: (() => void) | undefined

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

    // Seed the attached flag from the app state so the HUD doesn't flash
    // "Game not attached" during the first ~100 ms before telemetry lands.
    // Non-blocking: if the fetch fails, or resolves after the first batch,
    // telemetry overrides the seed.
    api
      .getState()
      .then((next) => {
        if (!cancelled) setSeededAttached(next.attached)
      })
      .catch(() => {})

    return () => {
      cancelled = true
      if (unlisten) unlisten()
      if (unlistenClose) unlistenClose()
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

  return (
    <div className="hud">
      {isRecording && recording && (
        <div className="hud-recording">
          <span className="hud-rec-dot" aria-hidden="true" />
          <span className="hud-rec-text">Recording… {formatClock(recording.elapsed_s)}</span>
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
            <span className="hud-label">FPS</span>
            <span className="hud-value">{(latest?.fps ?? 0).toFixed(1)}</span>

            <span className="hud-label">Frame</span>
            <span className="hud-value">{(latest?.frame_ms ?? 0).toFixed(1)} ms</span>

            <span className="hud-label">CPU</span>
            <span className="hud-value">{Math.round(latest?.cpu_process_percent ?? 0)}%</span>

            <span className="hud-label">VRAM</span>
            <span className="hud-value">{Math.round(latest?.vram_used_mb ?? 0)} MB</span>

            <span className="hud-label">Hitches</span>
            <span className={`hud-value ${run.hitch_count === 0 ? 'hud-good' : 'hud-warn'}`}>
              {run.hitch_count}
            </span>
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
// pulls demo.ts in.
if (new URLSearchParams(window.location.search).get('demo') === '1') {
  void import('./demo').then(({ installDemo }) => {
    installDemo()
    render()
  })
} else {
  render()
}
