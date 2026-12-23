/**
 * The Dashboard tab: the live benchmark surface. Ports the egui
 * `ui/dashboard.rs` behavior onto the mockup's markup — detection/runner
 * metabar, scene + run controls with the checkpoint-confirm and reference-
 * suite rows, the hardware metabar, four stat tiles with sparklines, the
 * frame-time graph, and the hitch timeline. Only existing globals.css
 * classes; no native <select>.
 *
 * This file owns the tab's STATE: the command runner (shared hook), the
 * run-card draft fields
 * (duration/build/driver) with their blur-commit + "✓ saved" flash, and the
 * rolling-buffer series derivations (sparkline series, 1% low, median frame
 * time, hitch severity split). The bars/cards live in `./dashboard/` so each
 * one is a small presentational component with explicit props:
 *
 * - `dashboard/meta.ts`           — hover tips carried over from egui
 * - `dashboard/status-hero.tsx`   — the toned status hero (shared by bars)
 * - `dashboard/detection-bar.tsx` — detection / runner metabar
 * - `dashboard/hardware-bar.tsx`  — hardware metabar
 * - `dashboard/run-card.tsx`      — scene / run controls + checkpoint/suite rows
 * - `dashboard/stat-tiles.tsx`    — the stat-tile grid
 * - `dashboard/hitches-card.tsx`  — the hitches card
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
import { DetectionBar } from './dashboard/detection-bar';
import { HardwareBar } from './dashboard/hardware-bar';
import { RunCard } from './dashboard/run-card';
import { StatTiles } from './dashboard/stat-tiles';
import { HitchesCard } from './dashboard/hitches-card';
import { QueueBuilder, type QueueDraftEntry } from './dashboard/queue-builder';
import { SweepBuilder } from './dashboard/sweep-builder';
import { WeatherMatrixBuilder } from './dashboard/weather-matrix-builder';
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
  // Run-queue builder draft: an ordered list of (scene, repetitions) picked
  // before Start Queue is clicked. Lives here (not in QueueBuilder) so it
  // survives that component re-rendering, same as the matrix drafts above.
  const [queueDraft, setQueueDraft] = useState<QueueDraftEntry[]>([]);
  const [queueAddValue, setQueueAddValue] = useState('');
  // Settings-sweep builder draft: the scene, the setting key, and the set of
  // that setting's values checked so far. Lives here (not in SweepBuilder)
  // for the same reason the queue/matrix drafts do — it survives that
  // component re-rendering.
  const [sweepScene, setSweepScene] = useState('');
  const [sweepSettingKey, setSweepSettingKey] = useState('');
  const [sweepValues, setSweepValues] = useState<string[]>([]);
  // Weather × settings matrix builder draft: scene, setting key, checked
  // values, checked weathers, and the repetition count — lives here for the
  // same reason every other builder's draft does (survives that component
  // re-rendering). Weather defaults mirror the plain run-matrix's.
  const [wxScene, setWxScene] = useState('');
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
  // Unlike the A/B-vs-reference guess above, the run queue carries its own
  // wire flag (`is_custom`) — no heuristic needed.
  const suiteLabel = suite.is_custom ? 'Run queue' : suiteIsAb ? 'A/B suite' : 'Reference suite';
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

  // ── Run-queue builder callbacks ─────────────────────────────────────────
  const onAddToQueue = () => {
    if (queueAddValue === '') return;
    setQueueDraft(d => [...d, { sceneName: queueAddValue, repetitions: 1 }]);
    setQueueAddValue('');
  };
  const onRemoveFromQueue = (index: number) => {
    setQueueDraft(d => d.filter((_, i) => i !== index));
  };
  const onMoveQueueEntryUp = (index: number) => {
    if (index <= 0) return;
    setQueueDraft(d => {
      const next = [...d];
      [next[index - 1], next[index]] = [next[index], next[index - 1]];
      return next;
    });
  };
  const onMoveQueueEntryDown = (index: number) => {
    setQueueDraft(d => {
      if (index >= d.length - 1) return d;
      const next = [...d];
      [next[index], next[index + 1]] = [next[index + 1], next[index]];
      return next;
    });
  };
  const onQueueRepsChange = (index: number, n: number) => {
    const clamped = Math.min(50, Math.max(1, Math.round(n)));
    setQueueDraft(d => d.map((e, i) => (i === index ? { ...e, repetitions: clamped } : e)));
  };
  const onStartQueue = () => {
    if (queueDraft.length === 0) return;
    const startQueue = () => {
      void run(() =>
        api.queueCustomSuite(
          queueDraft.map(e => e.sceneName),
          queueDraft.map(e => e.repetitions),
        ),
      ).then(ok => {
        if (ok) setQueueDraft([]);
      });
    };

    const totalRuns = queueDraft.reduce((sum, e) => sum + e.repetitions, 0);
    const estimatedMinutes = totalRuns * effDuration;
    if (totalRuns <= QUEUE_CONFIRM_RUN_THRESHOLD && estimatedMinutes <= QUEUE_CONFIRM_MINUTES_THRESHOLD) {
      startQueue();
      return;
    }

    const hours = Math.floor(estimatedMinutes / 60);
    const minutes = estimatedMinutes % 60;
    const timeStr = hours > 0 ? `${hours}h ${minutes}m` : `${minutes}m`;
    requestConfirm(
      `This will queue ${totalRuns} run${totalRuns === 1 ? '' : 's'} across ${queueDraft.length} scene${
        queueDraft.length === 1 ? '' : 's'
      } — about ${timeStr} unattended at ${effDuration} min/run. Start it?`,
      startQueue,
      'Start Queue',
    );
  };

  // ── Settings-sweep builder callbacks ────────────────────────────────────
  // Only `Now`/`Reset` settings apply without a relaunch — a `Start`-only
  // setting is never offered as a sweep candidate (the backend command
  // refuses it too, so this is belt-and-suspenders against a stale list).
  const liveSettings = state.settings.registry.filter(s => s.when.kind !== 'start');
  const onToggleSweepValue = (text: string) => {
    setSweepValues(v => (v.includes(text) ? v.filter(t => t !== text) : [...v, text]));
  };
  const onSweepSettingKeyChange = (key: string) => {
    setSweepSettingKey(key);
    setSweepValues([]);
  };
  const onStartSweep = () => {
    if (sweepScene === '' || sweepSettingKey === '' || sweepValues.length === 0) return;
    void run(() => api.queueSettingsSweep(sweepScene, sweepSettingKey, sweepValues)).then(ok => {
      if (ok) setSweepValues([]);
    });
  };

  // ── Weather × settings matrix builder callbacks ─────────────────────────
  const onToggleWxValue = (text: string) => {
    setWxValues(v => (v.includes(text) ? v.filter(t => t !== text) : [...v, text]));
  };
  const onWxSettingKeyChange = (key: string) => {
    setWxSettingKey(key);
    setWxValues([]);
  };
  const onToggleWxWeather = (id: string) => {
    setWxWeathers(ws => (ws.includes(id) ? ws.filter(w => w !== id) : [...ws, id]));
  };
  const onWxRepsChange = (n: number) => {
    setWxReps(Math.min(MATRIX_MAX_REPETITIONS, Math.max(1, Math.round(n))));
  };
  const onStartWx = () => {
    if (wxScene === '' || wxSettingKey === '' || wxValues.length === 0 || wxWeathers.length === 0) {
      return;
    }
    const startWx = () => {
      void run(() =>
        api.queueWeatherSettingsMatrix(wxScene, wxSettingKey, wxValues, wxWeathers, wxReps),
      ).then(ok => {
        if (ok) setWxValues([]);
      });
    };

    const totalRuns = wxWeathers.length * wxValues.length * wxReps;
    const estimatedMinutes = totalRuns * effDuration;
    if (totalRuns <= QUEUE_CONFIRM_RUN_THRESHOLD && estimatedMinutes <= QUEUE_CONFIRM_MINUTES_THRESHOLD) {
      startWx();
      return;
    }

    const hours = Math.floor(estimatedMinutes / 60);
    const minutes = estimatedMinutes % 60;
    const timeStr = hours > 0 ? `${hours}h ${minutes}m` : `${minutes}m`;
    requestConfirm(
      `This will queue ${totalRuns} runs (${wxWeathers.length} weather × ${wxValues.length} value${
        wxValues.length === 1 ? '' : 's'
      } × ${wxReps} repetition${wxReps === 1 ? '' : 's'}) — about ${timeStr} unattended at ${effDuration} min/run. Start it?`,
      startWx,
      'Start Matrix',
    );
  };

  return (
    <>
      {/* ── Persistent input errors (mirrors the Scenes tab's banners) ──── */}
      {/* Scene replay runs from here during benchmarks, so a listener or
          playback failure has to be visible on this tab too — not just in
          Scenes, where the user may not be looking. */}
      {state.listener_error !== null && <div className="banner error">{state.listener_error}</div>}
      {state.playback_error !== null && <div className="banner error">{state.playback_error}</div>}

      {/* ── Hero: the one thing a glance should land on first ──────────── */}
      <div className="hero">
        <div>
          <div className="hero-eyebrow mono">
            {sceneName ?? 'No scene selected'} · {runnerValue}
          </div>
          <div className="hero-num">
            {latest === null ? '—' : latest.fps.toFixed(1)}
            <small>fps{runStatus === null ? ' (latest)' : ' avg'}</small>
          </div>
          <div className="hero-sub">
            <div>
              1% low
              <b>{low1pct.toFixed(1)}</b>
            </div>
            <div>
              0.1% low
              <b>{runStatus === null ? '—' : runStatus.low_0_1pct_fps.toFixed(1)}</b>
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
        {runStatus !== null && (
          <span className="hero-live">
            <span className="dot sm" />
            running · {Math.round(runStatus.elapsed_s)}s / {Math.round(runStatus.target_s)}s
          </span>
        )}
      </div>

      {/* ── Detection / runner metabar ─────────────────────────────────── */}
      <DetectionBar
        detected={detected}
        layerName={layerName}
        runnerValue={runnerValue}
        buildLabel={state.build_label}
        driverLabel={state.driver_label}
        sceneName={sceneName}
      />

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
        runnerValue={runnerValue}
        relaunchLayerName={relaunchLayerName}
        sceneName={sceneName}
        vehicleNeedsKerosene={vehicleNeedsKerosene}
        missingScenes={missingScenes}
        busy={busy}
        onStart={() => {
          // The backend decides start-vs-arm-checkpoint from the scene.
          void run(() => api.requestStartBenchmark());
        }}
        onStop={() => void run(() => api.stopBenchmark())}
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

      {/* ── Run queue (queue-builder UI) ────────────────────────────────
          Hidden whenever a run or any suite is active — RunCard's own suite
          row already shows the live status strip (current scene, position N
          of M, elapsed via the hero, Cancel) for this queue the same as it
          does for the reference/A/B/matrix suites. */}
      {!checkpointPending && !suite.active && runStatus === null && (
        <QueueBuilder
          sceneOptions={state.scenes.map(s => ({ value: s.name, label: s.name }))}
          draft={queueDraft}
          addValue={queueAddValue}
          onAddValueChange={setQueueAddValue}
          onAdd={onAddToQueue}
          onRemove={onRemoveFromQueue}
          onMoveUp={onMoveQueueEntryUp}
          onMoveDown={onMoveQueueEntryDown}
          onRepsChange={onQueueRepsChange}
          onStart={onStartQueue}
          busy={busy}
        />
      )}

      {/* ── Settings sweep (sweep-builder UI) ───────────────────────────── */}
      {!checkpointPending && !suite.active && runStatus === null && (
        <SweepBuilder
          sceneOptions={state.scenes.map(s => ({ value: s.name, label: s.name }))}
          sceneName={sweepScene}
          onSceneChange={setSweepScene}
          liveSettings={liveSettings}
          settingKey={sweepSettingKey}
          onSettingKeyChange={onSweepSettingKeyChange}
          values={sweepValues}
          onToggleValue={onToggleSweepValue}
          onStart={onStartSweep}
          busy={busy}
        />
      )}

      {/* ── Weather × settings matrix (weather-matrix-builder UI) ───────── */}
      {!checkpointPending && !suite.active && runStatus === null && (
        <WeatherMatrixBuilder
          sceneOptions={state.scenes.map(s => ({ value: s.name, label: s.name }))}
          sceneName={wxScene}
          onSceneChange={setWxScene}
          liveSettings={liveSettings}
          settingKey={wxSettingKey}
          onSettingKeyChange={onWxSettingKeyChange}
          values={wxValues}
          onToggleValue={onToggleWxValue}
          weatherOptions={MATRIX_WEATHER_OPTIONS}
          weathers={wxWeathers}
          onToggleWeather={onToggleWxWeather}
          repetitions={wxReps}
          onRepetitionsChange={onWxRepsChange}
          maxRepetitions={MATRIX_MAX_REPETITIONS}
          onStart={onStartWx}
          busy={busy}
        />
      )}

      {/* ── Hardware metabar ────────────────────────────────────────────── */}
      <HardwareBar hw={state.hardware} frameSource={state.frame_source} />

      {/* ── Stat tiles ──────────────────────────────────────────────────── */}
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
          <span className="muted mono" style={{ fontSize: '11.5px' }}>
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