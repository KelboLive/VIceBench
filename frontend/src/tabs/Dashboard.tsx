/**
 * The Dashboard tab: the live benchmark surface. Ports the egui
 * `ui/dashboard.rs` behavior onto the mockup's markup, tiered by how much a
 * glance should land on it:
 *
 * 1. The hero — scene, duration, live FPS/lows and the one primary Start
 *    (the tab's only solid accent-filled control).
 * 2. The detection/hardware status strips, then the stat tiles — still
 *    prominent, just not the thing.
 * 3. The frame-time graph and hitch timeline, at normal weight.
 * 4. "Automation" — the Part-A run-builder panel (repeat / settings sweep /
 *    weather × setting), quiet, dashed, collapsed by default; one click away
 *    rather than competing with Start.
 *
 * This file owns the tab's STATE: the command runner (shared hook), the
 * run-card draft fields
 * (duration/build/driver) with their blur-commit + "✓ saved" flash, the
 * run-builder-panel drafts (one scene shared by all three modes, plus each
 * mode's own draft), and the rolling-buffer series derivations (sparkline
 * series, 1% low, median frame time, hitch severity split). The bars/cards
 * live in `./dashboard/` so each one is a small presentational component
 * with explicit props:
 *
 * - `dashboard/meta.ts`              — hover tips carried over from egui
 * - `dashboard/status-hero.tsx`      — the toned status hero (shared by bars)
 * - `dashboard/detection-bar.tsx`    — detection / runner metabar
 * - `dashboard/hardware-bar.tsx`     — hardware metabar
 * - `dashboard/run-card.tsx`         — scene / run controls + checkpoint/suite rows
 * - `dashboard/stat-tiles.tsx`       — the stat-tile grid
 * - `dashboard/hitches-card.tsx`     — the hitches card
 * - `dashboard/run-builder-panel.tsx` — the "Build a run" automation panel
 *
 * The components render the same DOM the monolith produced, so the
 * behavior-based tests (DOM queries) stay green.
 */
import { useCallback, useEffect, useMemo, useRef, useState, type ReactElement } from 'react';
import { api } from '../lib/api';
import { useLive, useStore } from '../state';
import { liveBottleneckVerdict } from '../lib/bottleneck';
import { useCommandRunner } from '../lib/useCommandRunner';
import { useConfirmDialog } from '../lib/useConfirmDialog';
import { FrameGraph } from '../components/FrameGraph';
import { DonateLink } from '../components/DonateLink';
import { Disclosure } from '../components/Disclosure';
import { DetectionBar } from './dashboard/detection-bar';
import { HardwareBar } from './dashboard/hardware-bar';
import { RunCard } from './dashboard/run-card';
import { StatTiles } from './dashboard/stat-tiles';
import { HitchesCard } from './dashboard/hitches-card';
import { RunBuilderPanel, type BuilderMode, type QueueDraftEntry } from './dashboard/run-builder-panel';
import {
  MATRIX_WEATHER_OPTIONS,
  MATRIX_DEFAULT_WEATHERS,
  MATRIX_DEFAULT_REPETITIONS,
  MATRIX_MAX_REPETITIONS,
} from './dashboard/meta';

/** Above either threshold, "Start Queue" asks for a second confirmation
 * instead of starting immediately — a queue this size can tie up the
 * machine, unattended, for a long stretch. A normal queue (a handful of
 * scenes at a couple of reps each) stays well under both and starts at
 * once. Minutes are estimated from the current per-run duration setting
 * (`effDuration`) since every queued run shares it. */
const QUEUE_CONFIRM_RUN_THRESHOLD = 15;
const QUEUE_CONFIRM_MINUTES_THRESHOLD = 30;

