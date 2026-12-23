/**
 * The shareable report for a settings sweep: the checked History runs that
 * share one `Now`/`Reset` setting, laid out exactly like
 * `MultiCompareReportCard`'s run comparison — reused via its `labelFor`/
 * `title` overrides — but sorted by the setting's value (numeric when every
 * value parses as a number, else alphabetic) and labeled with that value
 * instead of a build name.
 *
 * The value for each run comes from `RunRecord.effective_settings.values`,
 * the whole settings picture captured at the run's start — no separate
 * "which sweep was this part of" tag is needed (see `lib/sweep.ts`).
 */
import type { ReactElement } from 'react';
import type { RunRecord } from '../lib/api';
import { sortBySweepValue, sweepValueOf } from '../lib/sweep';
import { MultiCompareReportCard } from './MultiCompareReportCard';

export function SweepReportCard({
  runs,
  settingLabel,
  settingKey,
  runnerName,
}: {
  /** The runs to compare — any count >= 2; sorted here by the setting's value. */
  runs: RunRecord[];
  /** The setting's display label (e.g. "Window mode"), for the heading. */
  settingLabel: string;
  settingKey: string;
  runnerName: (record: RunRecord) => string;
}): ReactElement {
  const sorted = sortBySweepValue(runs, settingKey);
  return (
    <MultiCompareReportCard
      runs={sorted}
      runnerName={runnerName}
      title={`Settings sweep — ${settingLabel}`}
      labelFor={record => sweepValueOf(record, settingKey) ?? '(no value)'}
    />
  );
}
