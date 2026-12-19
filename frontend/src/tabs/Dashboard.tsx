/**
 * The Dashboard tab: the live benchmark surface. Ports the egui
 * `ui/dashboard.rs` behavior onto the mockup's markup — detection/runner
 * metabar, scene + run controls with the checkpoint-confirm and reference-
 * suite rows, the hardware metabar, four stat tiles with sparklines, the
 * frame-time graph, and the hitch timeline. Only existing globals.css
 * classes; no native <select>.
 */
import { useCallback, useEffect, useMemo, useRef, useState, type ReactElement } from 'react';
import { api, type AppState } from '../lib/api';
import { fmtMmSs, mbToGb } from '../lib/format';
import { useStore } from '../state';
import { SparkToggle } from '../components/SparkToggle';
import { StatTile } from '../components/StatTile';
import { FrameGraph } from '../components/FrameGraph';
import { HitchTimeline } from '../components/HitchTimeline';
import { Pill } from '../components/Pill';
import { Dropdown, type DDOption } from '../components/Dropdown';
import { DonateLink } from '../components/DonateLink';

/** Hover tips carried over from the egui UI (dashboard.rs / mockup). */
const RUNNER_TIP =
  'Active benchmark runner — VODKA runs the title as its own game process; larp-more-better and LARPCity map it in-process into larp.exe. Switch with the Runner picker in the top bar.';
const HUD_TIP =
  'Opens a small always-on-top window with live FPS/frame-time/CPU, so you never have to alt-tab here to check progress.';
const LOW_1PCT_TIP =
  'The average frame rate of the slowest 1% of the most recent frames — a better stutter indicator than average FPS, since a high average can hide frequent dips. The whole-run figure lands in History once the run is saved.';
const CPU_TIP = 'Left: just the benchmarked process. Right: the whole system, all processes.';
const VRAM_TIP =
  'VRAM is the GPU memory in use, system-wide for the local memory segment (not strictly per-process) — treat it as an upper bound if anything else is using the GPU.';
const RAM_TIP =
  'System RAM is the total memory in use across the whole machine — browser, game, everything — not just ViceBench or the benchmarked process.';

/** A `.status-hero` with its dot toned good / warn / hollow-bad. */
function StatusHero({ label, tone }: { label: string; tone: 'good' | 'warn' | 'bad' }): ReactElement {
  const heroStyle = tone === 'good' ? undefined : { color: tone === 'warn' ? 'var(--warn)' : 'var(--bad)' };
  const dotStyle =
    tone === 'warn'
      ? { background: 'var(--warn)', boxShadow: '0 0 8px var(--warn)' }
      : tone === 'bad'
        ? { color: 'var(--bad)' }
        : undefined;
  return (
    <span className="status-hero" style={heroStyle}>
      <span className={tone === 'bad' ? 'dot sm hollow' : 'dot sm'} style={dotStyle} />
      <span>{label}</span>
    </span>
  );
}

