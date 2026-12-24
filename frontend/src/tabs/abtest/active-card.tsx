/**
 * The "Tagging runs" card: the active A/B tagging state — which session and
 * option new runs are attributed to, the option switcher, the "Run N×" suite
 * button, the live suite progress line, and the clear-tag control (plus the
 * orphaned-session banner when the tagged session is gone). Split out of
 * `AbTest.tsx`; pure presentational, every action arrives as a callback prop.
 */
import type { ReactElement } from 'react';
import type { AbTest, ActiveAb, SuiteStatus } from '../../lib/api';
import { Dropdown, type DDOption } from '../../components/Dropdown';
import { WarnBanner } from '../../components/WarnBanner';
import { FlagIcon, PlayerPlayIcon, PlayerStopIcon } from './icons';

export function ActiveCard({
  activeAb,
  activeTest,
  busy,
  suite,
  suiteIsAb,
  activeArmOptions,
  armLabel,
  onSetArm,
  onRunSession,
  onClearTag,
  onCancelSuite,
}: {
  /** The active tagging state (non-null — the card only renders when set). */
  activeAb: ActiveAb;
  /** The tagged session, or null when it no longer exists. */
  activeTest: AbTest | null;
  busy: boolean;
  /** The current suite status, for the live progress line. */
  suite: SuiteStatus;
  /** Whether the running suite is this session's "Run N×" suite. */
  suiteIsAb: boolean;
  activeArmOptions: DDOption[];
  /** Resolve an arm id to its display label within a session. */
  armLabel: (test: AbTest, armId: string) => string;
  onSetArm: (armId: string) => void;
  onRunSession: () => void;
  onClearTag: () => void;
  onCancelSuite: () => void;
}): ReactElement {
  return (
    <div className="card">
      <h3>Comparing now</h3>
      {activeTest === null ? (
        <>
          <WarnBanner>
            This comparison was deleted. Stop it, so new runs don’t count for it.
          </WarnBanner>
          <button type="button" className="btn small ghost" disabled={busy} onClick={onClearTag}>
            Stop
          </button>
        </>
      ) : (
        <>
          <p className="desc mt-0">
            Set the game up for <b>{armLabel(activeTest, activeAb.arm_id)}</b>, then run it. Every run of{' '}
            <b>{activeTest.scene_name}</b> counts for it until you stop.
          </p>
          <div className="abx-chip-row mb-10">
            <span className={activeAb.arm_id === activeTest.control_arm_id ? 'abx-chip static control' : 'abx-chip static'}>
              {activeAb.arm_id === activeTest.control_arm_id && <FlagIcon size={12} />}
              {armLabel(activeTest, activeAb.arm_id)}
            </span>
          </div>
          <div className="row">
            <Dropdown
              value={activeAb.arm_id}
              options={activeArmOptions}
              disabled={busy}
              ariaLabel="Active option"
              onChange={onSetArm}
            />
            <button
              type="button"
              className="btn small teal"
              style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}
              disabled={busy || suite.active}
              title={
                suite.active
                  ? 'A suite is already running — let it finish or cancel it first.'
                  : `Queue ${activeTest.repetitions} runs of ${activeTest.scene_name} back to back`
              }
              onClick={onRunSession}
            >
              <PlayerPlayIcon size={13} /> Run {activeTest.repetitions}×
            </button>
            <button
              type="button"
              className="btn small ghost"
              style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}
              disabled={busy}
              onClick={onClearTag}
            >
              <PlayerStopIcon size={13} /> Stop
            </button>
          </div>
          {/* Live progress while this session's "Run N×" suite runs — the
              same derivation the Dashboard uses to tell an A/B suite from
              the reference suite (current scene == the tagged session's
              pinned scene). Keeps the flow visible on this tab too. */}
          {suiteIsAb && (
            <div className="row mt-10">
              <strong>
                {`A/B suite: scene ${suite.total - suite.remaining} of ${suite.total} — running ${suite.current_scene ?? ''}`}
              </strong>
              <button type="button" className="btn danger" disabled={busy} onClick={onCancelSuite}>
                Cancel Suite
              </button>
            </div>
          )}
          <p className="desc mb-0">
            When its runs are done, the next option is up: change what you’re comparing, restart the game,
            and run again. You’re told when every option has its runs.
          </p>
        </>
      )}
    </div>
  );
}