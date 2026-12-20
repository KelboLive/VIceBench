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
      <h3>Tagging runs</h3>
      {activeTest === null ? (
        <>
          <div className="banner warn">
            ◆&nbsp;
            <span>
              The tagged session <span className="mono">{activeAb.test_id}</span> no longer
              exists — clear the tag to stop attributing runs to it.
            </span>
          </div>
          <button type="button" className="btn small ghost" disabled={busy} onClick={onClearTag}>
            Clear tag
          </button>
        </>
      ) : (
        <>
          <p className="desc mt-0">
            Every run you start is tagged with <b>{activeTest.scene_name}</b> — option{' '}
            <b>{armLabel(activeTest, activeAb.arm_id)}</b>. Switch options or clear the tag below;
            the tag persists across runs.
          </p>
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
              disabled={busy || suite.active}
              title={
                suite.active
                  ? 'A suite is already running — let it finish or cancel it first.'
                  : `Queue ${activeTest.repetitions} runs of ${activeTest.scene_name} back to back`
              }
              onClick={onRunSession}
            >
              Run {activeTest.repetitions}×
            </button>
            <button type="button" className="btn small ghost" disabled={busy} onClick={onClearTag}>
              Stop tagging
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
            “Run {activeTest.repetitions}×” queues this session's repetitions of the pinned scene
            back to back. When a suite finishes with an option still short of runs, the tag moves
            to the next option that needs runs — change the environment, restart the game, and run
            again. The verdict is notified once every option has its runs.
          </p>
        </>
      )}
    </div>
  );
}