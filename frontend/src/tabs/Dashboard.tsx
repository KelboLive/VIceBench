/**
 * The Dashboard. Before a run it's what's next, one big Start, and how it went
 * last time. During one it's the frame rate, how long is left, and what the PC is
 * doing. Notices about a run on its way go on top of either.
 *
 * - `dashboard/run-notices.tsx` — those notices
 */
import { useEffect, useMemo, useRef, useState, type ReactElement } from 'react';
import { api, type RunRecord } from '../lib/api';
import { inWords, runBefore } from '../lib/in-words';
import { daysAgo } from '../lib/test-words';
import { useLive, useStore } from '../state';
import { liveBottleneckVerdict, type TickClass } from '../lib/bottleneck';
import { mbToGb } from '../lib/format';
import { useCommandRunner } from '../lib/useCommandRunner';
import { Dropdown } from '../components/Dropdown';
import { FrameGraph } from '../components/FrameGraph';
import { DonateLink } from '../components/DonateLink';
import { PluginLink } from '../components/PluginLink';
import { SparkToggle } from '../components/SparkToggle';
import { StatTile } from '../components/StatTile';
import { RunNotices } from './dashboard/run-notices';
import { CPU_TIP, GPU_TIP, HUD_TIP, LOW_1PCT_TIP, VRAM_TIP } from './dashboard/meta';

/** Close to all of the video memory, and as good as all of it. */
const VRAM_WARN = 0.9;
const VRAM_BAD = 0.98;

const LIMIT: Record<TickClass, string | null> = {
  GpuBound: 'The graphics card is the limit right now.',
  CpuBound: 'The processor is the limit right now.',
  Balanced: 'Neither the graphics card nor the processor is at its limit right now.',
  Unknown: null,
};

/** What held a finished run back, when one thing did for most of it. */
function heldBack(run: RunRecord): string | null {
  const b = run.stats.bottleneck;
  if ((b?.gpu_bound_percent ?? 0) >= 50) return 'Your graphics card was the limit.';
  if ((b?.cpu_bound_percent ?? 0) >= 50) return 'Your processor was the limit.';
  return null;
}

/** "58 seconds left", "2 minutes left". */
function timeLeft(seconds: number): string {
  const s = Math.max(0, Math.round(seconds));
  if (s < 90) return `${s} ${s === 1 ? 'second' : 'seconds'} left`;
  return `${Math.round(s / 60)} minutes left`;
}

