/**
 * The scene / run controls card: the scene picker + duration field, the HUD
 * toggle (Start/Stop now live on the dashboard hero, the tab's one primary
 * action), the Kerosene warning for vehicle scenes, the
 * checkpoint-confirm banner (auto-apply + settle countdown or the manual
 * "in position?" gate), the scene-layer relaunch gap banner, and the
 * progress of an active suite (Automation queues them). Split out of `Dashboard.tsx`; the tab file owns the
 * draft state and every command callback, the card owns its own layout.
 *
 * The build tag and driver fields live in a collapsed "Advanced" group: they
 * are stamped onto every run's record, but the metabar already shows both
 * values and the driver is auto-read from the GPU, so the daily-use row stays
 * down to the two knobs that change what the run *does* (scene, duration).
 */
import { useState, type ReactElement } from 'react';
import type { AutoApply, CreatorRunPhase, SuiteStatus } from '../../lib/api';
import { Dropdown, type DDOption } from '../../components/Dropdown';
import { Disclosure } from '../../components/Disclosure';
import { WarnBanner } from '../../components/WarnBanner';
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
  checkpointPending,
  autoApply,
  settleRemaining,
  suite,
  suiteHeading,
  /** The selected scene's starting checkpoint ('' when no scene selected). */
  startingCheckpoint,
  creatorRelaunch,
  creatorRelaunchColdLaunch,
  runnerValue,
  relaunchLayerName,
  sceneName,
  /** The selected scene spawns a vehicle but no Kerosene addon folder is set. */
  vehicleNeedsKerosene,
  busy,
  onToggleHud,
  onConfirmCheckpoint,
  onCancelCheckpoint,
  onCancelSuite,
  onCancelRelaunch,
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
  checkpointPending: boolean;
  autoApply: AutoApply | null;
  /** Non-null only while a verified checkpoint's settle window counts down. */
  settleRemaining: number | null;
  suite: SuiteStatus;
  /** "Reference suite" or "A/B suite — option <arm>". */
  suiteHeading: string;
  startingCheckpoint: string;
  creatorRelaunch: CreatorRunPhase | null;
  /** True while `creatorRelaunch` is pending and nothing was attached when it
   * was armed (a cold boot) — picks the banner's cold-start-aware copy. */
  creatorRelaunchColdLaunch: boolean;
  runnerValue: string;
  relaunchLayerName: string;
  sceneName: string | null;
  vehicleNeedsKerosene: boolean;
  busy: boolean;
  onToggleHud: () => void;
  onConfirmCheckpoint: () => void;
  onCancelCheckpoint: () => void;
  onCancelSuite: () => void;
  onCancelRelaunch: () => void;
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
        <WarnBanner className="mt-12">
          <b>Vehicle needs Kerosene</b> — this scene spawns a vehicle, but no
          Kerosene addon folder is configured. The vehicle step will fail
          until you set one in App settings → Paths (or install Kerosene);
          the rest of the scene still runs.
        </WarnBanner>
      )}

      {/* ── Advanced: build tag + driver override ──────────────────────── */}
      {/* Both are stamped onto every run's record, but neither changes what
          the run does — and the status bar above already shows the values in
          effect (the driver is auto-read from the GPU), so they stay out of
          the daily-use row. */}
      <Disclosure
        title="Advanced — build tag & driver"
        collapsed={!advancedOpen}
        onToggle={() => setAdvancedOpen(v => !v)}
        variant="nested"
        className="mt-12"
      >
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
          shown in the bar above.
        </p>
      </Disclosure>

      {/* ── Checkpoint confirm (per egui checkpoint_confirm_row) ──────── */}
      {checkpointPending && (
        <div className="banner warn mt-12">
          <div style={{ flex: 1, minWidth: 0 }}>
            {autoApply !== null && (
              <div style={{ marginBottom: 6, color: autoApply.applied ? 'var(--good)' : undefined }}>
                {autoApply.applied
                  ? 'The scene is in place.'
                  : settleRemaining !== null
                    ? // Auto-confirm converged onto the settle path even though the
                      // apply failed — "set it up manually" would contradict the
                      // countdown, so say the run starts anyway.
                      `Couldn't auto-apply the starting state (${autoApply.error ?? 'unknown error'}) — the run starts anyway.`
                    : `Couldn't auto-apply the starting state (${autoApply.error ?? 'unknown error'}) — set it up manually.`}
              </div>
            )}
            <div className="row">
              <span>
                {suite.active
                  ? `${suiteHeading}, scene ${suite.total - suite.remaining} of ${suite.total} (${suite.current_scene ?? ''}): `
                  : ''}
                {settleRemaining !== null
                  ? `Starting in ${Math.max(1, Math.ceil(settleRemaining))}s…`
                  : startingCheckpoint.trim() === ''
                    ? autoApply === null
                      ? 'Putting the scene in place in the game…'
                      : 'In position?'
                    : `This scene starts at: ${startingCheckpoint}. In position?`}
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
      {creatorRelaunch !== null && creatorRelaunch !== 'Running' && creatorRelaunch !== 'SettingUp' && (
        <div className="banner warn mt-12">
          <div style={{ flex: 1, minWidth: 0 }}>
            {creatorRelaunch === 'WaitGameClose'
              ? `Close ${runnerValue} — VIceBench will relaunch ${relaunchLayerName} for "${sceneName ?? 'the scene'}" as soon as it exits.`
              : creatorRelaunchColdLaunch
                ? `Launching ${relaunchLayerName} for "${sceneName ?? 'the scene'}" — the run starts a little after the game is detected, giving it time to finish loading.`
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

      {/* ── Suite progress ───────────────────────────────────────── */}
      {!checkpointPending && suite.active && (
        <div className="row mt-12">
          <strong>
            {`${suiteHeading}: scene ${suite.total - suite.remaining} of ${suite.total} — running ${suite.current_scene ?? ''}`}
          </strong>
          <button type="button" className="btn danger" disabled={busy} onClick={onCancelSuite}>
            Cancel Suite
          </button>
        </div>
      )}
    </div>
  );
}