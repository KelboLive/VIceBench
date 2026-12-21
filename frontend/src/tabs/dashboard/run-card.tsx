/**
 * The scene / run controls card: the scene picker + duration field, the
 * Start/Stop/HUD action group, the Kerosene warning for vehicle scenes, the
 * checkpoint-confirm banner (auto-apply + settle countdown or the manual
 * "in position?" gate), the scene-layer relaunch gap banner, and the suite
 * row (active suite progress or the reference-suite queue button with its
 * missing-scenes note). Split out of `Dashboard.tsx`; the tab file owns the
 * draft state and every command callback, the card owns its own layout.
 *
 * The build tag and driver fields live in a collapsed "Advanced" group: they
 * are stamped onto every run's record, but the metabar already shows both
 * values and the driver is auto-read from the GPU, so the daily-use row stays
 * down to the two knobs that change what the run *does* (scene, duration).
 */
import { useState, type ReactElement } from 'react';
import type { AutoApply, CreatorRunPhase, RunStatus, SuiteStatus, TemplateRow } from '../../lib/api';
import { fmtMmSs } from '../../lib/format';
import { Dropdown, type DDOption } from '../../components/Dropdown';
import { HUD_TIP } from './meta';

export function RunCard({
  sceneValue,
  sceneOptions,
  onSelectScene,
  effDuration,
  onDurationChange,
  onDurationBlur,
  durationFlash,
  effBuild,
  onBuildChange,
  onBuildBlur,
  buildFlash,
  effDriver,
  onDriverChange,
  onDriverBlur,
  driverFlash,
  runStatus,
  checkpointPending,
  autoApply,
  settleRemaining,
  suite,
  suiteHeading,
  /** The selected scene's starting checkpoint ('' when no scene selected). */
  startingCheckpoint,
  creatorRelaunch,
  runnerValue,
  relaunchLayerName,
  sceneName,
  /** The selected scene spawns a vehicle but no Kerosene addon folder is set. */
  vehicleNeedsKerosene,
  /** Template scenes not recorded yet — the suite installs the pack first. */
  missingScenes,
  busy,
  onStart,
  onStop,
  onToggleHud,
  onConfirmCheckpoint,
  onCancelCheckpoint,
  onCancelSuite,
  onCancelRelaunch,
  onQueueSuite,
  /** Weather conditions the matrix can vary (game weather id + display label). */
  matrixWeatherOptions,
  /** The checked weather ids — the matrix varies exactly these. */
  matrixWeathers,
  onToggleMatrixWeather,
  /** How many back-to-back runs each checked weather gets. */
  matrixReps,
  onMatrixRepsChange,
  /** Upper bound for the repetitions field (the tab clamps to it). */
  matrixMaxReps,
  onQueueMatrix,
  onRecordScenes,
}: {
  sceneValue: string;
  sceneOptions: DDOption[];
  onSelectScene: (value: string) => void;
  effDuration: number;
  /** Raw parsed draft value ('' → null); the tab decides what to keep. */
  onDurationChange: (n: number | null) => void;
  onDurationBlur: () => void;
  durationFlash: boolean;
  effBuild: string;
  onBuildChange: (s: string) => void;
  onBuildBlur: () => void;
  buildFlash: boolean;
  effDriver: string;
  onDriverChange: (s: string) => void;
  onDriverBlur: () => void;
  driverFlash: boolean;
  runStatus: RunStatus | null;
  checkpointPending: boolean;
  autoApply: AutoApply | null;
  /** Non-null only while a verified checkpoint's settle window counts down. */
  settleRemaining: number | null;
  suite: SuiteStatus;
  /** "Reference suite" or "A/B suite — option <arm>". */
  suiteHeading: string;
  startingCheckpoint: string;
  creatorRelaunch: CreatorRunPhase | null;
  runnerValue: string;
  relaunchLayerName: string;
  sceneName: string | null;
  vehicleNeedsKerosene: boolean;
  missingScenes: TemplateRow[];
  busy: boolean;
  onStart: () => void;
  onStop: () => void;
  onToggleHud: () => void;
  onConfirmCheckpoint: () => void;
  onCancelCheckpoint: () => void;
  onCancelSuite: () => void;
  onCancelRelaunch: () => void;
  onQueueSuite: () => void;
  /** Weather conditions the matrix can vary (game weather id + display label). */
  matrixWeatherOptions: { id: string; label: string }[];
  /** The checked weather ids — the matrix varies exactly these. */
  matrixWeathers: string[];
  onToggleMatrixWeather: (id: string) => void;
  /** How many back-to-back runs each checked weather gets. */
  matrixReps: number;
  onMatrixRepsChange: (n: number) => void;
  /** Upper bound for the repetitions field (the tab clamps to it). */
  matrixMaxReps: number;
  /** Queues a run matrix of the selected scene across weather × repetitions. */
  onQueueMatrix: () => void;
  onRecordScenes: () => void;
}): ReactElement {
  // Purely presentational disclosure state — the drafts themselves live in
  // the tab, so collapsing never loses an in-progress edit (the field blurs
  // and commits on the way out, same as any other blur).
  const [advancedOpen, setAdvancedOpen] = useState(false);
  return (
    <div className="card">
      <div className="row">
        <label className="field">
          Scene to replay
          <Dropdown
            value={sceneValue}
            options={sceneOptions}
            ariaLabel="Scene to replay"
            onChange={onSelectScene}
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
                onDurationChange(n);
              }}
              onBlur={onDurationBlur}
            />
            <span className="muted">min</span>
            {durationFlash && <span className="save-flash">✓ saved</span>}
          </span>
        </label>
        <span className="spacer" />
        {runStatus !== null && (
          <span className="mono muted">
            {fmtMmSs(runStatus.elapsed_s)} / {fmtMmSs(runStatus.target_s)}
          </span>
        )}
        {runStatus === null && !checkpointPending && (
          <button type="button" className="btn primary" disabled={busy} onClick={onStart}>
            ▶ Start Benchmark
          </button>
        )}
        {runStatus !== null && (
          <button type="button" className="btn danger" disabled={busy} onClick={onStop}>
            ■ Stop
          </button>
        )}
        <button type="button" className="btn ghost" title={HUD_TIP} disabled={busy} onClick={onToggleHud}>
          ⧉ HUD Overlay
        </button>
      </div>

      {/* ── Kerosene warning (soft failure — the scene still runs) ─────── */}
      {/* Mirrors the Scenes tab's "Vehicle needs Kerosene" pill: the vehicle
          step fails without a Kerosene addon folder, but the rest of the
          scene runs — so this warns on the start path and never blocks Start
          (contrast: a missing layer is a hard refusal). */}
      {vehicleNeedsKerosene && (
        <div className="banner warn" style={{ marginTop: 12 }}>
          ◆&nbsp;
          <span>
            <b>Vehicle needs Kerosene</b> — this scene spawns a vehicle, but no
            Kerosene addon folder is configured. The vehicle step will fail
            until you set one in App settings → Paths (or install Kerosene);
            the rest of the scene still runs.
          </span>
        </div>
      )}

      {/* ── Advanced: build tag + driver override ──────────────────────── */}
      {/* Both are stamped onto every run's record, but neither changes what
          the run does — and the metabar above already shows the values in
          effect (the driver is auto-read from the GPU), so they stay out of
          the daily-use row. */}
      <div
        className={advancedOpen ? 'group-card' : 'group-card collapsed'}
        style={{
          marginTop: 12,
          padding: '10px 12px',
          border: '1px solid var(--glass-border)',
          borderRadius: 'var(--radius-sm)',
        }}
      >
        <div
          className="group-head clickable"
          role="button"
          tabIndex={0}
          aria-expanded={advancedOpen ? 'true' : 'false'}
          onClick={() => setAdvancedOpen(v => !v)}
          onKeyDown={e => {
            if (e.key === 'Enter' || e.key === ' ') {
              e.preventDefault();
              setAdvancedOpen(v => !v);
            }
          }}
        >
          <span className="caret" aria-hidden="true">
            <svg
              width="12"
              height="12"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth="2.6"
              strokeLinecap="round"
              strokeLinejoin="round"
            >
              <polyline points="6 9 12 15 18 9" />
            </svg>
          </span>
          <h3>Advanced — build tag &amp; driver</h3>
        </div>
        <div className="group-body">
          <div className="row" style={{ gap: 12 }}>
            <label className="field">
              Build tag
              <input
                type="text"
                placeholder="optional, e.g. v0.4.0"
                value={effBuild}
                style={{ width: 170, minWidth: 0 }}
                onChange={e => onBuildChange(e.target.value)}
                onBlur={onBuildBlur}
              />
              {buildFlash && <span className="save-flash">✓ saved</span>}
            </label>
            <label className="field">
              Driver
              <input
                type="text"
                placeholder="optional, e.g. GeForce 581.29"
                value={effDriver}
                style={{ width: 190, minWidth: 0 }}
                onChange={e => onDriverChange(e.target.value)}
                onBlur={onDriverBlur}
              />
              {driverFlash && <span className="save-flash">✓ saved</span>}
            </label>
          </div>
          <p className="desc" style={{ margin: '8px 0 0' }}>
            Stamped onto every run's record. The driver is read from your GPU
            automatically — override only when you know better. Both values are
            shown in the metabar above.
          </p>
        </div>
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
                  ? `Landed at ${startingCheckpoint} — starting in ${Math.max(1, Math.ceil(settleRemaining))}s…`
                  : `This scene expects you to start at: ${startingCheckpoint} — in position?`}
              </span>
              {settleRemaining !== null ? (
                // Auto-confirm path: the run starts on its own when the settle
                // window expires; Cancel backs out (and cancels the suite).
                <button type="button" className="btn" disabled={busy} onClick={onCancelCheckpoint}>
                  {suite.active ? 'Cancel Suite' : 'Cancel'}
                </button>
              ) : (
                // Manual fallback: apply failed or nothing was attempted, so
                // the person confirms (or cancels) themselves.
                <>
                  <button type="button" className="btn primary" disabled={busy} onClick={onConfirmCheckpoint}>
                    Yes, Start
                  </button>
                  <button type="button" className="btn" disabled={busy} onClick={onCancelCheckpoint}>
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
            <button type="button" className="btn" disabled={busy} onClick={onCancelRelaunch}>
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
          <button type="button" className="btn danger" disabled={busy} onClick={onCancelSuite}>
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
            onClick={onQueueSuite}
          >
            Run Full Reference Suite ({suite.total} scenes)
          </button>
          {sceneName !== null && (
            <button
              type="button"
              className="btn"
              disabled={busy || matrixWeathers.length === 0}
              title={
                matrixWeathers.length === 0
                  ? 'Check at least one weather condition below to build the matrix.'
                  : `Runs the selected scene back to back under the checked weather conditions — ${matrixWeathers.length} weather × ${matrixReps} run${matrixReps === 1 ? '' : 's'} each. Each pass applies its weather frozen through the checkpoint path.`
              }
              onClick={onQueueMatrix}
            >
              Run Matrix
            </button>
          )}
          {missingScenes.length > 0 ? (
            <span className="meta-fine">
              Not recorded yet: {missingScenes.map(t => t.name).join(', ')} — the suite installs the
              bundled reference pack first when you run it, and falls back to recording them by hand
              if the pack is empty.{' '}
              <button type="button" className="settings-link" onClick={onRecordScenes}>
                Record them
              </button>
            </span>
          ) : (
            <span className="meta-fine">
              Runs the reference scenes (Fast Highway Driving → Mayhem → Crowded City Walkthrough)
              back to back.
            </span>
          )}
        </div>
      )}

      {/* ── Matrix conditions ───────────────────────────────────────────
          The Run Matrix button's weather × repetition inputs, surfaced right
          below it so the queue it will build is visible before it's queued.
          The ids are the game's own weather list (the same ones a scene's
          captured state carries) — the companion plugin sets each pass's
          weather frozen through the checkpoint path. */}
      {!checkpointPending && !suite.active && runStatus === null && sceneName !== null && (
        <div
          className="row"
          style={{
            marginTop: 8,
            gap: 10,
            padding: '6px 10px',
            border: '1px solid var(--glass-border)',
            borderRadius: 'var(--radius-sm)',
          }}
        >
          <span className="meta-fine">Matrix conditions:</span>
          {matrixWeatherOptions.map(opt => (
            <label
              key={opt.id}
              className="row"
              style={{ gap: 5, cursor: 'pointer' }}
              title={`Weather id ${opt.id} — applied frozen before each pass.`}
            >
              <input
                type="checkbox"
                checked={matrixWeathers.includes(opt.id)}
                disabled={busy}
                onChange={() => onToggleMatrixWeather(opt.id)}
              />
              {opt.label}
            </label>
          ))}
          <label className="row" style={{ gap: 6 }}>
            <span className="meta-fine">Runs each:</span>
            <input
              type="number"
              min={1}
              max={matrixMaxReps}
              value={matrixReps}
              disabled={busy}
              onChange={e => {
                const n = Number(e.target.value);
                onMatrixRepsChange(Number.isFinite(n) ? n : 1);
              }}
              style={{ width: 56 }}
            />
          </label>
          <span className="meta-fine">
            {`→ ${matrixWeathers.length * matrixReps} run${matrixWeathers.length * matrixReps === 1 ? '' : 's'}`}
          </span>
        </div>
      )}
    </div>
  );
}