export function Dashboard(): ReactElement | null {
  const { state, sparkMode, showRun } = useStore();
  // The live slice is a context of its own, so its ten updates a second only
  // reach the tabs that show it.
  const { live, samples, hitches } = useLive();
  // `commit` is for fields: it doesn't disable the buttons, or the click that
  // left the field would be lost.
  const { busy, run, commit } = useCommandRunner('Dashboard command', 'Dashboard commit');
  /** The length as it's being typed; `null` shows the saved one. */
  const [durationMin, setDurationMin] = useState<number | null>(null);
  const [saved, setSaved] = useState(false);
  const savedTimer = useRef<number | undefined>(undefined);
  useEffect(() => () => window.clearTimeout(savedTimer.current), []);
  const bottleneck = useMemo(() => liveBottleneckVerdict(samples), [samples]);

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
  const suiteLabel = suite.suite_kind_label ?? 'Reference scenes';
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
  const suiteHeading = suiteArmName !== null ? `${suiteLabel}, ${suiteArmName}` : suiteLabel;
  const latest = live?.latest ?? samples.at(-1) ?? null;

  const selectedScene = state.selected_scene === null ? null : state.scenes[state.selected_scene] ?? null;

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
    { value: '', label: 'No scene: free drive' },
    ...state.scenes.map((s, i) => ({ value: String(i), label: s.name })),
  ];
  const sceneValue = state.selected_scene === null ? '' : String(state.selected_scene);

  const effDuration = durationMin ?? Math.round(state.config.benchmark_duration_s / 60);

  /** The last run of the scene that's picked. */
  const lastRun = sceneName === null ? null : (state.history.find(r => r.scene_name === sceneName) ?? null);
  const nameOf = (r: RunRecord) => state.runner.options.find(o => o.id === r.runner)?.display_name ?? 'VODKA';
  const words = lastRun === null ? null : inWords(lastRun, runBefore(lastRun, state.history), nameOf);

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
          setSaved(true);
          window.clearTimeout(savedTimer.current);
          savedTimer.current = window.setTimeout(() => setSaved(false), 1600);
        }
      });
    }
  };

  const hw = state.hardware;
  const vram = latest !== null && latest.vram_valid && latest.vram_budget_mb > 0 ? latest.vram_used_mb / latest.vram_budget_mb : null;

  return (
    <>
      {/* Replays run from here, so what's wrong with them has to show here too. */}
      {state.listener_error !== null && <div className="banner error">{state.listener_error}</div>}
      {state.playback_error !== null && <div className="banner error">{state.playback_error}</div>}

      <RunNotices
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
        busy={busy}
        onConfirmCheckpoint={() => void run(() => api.confirmCheckpoint())}
        onCancelCheckpoint={() => void run(() => (suite.active ? api.cancelSuite() : api.cancelCheckpoint()))}
        onCancelSuite={() => void run(() => api.cancelSuite())}
        onCancelRelaunch={() => void run(() => api.cancelRelaunch())}
      />

      {runStatus === null ? (
        <>
          <div className="card next-run">
            <div className="next-run-top">
              <div>
                <span className="muted">Next benchmark</span>
                <h2>{sceneName ?? 'Free Drive'}</h2>
                <span className="muted">
                  {sceneName === null ? 'You drive, it measures' : `On ${relaunchLayerName}`}
                </span>
              </div>
              {!checkpointPending && (
                <button
                  type="button"
                  className="btn hero-start"
                  disabled={busy || launching || suite.active}
                  onClick={() => void run(() => api.requestStartBenchmark())}
                >
                  {launching ? 'Launching the game…' : 'Start benchmark'}
                </button>
              )}
            </div>
            <div className="next-run-choices">
              <Dropdown
                value={sceneValue}
                options={sceneOptions}
                buttonLabel="Change scene"
                ariaLabel="Scene to replay"
                onChange={onSelectScene}
              />
              <label className="next-run-length">
                <input
                  type="number"
                  aria-label="Minutes"
                  min={1}
                  max={60}
                  step={1}
                  value={effDuration}
                  onChange={e => {
                    // Empty isn't 0: it goes back to the saved length.
                    const raw = e.target.value.trim();
                    onDurationChange(raw === '' ? null : Number(raw));
                  }}
                  onBlur={onDurationBlur}
                  onKeyDown={e => {
                    if (e.key === 'Enter') onDurationBlur();
                  }}
                />
                <span className="muted">min</span>
                {saved && <span className="save-flash">✓ saved</span>}
              </label>
              <span className="spacer" />
              <label className="next-run-hud kv" title={HUD_TIP}>
                HUD in the game
                <input
                  type="checkbox"
                  checked={state.hud_enabled}
                  disabled={busy}
                  onChange={() => void run(() => api.toggleHud())}
                />
              </label>
            </div>
          </div>

          {lastRun !== null && (
            <div className="card last-run">
              <div>
                <span className="muted">Last time, {daysAgo(lastRun.started_at)}</span>
                <b>
                  {Math.round(lastRun.stats.avg_fps)} fps
                  {words !== null && (
                    <>
                      , <span className={`words ${words.tone}`}>{words.text.charAt(0).toLowerCase() + words.text.slice(1)}</span>
                    </>
                  )}
                </b>
                <span className="muted">
                  {[heldBack(lastRun), `${lastRun.stats.hitch_count} ${lastRun.stats.hitch_count === 1 ? 'stutter' : 'stutters'}.`]
                    .filter(part => part !== null)
                    .join(' ')}
                </span>
              </div>
              <button type="button" className="btn" onClick={() => showRun(lastRun.id)}>
                See it
              </button>
            </div>
          )}

          <p className="this-pc">
            {[
              hw.cpu_name,
              hw.gpu_name,
              `${Math.round(mbToGb(hw.ram_total_mb))} GB`,
              state.driver_label === '' ? '' : `driver ${state.driver_label.replace(/^NVIDIA /, '')}`,
            ]
              .filter(part => part !== '')
              .join(', ')}
            .{' '}
            {state.frame_source === 'PresentMon' ? (
              'Every frame is timed.'
            ) : state.frame_source === 'WindowCaption' ? (
              <>
                Frames are only timed about once a second.{' '}
                <PluginLink plugin="presentmon">Install PresentMon</PluginLink> to time every one.
              </>
            ) : null}
          </p>
        </>
      ) : (
        <>
          <div className="now">
            <div>
              <span className="muted">
                {runStatus.scene_name}, on {runnerValue}
              </span>
              <div className="hero-num">
                {latest === null ? '—' : latest.fps.toFixed(1)}
                <small>fps</small>
              </div>
            </div>
            <button type="button" className="btn danger" disabled={busy} onClick={() => void run(() => api.stopBenchmark())}>
              Stop
            </button>
          </div>
          <div className="now-time">
            <div
              className="abx-progress-track"
              role="progressbar"
              aria-label="Time"
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={Math.round(runStatus.progress * 100)}
            >
              <div className="abx-progress-fill" style={{ width: `${Math.min(100, runStatus.progress * 100)}%` }} />
            </div>
            <span className="muted">
              {runStatus.elapsed_s === 0 ? 'Getting ready' : timeLeft(runStatus.target_s - runStatus.elapsed_s)}
            </span>
          </div>

          <div className="statgrid now-tiles">
            <StatTile label="1% low" value={runStatus.low_1pct_fps > 0 ? runStatus.low_1pct_fps.toFixed(1) : '—'} unit="fps" title={LOW_1PCT_TIP} />
            <StatTile label="Stutters" value={String(runStatus.hitch_count)} />
            {latest !== null && latest.gpu.util_percent !== null && (
              <StatTile label="Graphics card" value={String(Math.round(latest.gpu.util_percent))} unit="%" title={GPU_TIP} />
            )}
            <StatTile
              label="Processor"
              value={latest === null ? '—' : latest.cpu_system_percent.toFixed(0)}
              unit="%"
              title={CPU_TIP}
            />
            {vram !== null && latest !== null && (
              <StatTile
                label="Video memory"
                value={mbToGb(latest.vram_used_mb).toFixed(1)}
                unit={`of ${Math.round(mbToGb(latest.vram_budget_mb))} GB`}
                title={VRAM_TIP}
                valueTone={vram >= VRAM_BAD ? 'bad' : vram >= VRAM_WARN ? 'warn' : 'normal'}
              />
            )}
          </div>

          <div className="card">
            <div className="row mb-8">
              <h3 className="m-0">Frame times</h3>
              {hitches.length > 0 && <span className="meta-fine">The spikes are stutters</span>}
              <span className="spacer" />
              <SparkToggle />
            </div>
            <FrameGraph samples={samples} mode={sparkMode} />
            {LIMIT[bottleneck] !== null && <p className="desc mb-0">{LIMIT[bottleneck]}</p>}
          </div>
        </>
      )}

      <div className="subbar">
        <span className="meta-fine">VIceBench is free — if it helps, fuel the next release.</span>
        <span className="spacer" />
        <DonateLink />
      </div>
    </>
  );
}