export function Dashboard(): ReactElement | null {
  const { state, live, samples, hitches, sparkMode, detected, layerName, applyState, pushToast, setTab } =
    useStore();
  const [busy, setBusy] = useState(false);
  const busyRef = useRef(false);
  // Local edits for the run-card fields; `null` = not edited, so the server
  // value shows through. Committed on blur (duration clamps to 1..=60 min).
  const [durationMin, setDurationMin] = useState<number | null>(null);
  const [buildLabel, setBuildLabel] = useState<string | null>(null);
  const [driverLabel, setDriverLabel] = useState<string | null>(null);
  /** Which blur-commit field just landed — drives the brief "✓ saved" flash so
   * the silent background commit is visible. `null` = no flash pending. */
  const [savedFlash, setSavedFlash] = useState<'duration' | 'build' | 'driver' | null>(null);
  const flashTimer = useRef<number | null>(null);

  // Clear the flash timer on unmount so it can't fire against a torn-down
  // component; repeat flashes replace the pending timer instead of stacking.
  useEffect(() => {
    return () => {
      if (flashTimer.current !== null) window.clearTimeout(flashTimer.current);
    };
  }, []);

  const flashSaved = useCallback((field: 'duration' | 'build' | 'driver') => {
    setSavedFlash(field);
    if (flashTimer.current !== null) window.clearTimeout(flashTimer.current);
    flashTimer.current = window.setTimeout(() => setSavedFlash(null), 1600);
  }, []);

  /** Run one mutation command, then apply the fresh AppState it returns. */
  const run = useCallback(
    async (fn: () => Promise<AppState>) => {
      // Synchronous re-entry guard: the `busy` state lags a click by a render,
      // so a second click in the same frame would slip past it. The ref flips on
      // immediately, so only the first click proceeds.
      if (busyRef.current) return;
      busyRef.current = true;
      setBusy(true);
      try {
        applyState(await fn());
      } catch (err) {
        // Command-level `Err` rejects `invoke` and never reaches the telemetry
        // toast slot, so surface it here — otherwise the failure is silent.
        console.error('Dashboard command failed', err);
        pushToast(err instanceof Error ? err.message : String(err), 'Error');
      } finally {
        busyRef.current = false;
        setBusy(false);
      }
    },
    [applyState, pushToast],
  );

  /**
   * Run a background draft-commit (a run-card field's `onBlur`) WITHOUT
   * touching `busy`. Action buttons are disabled while `busy`, so if a
   * blur-commit went through `run` it would flip `busy` on, re-render the
   * buttons disabled, and swallow the very click that moved focus away from
   * the field (type a driver, click Start → the Start click is lost).
   * Draft-commits each set one independent field, so they never need the busy
   * gate; Tauri serializes them.
   *
   * Resolves `true` when the command landed, so the caller can drop its local
   * draft and let the fresh server value show through; `false` on failure keeps
   * the draft (and the error toast) so the user's edit isn't lost and a re-blur
   * can retry.
   */
  const commit = useCallback(
    async (fn: () => Promise<AppState>): Promise<boolean> => {
      try {
        applyState(await fn());
        return true;
      } catch (err) {
        console.error('Dashboard commit failed', err);
        pushToast(err instanceof Error ? err.message : String(err), 'Error');
        return false;
      }
    },
    [applyState, pushToast],
  );

  // ── Stat-tile series (from the rolling buffer) ─────────────────────────
  // Memoized: the dashboard re-renders on every live batch (10 Hz), but these
  // only need to be rebuilt when the underlying samples/hitches actually
  // change — not on every unrelated re-render (e.g. a busy/draft state flip).
  const fpsSeries = useMemo(() => samples.map(s => s.fps), [samples]);
  const cpuSeries = useMemo(() => samples.map(s => s.cpu_process_percent), [samples]);
  const vramSeries = useMemo(() => samples.map(s => s.vram_used_mb), [samples]);
  const ramSeries = useMemo(() => samples.map(s => s.ram_system_used_mb), [samples]);

  // 1% low: mean of the lowest max(1, ceil(n*0.01)) fps values (egui math).
  // Computed over the rolling ≤600-sample buffer (the live tile's data source),
  // so this is the RECENT window, not the whole run — the whole-run figure is
  // only available at run-end (Stats::compute → History). Hence the "(recent)"
  // label rather than "(session)".
  const low1pct = useMemo(() => {
    if (fpsSeries.length === 0) return 0;
    const sorted = [...fpsSeries].sort((a, b) => a - b);
    const n = Math.max(1, Math.ceil(sorted.length * 0.01));
    let sum = 0;
    for (let i = 0; i < n; i++) sum += sorted[i];
    return sum / n;
  }, [fpsSeries]);

  // Median frame time — the hitch severity baseline (0 when no samples).
  const median = useMemo(() => {
    if (samples.length === 0) return 0;
    const sorted = samples.map(s => s.frame_ms).sort((a, b) => a - b);
    const mid = sorted.length >> 1;
    return sorted.length % 2 === 1 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2;
  }, [samples]);

  // Severity split must match HitchTimeline: severe > 1.5×mult×median,
  // minor > mult×median (mult = the configured hitch multiplier). `state` may
  // still be null here (the hooks above must run unconditionally, before the
  // `state === null` early return below), so this falls back to the backend's
  // own default multiplier — its value is never shown in that case anyway.
  const mult = state?.config.hitch_multiplier ?? 2;
  const { minorCount, severeCount, worstMs } = useMemo(() => {
    let minor = 0;
    let severe = 0;
    let worst = 0;
    for (const h of hitches) {
      if (h.frame_ms > median * mult * 1.5) severe++;
      else if (h.frame_ms > median * mult) minor++;
      if (h.frame_ms > worst) worst = h.frame_ms;
    }
    return { minorCount: minor, severeCount: severe, worstMs: worst };
  }, [hitches, median, mult]);

  if (state === null) return null;

  const runStatus = live?.run ?? state.run;
  const checkpointPending = live?.checkpoint_pending ?? state.checkpoint_pending;
  const autoApply = live?.auto_apply ?? state.auto_apply;
  // Non-null only while a verified checkpoint's settle window is counting down
  // (the auto-confirm path). Null = the manual "in position?" gate.
  const settleRemaining = live?.checkpoint_settle_remaining_s ?? state.checkpoint_settle_remaining_s;
  // Where a creator-settings relaunch is in its lifecycle, while one is in
  // flight (null otherwise). The two gap phases get a persistent banner
  // mirroring the backend toasts; 'Running' needs none — the run shows
  // normally.
  const creatorRelaunch = live?.creator_relaunch ?? state.creator_relaunch;
  const suite = live?.suite ?? state.suite;
  // The wire's SuiteStatus carries no kind field (deliberate — the completion
  // notify delivers the A/B verdict instead). Derive it for display: an active
  // suite whose current scene is the tagged A/B session's pinned scene is that
  // session's "Run N×" suite; anything else reads as the reference suite.
  const activeAb = state.active_ab;
  const activeAbTest =
    activeAb !== null ? state.ab_tests.find(t => t.id === activeAb.test_id) ?? null : null;
  const suiteIsAb =
    suite.active && activeAbTest !== null && suite.current_scene === activeAbTest.scene_name;
  const suiteLabel = suiteIsAb ? 'A/B suite' : 'Reference suite';
  // When the suite is an A/B suite, name the option whose runs are queued (the
  // arm the tag points at) so the row says WHICH arm is being run.
  const suiteArmName =
    suiteIsAb && activeAb !== null && activeAbTest !== null
      ? activeAbTest.arms.find(a => a.arm_id === activeAb.arm_id)?.label ?? activeAb.arm_id
      : null;
  const suiteHeading = suiteArmName !== null ? `${suiteLabel} — option ${suiteArmName}` : suiteLabel;
  const latest = live?.latest ?? null;

  const selectedScene = state.selected_scene === null ? null : state.scenes[state.selected_scene] ?? null;

  // The reference suite needs all three template scenes recorded under their
  // exact names — the backend refuses the queue otherwise (`queue_reference_suite`).
  // Mirror that refusal here so the button never looks clickable when it isn't,
  // and name what's missing instead of hiding it behind a toast.
  const missingScenes = state.templates.filter(t => !state.scenes.some(s => s.name === t.name));

  // ── Metabar values ─────────────────────────────────────────────────────
  const runnerValue =
    state.runner.options.find(o => o.id === state.runner.auto)?.display_name ?? '—';
  const sceneName = selectedScene?.name ?? null;
  // The layer the relaunch targets: the selected scene's own layer (what Start
  // pins to). Falls back to the runner in effect when the scene carries no
  // layer signal — then the relaunch is the same layer, and the banner reads
  // "Close VODKA — ViceBench will relaunch VODKA …".
  const relaunchLayer = selectedScene?.layer ?? null;
  const relaunchLayerName =
    relaunchLayer === null
      ? runnerValue
      : (state.runner.options.find(o => o.id === relaunchLayer)?.display_name ?? relaunchLayer);

  const sceneOptions: DDOption[] = [
    { value: '', label: 'None (Free Drive)' },
    ...state.scenes.map((s, i) => ({ value: String(i), label: s.name })),
  ];
  const sceneValue = state.selected_scene === null ? '' : String(state.selected_scene);

  const effDuration = durationMin ?? Math.round(state.config.benchmark_duration_s / 60);
  const effBuild = buildLabel ?? state.build_label;
  const effDriver = driverLabel ?? state.driver_label;

  const hw = state.hardware;
  const frameSource = state.frame_source;

  return (
    <>
      {/* ── Persistent input errors (mirrors the Scenes tab's banners) ──── */}
      {/* Scene replay runs from here during benchmarks, so a listener or
          playback failure has to be visible on this tab too — not just in
          Scenes, where the user may not be looking. */}
      {state.listener_error !== null && <div className="banner error">{state.listener_error}</div>}
      {state.playback_error !== null && <div className="banner error">{state.playback_error}</div>}

      {/* ── Detection / runner metabar ─────────────────────────────────── */}
      <div className="subbar metabar">
        <StatusHero
          label={detected ? 'settings.ini detected' : `No ${layerName} folder`}
          tone={detected ? 'good' : 'warn'}
        />
        <span className="meta-div" />
        <span className="spec runner-spec" title={RUNNER_TIP}>
          <span className="spec-k">Runner</span>
          <b className="runner-val">{runnerValue}</b>
        </span>
        {state.build_label !== '' && <span className="meta-fine">Build {state.build_label}</span>}
        {state.build_label !== '' && state.driver_label !== '' && <span className="meta-div" />}
        {state.driver_label !== '' && <span className="meta-fine">Driver {state.driver_label}</span>}
        <span className="spacer" />
        <SparkToggle />
        <span className={sceneName === null ? 'scene-chip' : 'scene-chip sel'}>
          <span className="dot hollow" />
          Scene: {sceneName ?? 'Not Selected'}
        </span>
      </div>

      {/* ── Scene / run controls ───────────────────────────────────────── */}
      <div className="card">
        <div className="row">
          <label className="field">
            Scene to replay
            <Dropdown
              value={sceneValue}
              options={sceneOptions}
              ariaLabel="Scene to replay"
              onChange={v => {
                const index = v === '' ? null : Number(v);
                void run(() => api.selectScene(index));
              }}
            />
          </label>
          <label className="field">
            Duration
            <span style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
              <input
                type="number"
                min={1}
                max={60}
                step={1}
                value={effDuration}
                style={{ width: 90, minWidth: 0 }}
                onChange={e => {
                  const raw = e.target.value.trim();
                  // An empty field means "no edit yet", not 0: `Number("")` is
                  // 0, which would snap the field to "0" and, on blur, commit
                  // 1 minute. Treat blank as "unset" and fall back to config.
                  const n = raw === '' ? null : Number(raw);
                  setDurationMin(n !== null && Number.isFinite(n) ? n : null);
                }}
                onBlur={() => {
                  // Only commit when the user actually typed something. Focusing
                  // and blurring without editing must not rewrite a duration that
                  // isn't a whole number of minutes — e.g. a 90 s config would
                  // round to 2 min here and silently commit 120 s.
                  if (durationMin === null) return;
                  const clamped = Math.min(60, Math.max(1, Math.round(durationMin)));
                  if (clamped * 60 !== state.config.benchmark_duration_s) {
                    // Drop the draft once it lands so the field tracks the server
                    // value again — a stale draft would otherwise shadow a later
                    // config refresh (a finished run / pending re-sync).
                    void commit(() => api.setBenchmarkDuration(clamped * 60)).then(ok => {
                      if (ok) {
                        setDurationMin(null);
                        flashSaved('duration');
                      }
                    });
                  }
                }}
              />
              <span className="muted">min</span>
              {savedFlash === 'duration' && <span className="save-flash">✓ saved</span>}
            </span>
          </label>
          <label className="field">
            Build tag
            <input
              type="text"
              placeholder="optional, e.g. v0.4.0"
              value={effBuild}
              style={{ width: 170, minWidth: 0 }}
              onChange={e => setBuildLabel(e.target.value)}
              onBlur={() => {
                if (effBuild !== state.build_label) {
                  // Drop the draft once it lands so the field tracks the server
                  // value again — a stale draft would otherwise shadow a later
                  // config refresh (a finished run / pending re-sync).
                  void commit(() => api.setBuildLabel(effBuild)).then(ok => {
                    if (ok) {
                      setBuildLabel(null);
                      flashSaved('build');
                    }
                  });
                }
              }}
            />
            {savedFlash === 'build' && <span className="save-flash">✓ saved</span>}
          </label>
          <label className="field">
            Driver
            <input
              type="text"
              placeholder="optional, e.g. GeForce 581.29"
              value={effDriver}
              style={{ width: 190, minWidth: 0 }}
              onChange={e => setDriverLabel(e.target.value)}
              onBlur={() => {
                if (effDriver !== state.driver_label) {
                  // Drop the draft once it lands so the field tracks the server
                  // value again — a stale draft would otherwise shadow a later
                  // config refresh (a finished run / pending re-sync).
                  void commit(() => api.setDriverLabel(effDriver)).then(ok => {
                    if (ok) {
                      setDriverLabel(null);
                      flashSaved('driver');
                    }
                  });
                }
              }}
            />
            {savedFlash === 'driver' && <span className="save-flash">✓ saved</span>}
          </label>
          <span className="spacer" />
          {runStatus !== null && (
            <span className="mono muted">
              {fmtMmSs(runStatus.elapsed_s)} / {fmtMmSs(runStatus.target_s)}
            </span>
          )}
          {runStatus === null && !checkpointPending && (
            <button
              type="button"
              className="btn primary"
              disabled={busy}
              onClick={() => {
                // The backend decides start-vs-arm-checkpoint from the scene.
                void run(() => api.requestStartBenchmark());
              }}
            >
              ▶ Start Benchmark
            </button>
          )}
          {runStatus !== null && (
            <button
              type="button"
              className="btn danger"
              disabled={busy}
              onClick={() => {
                void run(() => api.stopBenchmark());
              }}
            >
              ■ Stop
            </button>
          )}
          <button
            type="button"
            className="btn ghost"
            title={HUD_TIP}
            disabled={busy}
            onClick={() => {
              void run(() => api.toggleHud());
            }}
          >
            ⧉ HUD Overlay
          </button>
        </div>

        {/* ── Checkpoint confirm (per egui checkpoint_confirm_row) ──────── */}
        {checkpointPending && (
          <div className="banner warn" style={{ marginTop: 12 }}>
            <div style={{ flex: 1, minWidth: 0 }}>
              {autoApply !== null && (
                <div style={{ marginBottom: 6, color: autoApply.applied ? 'var(--good)' : undefined }}>
                  {autoApply.applied
                    ? 'Starting state applied automatically (position, weather, wanted level) — just double-check it landed right.'
                    : settleRemaining !== null
                      ? // Auto-confirm converged onto the settle path even though the
                        // apply failed — "set it up manually" would contradict the
                        // countdown, so say the run starts anyway.
                        `Couldn't auto-apply the starting state (${autoApply.error ?? 'unknown error'}) — the run starts automatically anyway; adjust the scene afterwards if it landed wrong.`
                      : `Couldn't auto-apply the starting state (${autoApply.error ?? 'unknown error'}) — set it up manually.`}
                </div>
              )}
              <div className="row">
                <span>
                  {suite.active
                    ? `${suiteHeading}, scene ${suite.total - suite.remaining} of ${suite.total} (${suite.current_scene ?? ''}): `
                    : ''}
                  {settleRemaining !== null
                    ? `Landed at ${selectedScene?.starting_checkpoint ?? ''} — starting in ${Math.max(1, Math.ceil(settleRemaining))}s…`
                    : `This scene expects you to start at: ${selectedScene?.starting_checkpoint ?? ''} — in position?`}
                </span>
                {settleRemaining !== null ? (
                  // Auto-confirm path: the run starts on its own when the settle
                  // window expires; Cancel backs out (and cancels the suite).
                  <button
                    type="button"
                    className="btn"
                    disabled={busy}
                    onClick={() => {
                      void run(() => (suite.active ? api.cancelSuite() : api.cancelCheckpoint()));
                    }}
                  >
                    {suite.active ? 'Cancel Suite' : 'Cancel'}
                  </button>
                ) : (
                  // Manual fallback: apply failed or nothing was attempted, so
                  // the person confirms (or cancels) themselves.
                  <>
                    <button
                      type="button"
                      className="btn primary"
                      disabled={busy}
                      onClick={() => {
                        void run(() => api.confirmCheckpoint());
                      }}
                    >
                      Yes, Start
                    </button>
                    <button
                      type="button"
                      className="btn"
                      disabled={busy}
                      onClick={() => {
                        void run(() => (suite.active ? api.cancelSuite() : api.cancelCheckpoint()));
                      }}
                    >
                      {suite.active ? 'Cancel Suite' : 'Cancel'}
                    </button>
                  </>
                )}
              </div>
            </div>
          </div>
        )}

        {/* ── Scene-layer relaunch gap (mirrors the backend toasts) ─────── */}
        {creatorRelaunch !== null && creatorRelaunch !== 'Running' && (
          <div className="banner warn" style={{ marginTop: 12 }}>
            <div style={{ flex: 1, minWidth: 0 }}>
              {creatorRelaunch === 'WaitGameClose'
                ? `Close ${runnerValue} — ViceBench will relaunch ${relaunchLayerName} for "${sceneName ?? 'the scene'}" as soon as it exits.`
                : `Relaunching ${relaunchLayerName} for "${sceneName ?? 'the scene'}" — the run starts as soon as the game is detected.`}
            </div>
            {/* Escape hatch: a relaunch that never attaches (failed or
                abandoned launch) would otherwise wedge the app until restart.
                Hidden while a suite is active — the suite row's Cancel Suite
                covers the same ground and owns the suite's relaunch too. */}
            {!suite.active && (
              <button
                type="button"
                className="btn"
                disabled={busy}
                onClick={() => {
                  void run(() => api.cancelRelaunch());
                }}
              >
                Cancel
              </button>
            )}
          </div>
        )}

        {/* ── Reference suite row ───────────────────────────────────────── */}
        {!checkpointPending && suite.active && (
          <div className="row" style={{ marginTop: 12 }}>
            <strong>
              {`${suiteHeading}: scene ${suite.total - suite.remaining} of ${suite.total} — running ${suite.current_scene ?? ''}`}
            </strong>
            <button
              type="button"
              className="btn danger"
              disabled={busy}
              onClick={() => {
                void run(() => api.cancelSuite());
              }}
            >
              Cancel Suite
            </button>
          </div>
        )}
        {!checkpointPending && !suite.active && runStatus === null && (
          <div className="row" style={{ marginTop: 12 }}>
            <button
              type="button"
              className="btn"
              disabled={busy}
              title={
                missingScenes.length > 0
                  ? 'Installs the bundled reference pack first if any scene is missing.'
                  : undefined
              }
              onClick={() => {
                void run(() => api.queueReferenceSuite());
              }}
            >
              Run Full Reference Suite ({suite.total} scenes)
            </button>
            {missingScenes.length > 0 ? (
              <span className="meta-fine">
                Not recorded yet: {missingScenes.map(t => t.name).join(', ')} — the suite installs the
                bundled reference pack first when you run it, and falls back to recording them by hand
                if the pack is empty.{' '}
                <button type="button" className="settings-link" onClick={() => setTab('scenes')}>
                  Record them
                </button>
              </span>
            ) : (
              <span className="meta-fine">
                Runs the three reference scenes (Fast Highway Driving → Mayhem → Crowded City Walkthrough)
                back to back; needs all three recorded under exactly those names.
              </span>
            )}
          </div>
        )}
      </div>

      {/* ── Hardware metabar ────────────────────────────────────────────── */}
      <div className="subbar metabar">
        <span className="spec">
          <span className="spec-k">CPU</span>
          {hw.cpu_name}
        </span>
        <span className="meta-div" />
        <span className="spec">
          <span className="spec-k">GPU</span>
          {hw.gpu_name} · {Math.round(hw.gpu_vram_total_mb / 1024)} GB
        </span>
        <span className="meta-div" />
        <span className="spec">
          <span className="spec-k">RAM</span>
          {Math.round(hw.ram_total_mb / 1024)} GB
        </span>
        <span className="spacer" />
        <StatusHero
          label={
            frameSource === 'PresentMon'
              ? 'PresentMon ready'
              : frameSource === 'WindowCaption'
                ? 'Window caption (coarse)'
                : 'Not attached'
          }
          tone={
            frameSource === 'PresentMon' ? 'good' : frameSource === 'WindowCaption' ? 'warn' : 'bad'
          }
        />
      </div>

      {/* ── Stat tiles ──────────────────────────────────────────────────── */}
      <div className="statgrid">
        <StatTile
          label="FPS"
          value={latest === null ? '—' : latest.fps.toFixed(1)}
          data={fpsSeries}
          mode={sparkMode}
        />
        <StatTile
          label="1% low (recent)"
          value={low1pct.toFixed(1)}
          data={fpsSeries}
          mode={sparkMode}
          title={LOW_1PCT_TIP}
        />
        <StatTile
          label="CPU (proc / sys)"
          value={
            latest === null
              ? '—'
              : `${latest.cpu_process_percent.toFixed(0)}% / ${latest.cpu_system_percent.toFixed(0)}%`
          }
          data={cpuSeries}
          mode={sparkMode}
          title={CPU_TIP}
        />
        <StatTile
          label="VRAM"
          value={latest === null ? '—' : mbToGb(latest.vram_used_mb).toFixed(1)}
          unit="GB"
          data={vramSeries}
          mode={sparkMode}
          title={VRAM_TIP}
        />
        <StatTile
          label="RAM"
          value={latest === null ? '—' : mbToGb(latest.ram_system_used_mb).toFixed(1)}
          unit="GB"
          data={ramSeries}
          mode={sparkMode}
          title={RAM_TIP}
        />
      </div>

      {/* ── Frame Time card ─────────────────────────────────────────────── */}
      <div className="card">
        <div className="row" style={{ marginBottom: 8 }}>
          <h3 style={{ margin: 0 }}>Frame Time</h3>
          <span className="muted mono" style={{ fontSize: '11.5px' }}>
            last {samples.length} samples · ms
          </span>
        </div>
        <FrameGraph samples={samples} mode={sparkMode} />
      </div>

      {/* ── Hitches card ────────────────────────────────────────────────── */}
      <div className="card">
        <div className="row">
          <h3 style={{ margin: 0 }}>Hitches</h3>
          <Pill tone={hitches.length === 0 ? 'good' : 'default'}>{hitches.length} Flagged This Run</Pill>
          {minorCount > 0 && <Pill tone="warn">{minorCount} Minor</Pill>}
          {severeCount > 0 && <Pill tone="bad">{severeCount} Severe</Pill>}
          <span className="spacer" />
          {hitches.length > 0 && <span className="meta-fine">worst {worstMs.toFixed(1)} ms</span>}
        </div>
        <div style={{ marginTop: 10 }}>
          <HitchTimeline hitches={hitches} medianMs={median} multiplier={mult} />
        </div>
        <div className="row" style={{ marginTop: 6 }}>
          <div className="legend" style={{ marginTop: 0 }}>
            <span>
              <span className="sw" style={{ background: 'var(--warn)' }} />
              Minor · &gt;{mult}× Median
            </span>
            <span>
              <span className="sw" style={{ background: 'var(--bad)' }} />
              Severe · &gt;{(mult * 1.5).toFixed(1)}× Median
            </span>
          </div>
          <span className="spacer" />
          <span className="meta-fine">
            {median > 0
              ? `Flag above ${(median * mult).toFixed(1)} ms · ${mult}× Median ${median.toFixed(1)} ms`
              : ''}
          </span>
        </div>
      </div>

      {/* ── Footer ───────────────────────────────────────────────────── */}
      <div className="subbar">
        <span className="meta-fine">VIceBench is free — if it helps, fuel the next release.</span>
        <span className="spacer" />
        <DonateLink />
      </div>
    </>
  );
}