export function Dashboard(): ReactElement | null {
  const { state, sparkMode, detected, layerName, setTab } = useStore();
  // The telemetry-driven slice lives in its own context, so this tab re-renders
  // on live batches without churning the command-driven tabs.
  const { live, samples, hitches } = useLive();
  // Busy-guarded command runner (shared hook — see lib/useCommandRunner).
  // `commit` is the ungated blur-commit path; it must not flip `busy`, or the
  // action buttons would re-render disabled and swallow the click that moved
  // focus away from the field.
  const { busy, run, commit } = useCommandRunner('Dashboard command', 'Dashboard commit');
  const { requestConfirm, confirmDialog } = useConfirmDialog();
  // Local edits for the run-card fields; `null` = not edited, so the server
  // value shows through. Committed on blur (duration clamps to 1..=60 min).
  const [durationMin, setDurationMin] = useState<number | null>(null);
  const [buildLabel, setBuildLabel] = useState<string | null>(null);
  const [driverLabel, setDriverLabel] = useState<string | null>(null);
  /** Which blur-commit field just landed — drives the brief "✓ saved" flash so
   * the silent background commit is visible. `null` = no flash pending. */
  const [savedFlash, setSavedFlash] = useState<'duration' | 'build' | 'driver' | null>(null);
  const flashTimer = useRef<number | null>(null);
  // Matrix-condition drafts: which weathers to vary and how many passes per
  // weather. The run card surfaces both as a picker; the defaults keep the
  // original one-click clear-vs-rain × 2 behavior.
  const [matrixWeathers, setMatrixWeathers] = useState<string[]>(MATRIX_DEFAULT_WEATHERS);
  const [matrixReps, setMatrixReps] = useState(MATRIX_DEFAULT_REPETITIONS);
  // Purely presentational — the "Automation" cluster's own collapse state;
  // collapsed by default so it stays quiet next to the hero's Start action.
  const [automationOpen, setAutomationOpen] = useState(false);
  // ── "Build a run" panel draft (RunBuilderPanel) ─────────────────────────
  // One scene shared by all three modes, plus each mode's own draft — lives
  // here (not in RunBuilderPanel) so it survives that component unmounting
  // whenever a run/suite goes active (the panel is hidden then, same as the
  // three builders it replaces were).
  const [builderMode, setBuilderMode] = useState<BuilderMode>('repeat');
  const [builderScene, setBuilderScene] = useState('');
  // Repeat (run-queue): an ordered list of (scene, repetitions) picked before
  // Start Queue is clicked.
  const [queueDraft, setQueueDraft] = useState<QueueDraftEntry[]>([]);
  // Settings sweep: the setting key and the set of that setting's values
  // checked so far (the scene is `builderScene`, shared).
  const [sweepSettingKey, setSweepSettingKey] = useState('');
  const [sweepValues, setSweepValues] = useState<string[]>([]);
  // Weather × settings matrix: setting key, checked values, checked weathers,
  // and the repetition count (the scene is `builderScene`, shared). Weather
  // defaults mirror the plain run-matrix's.
  const [wxSettingKey, setWxSettingKey] = useState('');
  const [wxValues, setWxValues] = useState<string[]>([]);
  const [wxWeathers, setWxWeathers] = useState<string[]>(MATRIX_DEFAULT_WEATHERS);
  const [wxReps, setWxReps] = useState(MATRIX_DEFAULT_REPETITIONS);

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

  // ── Stat-tile series (from the rolling buffer) ─────────────────────────
  // Memoized: the dashboard re-renders on every live batch (10 Hz), but these
  // only need to be rebuilt when the underlying samples/hitches actually
  // change — not on every unrelated re-render (e.g. a busy/draft state flip).
  const fpsSeries = useMemo(() => samples.map(s => s.fps), [samples]);
  const cpuSeries = useMemo(() => samples.map(s => s.cpu_process_percent), [samples]);
  const vramSeries = useMemo(() => samples.map(s => s.vram_used_mb), [samples]);
  const ramSeries = useMemo(() => samples.map(s => s.ram_system_used_mb), [samples]);
  // NVIDIA-only (see `gpu_telemetry.rs`); `null` readings are dropped rather
  // than plotted as 0, so a GPU with no utilization reading doesn't draw a
  // misleading flat-zero sparkline.
  const gpuUtilSeries = useMemo(
    () => samples.map(s => s.gpu.util_percent).filter((v): v is number => v !== null),
    [samples],
  );

  // CPU/GPU-bound verdict, over the same rolling buffer the sparklines read
  // — see `lib/bottleneck.ts` for the windowed-majority + flip-resistance
  // this computes.
  const bottleneckVerdict = useMemo(() => liveBottleneckVerdict(samples), [samples]);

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

  // 0.1% low — same recent-window math as the 1% low above, just a sharper
  // slice (the lowest 0.1% rather than 1%). Also client-computed over the
  // rolling buffer, distinct from the hero's `runStatus.low_0_1pct_fps`
  // (a whole-run backend figure, only present while a run is active).
  const low01pct = useMemo(() => {
    if (fpsSeries.length === 0) return 0;
    const sorted = [...fpsSeries].sort((a, b) => a - b);
    const n = Math.max(1, Math.ceil(sorted.length * 0.001));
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
  // True while `creatorRelaunch` is pending and nothing was attached when it
  // was armed (a cold boot, not a relaunch into an already-warm engine) — the
  // banner's wording switches on this.
  const creatorRelaunchColdLaunch =
    live?.creator_relaunch_cold_launch ?? state.creator_relaunch_cold_launch;
  const launching = creatorRelaunch === 'WaitGameClose' || creatorRelaunch === 'WaitAttach';
  const suite = live?.suite ?? state.suite;
  // The backend names the active suite kind directly (`SuiteKind::status_label`,
  // exhaustive on the Rust side) — no more guessing from a flag or two here.
  const suiteLabel = suite.suite_kind_label ?? 'Reference suite';
  // The label alone doesn't say WHICH A/B arm is running, so that part still
  // needs a lookup: an active suite whose current scene is the tagged A/B
  // session's pinned scene is that session's "Run N×" suite.
  const activeAb = state.active_ab;
  const activeAbTest =
    activeAb !== null ? state.ab_tests.find(t => t.id === activeAb.test_id) ?? null : null;
  const suiteIsAb =
    suite.active && activeAbTest !== null && suite.current_scene === activeAbTest.scene_name;
  // When the suite is an A/B suite, name the option whose runs are queued (the
  // arm the tag points at) so the row says WHICH arm is being run.
  const suiteArmName =
    suiteIsAb && activeAb !== null && activeAbTest !== null
      ? activeAbTest.arms.find(a => a.arm_id === activeAb.arm_id)?.label ?? activeAb.arm_id
      : null;
  const suiteHeading = suiteArmName !== null ? `${suiteLabel} — option ${suiteArmName}` : suiteLabel;
  const latest = live?.latest ?? null;

  const selectedScene = state.selected_scene === null ? null : state.scenes[state.selected_scene] ?? null;

  // Canonical guidance: which template scenes haven't been recorded under their
  // exact names yet. The suite itself runs scenes flagged as reference (saved
  // from a template or installed from the pack) or whose names match exactly,
  // and only refuses when there are none — so this list is a hint, not a gate.
  // The button stays enabled and names what's missing instead of hiding it
  // behind a toast.
  const missingScenes = state.templates.filter(t => !state.scenes.some(s => s.name === t.name));

  // ── Metabar values ─────────────────────────────────────────────────────
  const runnerValue =
    state.runner.options.find(o => o.id === state.runner.auto)?.display_name ?? '—';
  const sceneName = selectedScene?.name ?? null;
  // Kerosene is a soft failure — the scene still runs, only its vehicle step
  // fails — so it surfaces as a warning on the start path, never a Start
  // refusal (contrast: a missing layer is a hard refusal). Mirrors the
  // Scenes tab's "Vehicle needs Kerosene" pill.
  const vehicleNeedsKerosene = selectedScene?.vehicle_needs_kerosene ?? false;
  // The layer the relaunch targets: the selected scene's own layer (what Start
  // pins to). Falls back to the runner in effect when the scene carries no
  // layer signal — then the relaunch is the same layer, and the banner reads
  // "Close VODKA — ViceBench will relaunch VODKA …".
  const relaunchLayer = selectedScene?.layer ?? null;
  const relaunchLayerName =
    relaunchLayer === null
      ? runnerValue
      : (state.runner.options.find(o => o.id === relaunchLayer)?.display_name ?? relaunchLayer);

  const sceneOptions = [
    { value: '', label: 'None (Free Drive)' },
    ...state.scenes.map((s, i) => ({ value: String(i), label: s.name })),
  ];
  const sceneValue = state.selected_scene === null ? '' : String(state.selected_scene);

  const effDuration = durationMin ?? Math.round(state.config.benchmark_duration_s / 60);
  const effBuild = buildLabel ?? state.build_label;
  const effDriver = driverLabel ?? state.driver_label;

  // ── Run-card callbacks ─────────────────────────────────────────────────
  const onSelectScene = (value: string) => {
    const index = value === '' ? null : Number(value);
    void run(() => api.selectScene(index));
  };

  const onDurationChange = (n: number | null) => {
    setDurationMin(n !== null && Number.isFinite(n) ? n : null);
  };

  const onDurationBlur = () => {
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
  };

  const onBuildBlur = () => {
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
  };

  const onDriverBlur = () => {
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
  };

  const onToggleMatrixWeather = (id: string) => {
    setMatrixWeathers(ws => (ws.includes(id) ? ws.filter(w => w !== id) : [...ws, id]));
  };

  const onMatrixRepsChange = (n: number) => {
    setMatrixReps(Math.min(MATRIX_MAX_REPETITIONS, Math.max(1, Math.round(n))));
  };

  // Only `Now`/`Reset` settings apply without a relaunch — a `Start`-only
  // setting is never offered as a sweep/matrix candidate (the backend
  // command refuses it too, so this is belt-and-suspenders against a stale
  // list). Shared by both RunBuilderPanel modes that pick a setting.
  const liveSettings = state.settings.registry.filter(s => s.when.kind !== 'start');

  return (
    <>
      {/* ── Persistent input errors (mirrors the Scenes tab's banners) ──── */}
      {/* Scene replay runs from here during benchmarks, so a listener or
          playback failure has to be visible on this tab too — not just in
          Scenes, where the user may not be looking. */}
      {state.listener_error !== null && <div className="banner error">{state.listener_error}</div>}
      {state.playback_error !== null && <div className="banner error">{state.playback_error}</div>}

      {/* ── Hero: the one thing a glance should land on first ──────────── */}
      {/* The primary action, not just the live readout — scene + duration
          up front and one big Start, so the daily "pick a scene, hit go"
          path never has to look past this card. The accent-filled Start
          button is the only solid accent fill on this tab (everywhere else
          the accent stays a thin edge/text color) — it's the one thing this
          glance should land on. Swaps for the running badge + Stop once a
          run is live; hidden mid-checkpoint, where RunCard's own gate
          (confirm/cancel) is the thing to look at instead. */}
      <div className="hero">
        <div>
          <div className="hero-eyebrow">
            {sceneName ?? 'Free Drive'} · {runnerValue} · {effDuration} min
          </div>
          <div className="hero-num">
            {latest === null ? '—' : latest.fps.toFixed(1)}
            <small>fps{runStatus === null ? ' (latest)' : ' now'}</small>
          </div>
          <div className="hero-sub">
            <div>
              1% low
              <b>{(runStatus?.low_1pct_fps ?? low1pct).toFixed(1)}</b>
            </div>
            <div>
              0.1% low
              <b>{(runStatus?.low_0_1pct_fps ?? low01pct).toFixed(1)}</b>
            </div>
            <div>
              Frame time
              <b>{latest === null ? '—' : `${latest.frame_ms.toFixed(1)} ms`}</b>
            </div>
            <div>
              Hitches
              <b>{hitches.length}</b>
            </div>
          </div>
        </div>
        {runStatus !== null ? (
          <span className="row" style={{ gap: 10 }}>
            <span className="hero-live">
              <span className="dot sm" />
              {runStatus.elapsed_s === 0
                ? 'getting ready'
                : `running · ${Math.round(runStatus.elapsed_s)}s / ${Math.round(runStatus.target_s)}s`}
            </span>
            <button type="button" className="btn danger" disabled={busy} onClick={() => void run(() => api.stopBenchmark())}>
              ■ Stop
            </button>
          </span>
        ) : (
          !checkpointPending && (
            <button
              type="button"
              className="btn hero-start"
              disabled={busy || launching}
              onClick={() => {
                // The backend decides start-vs-arm-checkpoint from the scene.
                void run(() => api.requestStartBenchmark());
              }}
            >
              {launching ? 'Launching the game…' : '▶ Start Benchmark'}
            </button>
          )
        )}
      </div>

      {/* ── Detection / hardware status strips ─────────────────────────── */}
      {/* Small, quiet strips, not full cards — they're "is everything
          attached right" readouts, not actions, so they sit below the hero
          rather than competing with it. */}
      <DetectionBar
        detected={detected}
        layerName={layerName}
        runnerValue={runnerValue}
        buildLabel={state.build_label}
        driverLabel={state.driver_label}
        sceneName={sceneName}
      />
      <HardwareBar hw={state.hardware} frameSource={state.frame_source} />

      {/* ── Scene / run controls ───────────────────────────────────────── */}
      <RunCard
        sceneValue={sceneValue}
        sceneOptions={sceneOptions}
        onSelectScene={onSelectScene}
        effDuration={effDuration}
        onDurationChange={onDurationChange}
        onDurationBlur={onDurationBlur}
        durationFlash={savedFlash === 'duration'}
        effBuild={effBuild}
        onBuildChange={setBuildLabel}
        onBuildBlur={onBuildBlur}
        buildFlash={savedFlash === 'build'}
        effDriver={effDriver}
        onDriverChange={setDriverLabel}
        onDriverBlur={onDriverBlur}
        driverFlash={savedFlash === 'driver'}
        runStatus={runStatus}
        checkpointPending={checkpointPending}
        autoApply={autoApply}
        settleRemaining={settleRemaining}
        suite={suite}
        suiteHeading={suiteHeading}
        startingCheckpoint={selectedScene?.starting_checkpoint ?? ''}
        creatorRelaunch={creatorRelaunch}
        creatorRelaunchColdLaunch={creatorRelaunchColdLaunch}
        runnerValue={runnerValue}
        relaunchLayerName={relaunchLayerName}
        sceneName={sceneName}
        vehicleNeedsKerosene={vehicleNeedsKerosene}
        missingScenes={missingScenes}
        busy={busy}
        onToggleHud={() => void run(() => api.toggleHud())}
        onConfirmCheckpoint={() => void run(() => api.confirmCheckpoint())}
        onCancelCheckpoint={() =>
          void run(() => (suite.active ? api.cancelSuite() : api.cancelCheckpoint()))
        }
        onCancelSuite={() => void run(() => api.cancelSuite())}
        onCancelRelaunch={() => void run(() => api.cancelRelaunch())}
        onQueueSuite={() => void run(() => api.queueReferenceSuite())}
        matrixWeatherOptions={MATRIX_WEATHER_OPTIONS}
        matrixWeathers={matrixWeathers}
        onToggleMatrixWeather={onToggleMatrixWeather}
        matrixReps={matrixReps}
        onMatrixRepsChange={onMatrixRepsChange}
        matrixMaxReps={MATRIX_MAX_REPETITIONS}
        onQueueMatrix={() => {
          // The matrix is per-scene: it replays the SELECTED scene under each
          // checked weather × the repetition count. The button only renders
          // when a scene is selected, so the guard is a type-narrowing no-op
          // at runtime.
          if (sceneName === null) return;
          void run(() => api.queueMatrixSuite(sceneName, matrixWeathers, matrixReps));
        }}
        onRecordScenes={() => setTab('scenes')}
      />

      {/* ── Stat tiles ──────────────────────────────────────────────────── */}
      {/* Stays prominent, directly under the hero — the next thing worth a
          glance, just not THE thing. */}
      <StatTiles
        latest={latest}
        fpsSeries={fpsSeries}
        cpuSeries={cpuSeries}
        vramSeries={vramSeries}
        ramSeries={ramSeries}
        gpuUtilSeries={gpuUtilSeries}
        low1pct={low1pct}
        low01pct={low01pct}
        sparkMode={sparkMode}
        bottleneckVerdict={bottleneckVerdict}
      />

      {/* ── Frame Time card ─────────────────────────────────────────────── */}
      <div className="card">
        <div className="row mb-8">
          <h3 className="m-0">Frame Time</h3>
          <span className="meta-fine">
            last {samples.length} samples · ms
          </span>
        </div>
        <FrameGraph samples={samples} mode={sparkMode} />
      </div>

      {/* ── Hitches card ────────────────────────────────────────────────── */}
      <HitchesCard
        hitches={hitches}
        median={median}
        mult={mult}
        minorCount={minorCount}
        severeCount={severeCount}
        worstMs={worstMs}
      />

      {/* ── Automation (the Part-A "Build a run" panel) ─────────────────
          Quiet by design: dashed border, no shadow, collapsed by default
          (`card-plain`) — this is an occasional, deliberate action, not the
          thing a glance should land on, so it sits well below the hero/stat
          tiles/graphs instead of competing with them. Hidden whenever a run
          or any suite is active, same as the three builders it replaces —
          RunCard's own suite row already shows the live status strip
          (current scene, position N of M, elapsed via the hero, Cancel) for
          every suite kind, this one included. */}
      {!checkpointPending && !suite.active && runStatus === null && (
        <Disclosure
          title="Automation"
          subtitle="repeat, sweep or matrix a scene, unattended"
          collapsed={!automationOpen}
          onToggle={() => setAutomationOpen(v => !v)}
          className="card-plain mt-12"
        >
          {/* Rendered only while open (not just CSS-hidden): a second
              mounted "Scene" Dropdown over the same scene list would
              otherwise collide with RunCard's own "Scene to replay"
              picker's options for any `getByRole` query that doesn't scope
              to a container — same reason the three builders this panel
              replaced only rendered their body while open. */}
          {automationOpen && (
            <RunBuilderPanel
              busy={busy}
              run={run}
              requestConfirm={requestConfirm}
              effDuration={effDuration}
              confirmRunThreshold={QUEUE_CONFIRM_RUN_THRESHOLD}
              confirmMinutesThreshold={QUEUE_CONFIRM_MINUTES_THRESHOLD}
              sceneOptions={state.scenes.map(s => ({ value: s.name, label: s.name }))}
              liveSettings={liveSettings}
              weatherOptions={MATRIX_WEATHER_OPTIONS}
              maxRepetitions={MATRIX_MAX_REPETITIONS}
              mode={builderMode}
              setMode={setBuilderMode}
              scene={builderScene}
              setScene={setBuilderScene}
              queueDraft={queueDraft}
              setQueueDraft={setQueueDraft}
              sweepSettingKey={sweepSettingKey}
              setSweepSettingKey={setSweepSettingKey}
              sweepValues={sweepValues}
              setSweepValues={setSweepValues}
              wxSettingKey={wxSettingKey}
              setWxSettingKey={setWxSettingKey}
              wxValues={wxValues}
              setWxValues={setWxValues}
              wxWeathers={wxWeathers}
              setWxWeathers={setWxWeathers}
              wxReps={wxReps}
              setWxReps={setWxReps}
            />
          )}
        </Disclosure>
      )}

      {/* ── Footer ───────────────────────────────────────────────────── */}
      <div className="subbar">
        <span className="meta-fine">VIceBench is free — if it helps, fuel the next release.</span>
        <span className="spacer" />
        <DonateLink />
      </div>

      {confirmDialog}
    </>
  );
}