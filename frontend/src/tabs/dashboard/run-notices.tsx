/**
 * What the Dashboard has to say about a run on its way: a scene that needs
 * Kerosene, the "in position?" question or its countdown, the game being
 * (re)launched, and how far a row of runs is. Pure presentational.
 */
import type { ReactElement } from 'react';
import type { AutoApply, CreatorRunPhase, SuiteStatus } from '../../lib/api';
import { PluginLink } from '../../components/PluginLink';
import { WarnBanner } from '../../components/WarnBanner';

export function RunNotices({
  checkpointPending,
  autoApply,
  settleRemaining,
  suite,
  suiteHeading,
  startingCheckpoint,
  creatorRelaunch,
  creatorRelaunchColdLaunch,
  runnerValue,
  relaunchLayerName,
  sceneName,
  vehicleNeedsKerosene,
  busy,
  onConfirmCheckpoint,
  onCancelCheckpoint,
  onCancelSuite,
  onCancelRelaunch,
}: {
  checkpointPending: boolean;
  autoApply: AutoApply | null;
  /** Non-null only while a verified checkpoint's settle window counts down. */
  settleRemaining: number | null;
  suite: SuiteStatus;
  /** What the row of runs is: "Test", "Reference scenes". */
  suiteHeading: string;
  /** The selected scene's starting checkpoint ('' when no scene is). */
  startingCheckpoint: string;
  creatorRelaunch: CreatorRunPhase | null;
  /** The game wasn't open when the relaunch was asked for. */
  creatorRelaunchColdLaunch: boolean;
  runnerValue: string;
  relaunchLayerName: string;
  sceneName: string | null;
  /** The selected scene spawns a vehicle, and Kerosene isn't there. */
  vehicleNeedsKerosene: boolean;
  busy: boolean;
  onConfirmCheckpoint: () => void;
  onCancelCheckpoint: () => void;
  onCancelSuite: () => void;
  onCancelRelaunch: () => void;
}): ReactElement {
  return (
    <div className="run-notices">
      {/* ── Kerosene warning (soft failure — the scene still runs) ─────── */}
      {/* Mirrors the Scenes tab's "Vehicle needs Kerosene" pill: the vehicle
          step fails without a Kerosene addon folder, but the rest of the
          scene runs — so this warns on the start path and never blocks Start
          (contrast: a missing layer is a hard refusal). */}
      {vehicleNeedsKerosene && (
        <WarnBanner>
          <span>
            <b>Vehicle needs Kerosene.</b> The rest of the scene still runs.{' '}
            <PluginLink plugin="plugin-kerosene">Install it</PluginLink>
          </span>
        </WarnBanner>
      )}

      {/* ── Checkpoint confirm (per egui checkpoint_confirm_row) ──────── */}
      {checkpointPending && (
        <div className="banner warn">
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
                  ? `${suiteHeading}, run ${suite.total - suite.remaining} of ${suite.total} (${suite.current_scene ?? ''}): `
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
                  {suite.active ? 'Cancel them all' : 'Cancel'}
                </button>
              ) : (
                // Manual fallback: apply failed or nothing was attempted, so
                // the person confirms (or cancels) themselves.
                <>
                  <button type="button" className="btn primary" disabled={busy} onClick={onConfirmCheckpoint}>
                    Yes, Start
                  </button>
                  <button type="button" className="btn" disabled={busy} onClick={onCancelCheckpoint}>
                    {suite.active ? 'Cancel them all' : 'Cancel'}
                  </button>
                </>
              )}
            </div>
          </div>
        </div>
      )}

      {/* ── Scene-layer relaunch gap (mirrors the backend toasts) ─────── */}
      {creatorRelaunch !== null && creatorRelaunch !== 'Running' && creatorRelaunch !== 'SettingUp' && (
        <div className="banner warn">
          <div style={{ flex: 1, minWidth: 0 }}>
            {creatorRelaunch === 'WaitGameClose'
              ? `Close ${runnerValue} — VIceBench will relaunch ${relaunchLayerName} for "${sceneName ?? 'the scene'}" as soon as it exits.`
              : creatorRelaunchColdLaunch
                ? `Launching ${relaunchLayerName} for "${sceneName ?? 'the scene'}" — the run starts a little after the game is detected, giving it time to finish loading.`
                : `Relaunching ${relaunchLayerName} for "${sceneName ?? 'the scene'}" — the run starts as soon as the game is detected.`}
          </div>
          {/* Escape hatch: a relaunch that never attaches (failed or
              abandoned launch) would otherwise wedge the app until restart.
              Hidden while a suite is active — the suite row's Cancel them all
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
        <div className="banner">
          <span>
            <b>{suiteHeading}</b>, run {suite.total - suite.remaining} of {suite.total}
            {suite.current_scene === null ? '' : `: ${suite.current_scene}`}
          </span>
          <span className="spacer" />
          <button type="button" className="btn" disabled={busy} onClick={onCancelSuite}>
            Cancel them all
          </button>
        </div>
      )}
    </div>
  );
}
