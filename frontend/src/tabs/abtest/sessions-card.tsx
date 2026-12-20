/**
 * The "Sessions" card: one row per A/B session — scene + checkpoint, the
 * compare axis, the option labels with the baseline pill, the tagged/total
 * run count with the live tagging pill, created date, and the Tag runs /
 * Verdict / Delete action group. Split out of `AbTest.tsx`; pure
 * presentational, every action arrives as a callback prop.
 */
import type { ReactElement } from 'react';
import type { AbTest, ActiveAb, RunRecord } from '../../lib/api';
import { fmtRunDate } from '../../lib/format';
import { Pill } from '../../components/Pill';
import { EmptyNote } from '../../components/EmptyNote';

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
      <h3>Sessions</h3>
      {tests.length === 0 ? (
        <EmptyNote>No A/B sessions yet — create one below, then run the pinned scene once per option.</EmptyNote>
      ) : (
        <div className="table-scroll">
          <table>
            <thead>
              <tr>
                <th>Session</th>
                <th>Compare by</th>
                <th>Options</th>
                <th>Runs</th>
                <th>Created</th>
                <th></th>
              </tr>
            </thead>
            <tbody>
              {tests.map(test => {
                const runs = history.filter(r => r.ab_test_id === test.id);
                const isActive = activeAb !== null && activeAb.test_id === test.id;
                return (
                  <tr key={test.id}>
                    <td>
                      <b>{test.scene_name}</b>
                      <div className="mono muted" style={{ fontSize: 11 }}>{test.id}</div>
                      <div className="muted" style={{ fontSize: 11 }}>
                        Checkpoint: {test.scene_starting_checkpoint}
                      </div>
                    </td>
                    <td>
                      <Pill tone="accent">{test.axis}</Pill>
                      {test.axis === 'Settings' && test.target_setting !== null && (
                        <div className="muted mono" style={{ fontSize: 11 }}>{test.target_setting}</div>
                      )}
                    </td>
                    <td>
                      {test.arms.map(a => (
                        <span key={a.arm_id} style={{ marginRight: 6 }}>
                          {a.label}
                          {a.arm_id === test.control_arm_id && (
                            <span className="ml-4">
                              <Pill tone="accent">Baseline</Pill>
                            </span>
                          )}
                        </span>
                      ))}
                    </td>
                    <td className="num">
                      {runs.length} / {test.repetitions}
                      {isActive && (
                        <div className="mt-4">
                          <Pill tone="good">Tagging: {armLabel(test, activeAb?.arm_id ?? '')}</Pill>
                        </div>
                      )}
                    </td>
                    <td className="mono muted">{fmtRunDate(test.created_at)}</td>
                    <td>
                      <div className="row" style={{ gap: 6 }}>
                        {!isActive && (
                          <button
                            type="button"
                            className="btn small ghost"
                            disabled={busy}
                            onClick={() => onTagRuns(test)}
                          >
                            Tag runs
                          </button>
                        )}
                        <button
                          type="button"
                          className="btn small ghost"
                          aria-pressed={verdictId === test.id}
                          onClick={() => onToggleVerdict(test.id)}
                        >
                          Verdict
                        </button>
                        <button
                          type="button"
                          className="btn small ghost quiet danger-quiet"
                          disabled={busy}
                          onClick={() => onDeleteSession(test.id)}
                        >
                          Delete
                        </button>
                      </div>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
}