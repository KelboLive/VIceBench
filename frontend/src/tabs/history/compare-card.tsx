/**
 * The "Compare builds" card: frontend-only side-by-side comparison of the
 * checked runs, with the first checked run as the baseline. Split out of
 * `History.tsx`; the fairness warnings (macro/settings/build/hardware/driver
 * disagreement) and the % delta cells are pure derivation over the checked
 * set, so the card does them itself.
 *
 * The compare panel intentionally does NOT port `noise_band` or
 * `shortlog_between` (not ported to Tauri); `macro_mismatch_warnings` is.
 */
import { useEffect, useState, type ReactElement } from 'react';
import { api, type RunRecord, type Snapshot, type Stats } from '../../lib/api';
import { deltaColor, fmtMmSs, fmtRunDate, fmtSignedPct } from '../../lib/format';
import { Pill } from '../../components/Pill';
import { Tooltip } from '../../components/Tooltip';
import { EmptyNote, CompareIcon } from '../../components/EmptyNote';
import { WarnBanner } from '../../components/WarnBanner';
import { ReportModal } from '../../components/ReportModal';
import { MultiCompareReportCard } from '../../components/MultiCompareReportCard';
import { SweepReportCard } from '../../components/SweepReportCard';
import { WeatherMatrixReportCard } from '../../components/WeatherMatrixReportCard';
import { Dropdown } from '../../components/Dropdown';
import { buildLabel, settingsDiffer } from './helpers';
import { distinctWeathers } from '../../lib/weatherMatrix';
import { OverlayGraph, type OverlaySeries } from './overlay-graph';

/** Every setting key every checked run captured a value for, in label order —
 *  the candidates offered for "view as settings sweep". A run with no
 *  `effective_settings` (recorded before that field existed) contributes
 *  nothing, so the set is the intersection across runs that have it; an
 *  empty set just means the picker has nothing to offer. */
function sweepableKeys(checked: RunRecord[]): string[] {
  const withSettings = checked.filter(r => r.effective_settings !== null);
  if (withSettings.length < 2) return [];
  let keys = new Set(Object.keys(withSettings[0].effective_settings?.values ?? {}));
  for (const r of withSettings.slice(1)) {
    const theirs = new Set(Object.keys(r.effective_settings?.values ?? {}));
    keys = new Set([...keys].filter(k => theirs.has(k)));
  }
  return [...keys].sort();
}

/** Distinct, colorblind-reasonable series colors — the four accent/status
 *  colors already in globals.css, so the overlay needs no new CSS. Caps the
 *  overlay at 4 runs: a 5th color would have to repeat or dilute, and 4
 *  overlaid curves is already close to the readable limit. */
const SERIES_COLORS = ['var(--accent)', 'var(--accent2)', 'var(--good)', 'var(--warn)'];
const OVERLAY_MAX = SERIES_COLORS.length;

/** Tooltip for the "Overlay graph" toggle, explaining the cap right where a
 *  user would hit it — at exactly OVERLAY_MAX checked (one more click away
 *  from the cap) and beyond it (already over, so the overlay is truncated).
 *  `undefined` below the cap, where the button needs no caveat. */
function overlayCapHint(checkedCount: number): string | undefined {
  if (checkedCount > OVERLAY_MAX) {
    return `Overlay graph only plots the first ${OVERLAY_MAX} checked runs — more curves on one chart stop being readable. Uncheck some above to overlay a different set.`;
  }
  if (checkedCount === OVERLAY_MAX) {
    return `That's the overlay limit (${OVERLAY_MAX} runs) — more curves on one chart stop being readable. Checking another run won't show in the overlay unless you uncheck one here first.`;
  }
  return undefined;
}

type ViewMode = 'table' | 'overlay';

