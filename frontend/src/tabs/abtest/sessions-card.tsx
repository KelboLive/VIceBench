/**
 * The "Sessions" card: one card per A/B session — an identity row (scene +
 * checkpoint + compare axis), the arm chips (baseline flagged), then a
 * hairline-separated row with the tagged/total progress track and the
 * Tag runs / Verdict / Delete icon actions. Split out of `AbTest.tsx`; pure
 * presentational, every action arrives as a callback prop.
 */
import type { ReactElement } from 'react';
import type { AbTest, ActiveAb, RunRecord } from '../../lib/api';
import { fmtRunDate } from '../../lib/format';
import { Pill } from '../../components/Pill';
import { COMPARE } from './meta';
import { FlagIcon, PlayerPlayIcon, ChartBarIcon, TrashIcon } from './icons';

export function SessionsCard({
  tests,
  history,
  activeAb,
  busy,
  verdictId,
  armLabel,
  onTagRuns,
  onToggleVerdict,
  onDeleteSession,
}: {
  tests: AbTest[];
  /** The loaded history, to count each session's tagged runs. */
  history: RunRecord[];
  /** The active tagging state, or null when nothing is tagged. */
  activeAb: ActiveAb | null;
  busy: boolean;
  /** The session whose verdict card is open, or null. */
  verdictId: string | null;
  /** Resolve an arm id to its display label within a session. */
  armLabel: (test: AbTest, armId: string) => string;
  onTagRuns: (test: AbTest) => void;
  onToggleVerdict: (id: string) => void;
  onDeleteSession: (id: string) => void;
}): ReactElement {
  return (
    <div className="card">
      <h3>Your comparisons</h3>
      {tests.map(test => {
          const runs = history.filter(r => r.ab_test_id === test.id);
          const isActive = activeAb !== null && activeAb.test_id === test.id;
          const wanted = test.repetitions * test.arms.length;
          const progressPct = wanted > 0 ? Math.min(100, (runs.length / wanted) * 100) : 0;
          return (
            <div key={test.id} className="abx-session">
              <div className="abx-session-top">
                <b>{test.scene_name}</b>
                <Pill tone="accent">{COMPARE.find(c => c.axis === test.axis)?.title ?? test.axis}</Pill>
                {test.axis === 'Settings' && test.target_setting !== null && (
                  <span className="meta-fine">{test.target_setting}</span>
                )}
                <span className="spacer" />
                <span className="mono muted" style={{ fontSize: 11 }}>{fmtRunDate(test.created_at)}</span>
              </div>

              <div className="abx-chip-row abx-session-chips">
                {test.arms.map(a => {
                  const isControl = a.arm_id === test.control_arm_id;
                  return (
                    <span key={a.arm_id} className={isControl ? 'abx-chip static control' : 'abx-chip static'}>
                      {isControl && <FlagIcon size={12} />}
                      {a.label}
                    </span>
                  );
                })}
              </div>

              <div className="abx-session-bottom">
                <span
                  className="abx-progress-track"
                  title={`${runs.length} of ${wanted} runs done`}
                >
                  <span className="abx-progress-fill" style={{ width: `${progressPct}%` }} />
                </span>
                <span className="mono muted" style={{ fontSize: 11.5, whiteSpace: 'nowrap' }}>
                  {runs.length} of {wanted} runs
                </span>
                {isActive && <Pill tone="good">Next: {armLabel(test, activeAb?.arm_id ?? '')}</Pill>}
                <div className="abx-icon-actions">
                  {!isActive && (
                    <button
                      type="button"
                      className="abx-icon-btn"
                      disabled={busy}
                      title="Count the runs you start from now on"
                      onClick={() => onTagRuns(test)}
                    >
                      <PlayerPlayIcon /> Continue
                    </button>
                  )}
                  <button
                    type="button"
                    className="abx-icon-btn"
                    aria-pressed={verdictId === test.id}
                    onClick={() => onToggleVerdict(test.id)}
                  >
                    <ChartBarIcon /> Result
                  </button>
                  <button
                    type="button"
                    className="abx-icon-btn danger"
                    disabled={busy}
                    onClick={() => onDeleteSession(test.id)}
                  >
                    <TrashIcon /> Delete
                  </button>
                </div>
              </div>
            </div>
          );
        })}
    </div>
  );
}