/** One compare cell: value + % delta vs the baseline, toned by improvement. */
function MetricCell({
  record,
  baseline,
  get,
  higherIsBetter,
  fmt,
}: {
  record: RunRecord;
  baseline: RunRecord | null;
  get: (s: Stats) => number;
  higherIsBetter: boolean;
  fmt: (v: number) => string;
}): ReactElement {
  const v = get(record.stats);
  let delta: ReactElement | null = null;
  if (baseline !== null && record.id !== baseline.id) {
    const b = get(baseline.stats);
    if (Math.abs(b) > 1e-9) {
      const pct = ((v - b) / b) * 100;
      delta = (
        <span className="delta-pct" style={{ color: deltaColor(pct, higherIsBetter), marginLeft: 6 }}>
          {fmtSignedPct(pct)}
        </span>
      );
    }
  }
  return (
    <td className="num">
      {fmt(v)}
      {delta}
    </td>
  );
}

export function CompareCard({
  checked,
  runnerName,
}: {
  /** The checked runs, oldest first; the first is the baseline. */
  checked: RunRecord[];
  /** Resolve a record's runner to its display name. */
  runnerName: (record: RunRecord) => string;
}): ReactElement {
  const [sharing, setSharing] = useState(false);
  const [sweepSharing, setSweepSharing] = useState(false);
  const [sweepKey, setSweepKey] = useState('');
  const sweepKeys = sweepableKeys(checked);
  // A weather-matrix view needs the same "which setting varies" picker as a
  // sweep, but restricted to runs that also carry a captured weather — and
  // only worth offering once at least two distinct weathers are present
  // (one weather is just a sweep).
  const [wxSharing, setWxSharing] = useState(false);
  const [wxKey, setWxKey] = useState('');
  const weatherRuns = checked.filter(r => r.matrix_weather !== null);
  const wxKeys = distinctWeathers(weatherRuns).length >= 2 ? sweepableKeys(weatherRuns) : [];
  const baseline = checked.length >= 2 ? checked[0] : null;
  const [mode, setMode] = useState<ViewMode>('table');
  /** Per-frame samples for the overlay, keyed by run id — fetched on demand
   *  (same `get_run_detail` the detail panel uses) so switching to Table
   *  never pays for samples nobody's looking at, and runs stay cached across
   *  a Table ⇄ Overlay toggle. */
  const [sampleCache, setSampleCache] = useState<Map<string, Snapshot[]>>(new Map());

  // The overlay can't usefully show more than OVERLAY_MAX curves at once —
  // plot the first OVERLAY_MAX checked runs (checked's own order) and say so,
  // rather than silently dropping the rest or blocking the toggle outright.
  const overlayRuns = checked.slice(0, OVERLAY_MAX);
  const overlayRunIds = overlayRuns.map(r => r.id).join(',');

  useEffect(() => {
    if (mode !== 'overlay') return;
    const missing = overlayRuns.filter(r => !sampleCache.has(r.id));
    if (missing.length === 0) return;
    let cancelled = false;
    void Promise.all(
      missing.map(r =>
        api
          .getRunDetail(r.id)
          .then((d): [string, Snapshot[]] => [r.id, d.samples])
          .catch((): [string, Snapshot[]] => [r.id, []]),
      ),
    ).then(results => {
      if (cancelled) return;
      setSampleCache(prev => {
        // Only the ones on show: a long run has tens of thousands.
        const next = new Map([...prev].filter(([id]) => overlayRuns.some(r => r.id === id)));
        for (const [id, samples] of results) next.set(id, samples);
        return next;
      });
    });
    return () => {
      cancelled = true;
    };
    // Re-fetch only when the overlay's run selection or mode changes — not on
    // every `sampleCache` update (that would re-trigger itself: the `.then`
    // above calls `setSampleCache`, which is the state this effect reads).
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [mode, overlayRunIds]);

  // ── Fairness warnings (macro_mismatch_warnings, ported from egui) ───────
  // Only surface a warning when the checked set actually disagrees on a
  // factor that changes what the numbers mean. `noise_band` and
  // `shortlog_between` stay unported.
  const fairnessWarnings: Array<{ lead: string; body: string }> = [];
  if (checked.length >= 2) {
    const first = checked[0];
    if (checked.some(r => r.scene_macro_hash !== first.scene_macro_hash)) {
      fairnessWarnings.push({
        lead: 'Scene Replay',
        body: "These runs replayed different input for the same scene — their numbers aren't comparable.",
      });
    }
    if (checked.some(r => settingsDiffer(r.settings_snapshot, first.settings_snapshot))) {
      fairnessWarnings.push({
        lead: 'Settings',
        body: 'These runs used different settings — the FPS delta may be a settings difference, not hardware/build.',
      });
    }
    if (
      checked.some(
        r => r.build.git_describe !== first.build.git_describe || r.build.label !== first.build.label,
      )
    ) {
      fairnessWarnings.push({ lead: 'Builds', body: 'Different builds.' });
    }
    if (
      checked.some(
        r => r.hardware.cpu_name !== first.hardware.cpu_name || r.hardware.gpu_name !== first.hardware.gpu_name,
      )
    ) {
      fairnessWarnings.push({ lead: 'Hardware', body: 'Different hardware.' });
    }
    const drivers = new Set(
      checked.map(r => r.driver_version).filter((d): d is string => d !== null),
    );
    if (drivers.size > 1) {
      fairnessWarnings.push({ lead: 'Drivers', body: 'Different driver versions.' });
    }
    const contaminated = checked.filter(r => r.contaminated);
    if (contaminated.length > 0) {
      fairnessWarnings.push({
        lead: 'Background',
        body: `${contaminated.length === 1 ? 'One run was' : `${contaminated.length} runs were`} measured while background load competed for resources — unlike Repeatability/Watch/A-B, this comparison does not exclude them, so their numbers may not be reliable.`,
      });
    }
  }

  return (
    <div className="card">
      <div className="row mb-8">
        <h3 className="m-0 icon-h">
          <CompareIcon />
          Compare
        </h3>
        {checked.length >= 2 && (
          <>
            <span className="spacer" />
            {sweepKeys.length > 0 && (
              <>
                <Dropdown
                  value={sweepKey}
                  options={[
                    { value: '', label: 'View as settings sweep…' },
                    ...sweepKeys.map(k => ({ value: k, label: k })),
                  ]}
                  ariaLabel="Setting to view this comparison as a sweep of"
                  onChange={setSweepKey}
                />
                {sweepKey !== '' && (
                  <button
                    type="button"
                    className="btn small ghost"
                    onClick={() => setSweepSharing(true)}
                  >
                    Share as sweep
                  </button>
                )}
              </>
            )}
            {wxKeys.length > 0 && (
              <>
                <Dropdown
                  value={wxKey}
                  options={[
                    { value: '', label: 'View as weather matrix…' },
                    ...wxKeys.map(k => ({ value: k, label: k })),
                  ]}
                  ariaLabel="Setting to view this comparison as a weather matrix of"
                  onChange={setWxKey}
                />
                {wxKey !== '' && (
                  <button type="button" className="btn small ghost" onClick={() => setWxSharing(true)}>
                    Share as weather matrix
                  </button>
                )}
              </>
            )}
            <button type="button" className="btn small ghost" onClick={() => setSharing(true)}>
              Share this comparison
            </button>
            <div className="sparktoggle">
              <button type="button" className={mode === 'table' ? 'on' : ''} aria-pressed={mode === 'table'} onClick={() => setMode('table')}>
                Table
              </button>
              {(() => {
                const btn = (
                  <button
                    type="button"
                    className={mode === 'overlay' ? 'on' : ''}
                    aria-pressed={mode === 'overlay'}
                    onClick={() => setMode('overlay')}
                  >
                    Overlay graph
                  </button>
                );
                const hint = overlayCapHint(checked.length);
                return hint !== undefined ? <Tooltip content={hint}>{btn}</Tooltip> : btn;
              })()}
            </div>
          </>
        )}
      </div>
      {checked.length < 2 ? (
        <EmptyNote icon={<CompareIcon />}>
          Check two or more runs above to compare builds side by side.
        </EmptyNote>
      ) : (
        <>
          {fairnessWarnings.map(w => (
            <WarnBanner key={w.lead}>
              <b>{w.lead}</b> — {w.body}
            </WarnBanner>
          ))}
          {mode === 'overlay' ? (
            <>
              {checked.length > OVERLAY_MAX && (
                <div className="meta-fine mb-8">
                  Showing the first {OVERLAY_MAX} of {checked.length} checked runs — more curves on one chart stop
                  being readable, so uncheck some above to overlay a different set.
                </div>
              )}
              <OverlayGraph
                series={overlayRuns.map(
                  (record, i): OverlaySeries => ({
                    id: record.id,
                    label: `${record.scene_name} — ${fmtRunDate(record.started_at)}`,
                    color: SERIES_COLORS[i],
                    samples: sampleCache.get(record.id) ?? null,
                  }),
                )}
              />
            </>
          ) : (
          <div className="table-scroll">
            <table>
              <thead>
                <tr>
                  <th></th>
                  {checked.map(record => (
                    <th key={record.id}>
                      {buildLabel(record)}
                      {record.id === baseline?.id && (
                        <span style={{ textTransform: 'none', marginLeft: 6 }}>
                          <Pill tone="accent">Baseline</Pill>
                        </span>
                      )}
                      {record.contaminated && (
                        <span style={{ textTransform: 'none', marginLeft: 6 }}>
                          <Pill
                            tone="warn"
                            title="Measured while background load competed for resources — this comparison does not exclude it, so its numbers may not be reliable"
                          >
                            Contaminated
                          </Pill>
                        </span>
                      )}
                      <div className="muted" style={{ fontWeight: 400, textTransform: 'none' }}>
                        {record.scene_name} · {runnerName(record)}
                      </div>
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                <tr>
                  <td className="muted">Avg FPS</td>
                  {checked.map(record => (
                    <MetricCell
                      key={record.id}
                      record={record}
                      baseline={baseline}
                      get={s => s.avg_fps}
                      higherIsBetter
                      fmt={v => v.toFixed(1)}
                    />
                  ))}
                </tr>
                <tr>
                  <td className="muted">1% low</td>
                  {checked.map(record => (
                    <MetricCell
                      key={record.id}
                      record={record}
                      baseline={baseline}
                      get={s => s.low_1pct_fps}
                      higherIsBetter
                      fmt={v => v.toFixed(1)}
                    />
                  ))}
                </tr>
                <tr>
                  <td className="muted">Stutters</td>
                  {checked.map(record => (
                    <MetricCell
                      key={record.id}
                      record={record}
                      baseline={baseline}
                      get={s => s.hitch_count}
                      higherIsBetter={false}
                      fmt={v => String(Math.round(v))}
                    />
                  ))}
                </tr>
                <tr>
                  <td className="muted">Duration</td>
                  {checked.map(record => (
                    <MetricCell
                      key={record.id}
                      record={record}
                      baseline={baseline}
                      get={s => s.duration_s}
                      higherIsBetter={false}
                      fmt={v => fmtMmSs(v)}
                    />
                  ))}
                </tr>
                <tr>
                  <td className="muted">Driver</td>
                  {checked.map(record => (
                    <td key={record.id} className="muted">
                      {record.driver_version ?? '—'}
                    </td>
                  ))}
                </tr>
              </tbody>
            </table>
          </div>
          )}
        </>
      )}

      {sharing && checked.length >= 2 && (
        <ReportModal
          title="Run comparison — shareable report"
          baseName={`compare-${checked.length}-runs`}
          onClose={() => setSharing(false)}
        >
          <MultiCompareReportCard runs={checked} runnerName={runnerName} />
        </ReportModal>
      )}

      {sweepSharing && sweepKey !== '' && checked.length >= 2 && (
        <ReportModal
          title="Settings sweep — shareable report"
          baseName={`sweep-${sweepKey}-${checked.length}-runs`}
          onClose={() => setSweepSharing(false)}
        >
          <SweepReportCard
            runs={checked}
            settingKey={sweepKey}
            settingLabel={sweepKey}
            runnerName={runnerName}
          />
        </ReportModal>
      )}

      {wxSharing && wxKey !== '' && (
        <ReportModal
          title="Weather matrix — shareable report"
          baseName={`weather-matrix-${wxKey}-${weatherRuns.length}-runs`}
          onClose={() => setWxSharing(false)}
        >
          <WeatherMatrixReportCard runs={weatherRuns} settingKey={wxKey} settingLabel={wxKey} />
        </ReportModal>
      )}
    </div>
  );
}