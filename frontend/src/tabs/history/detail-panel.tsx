/**
 * The run detail panel: one run's frame-time graph (time series or
 * distribution), the per-pass measurement windows (the run split into four
 * equal segments with per-segment stats), opened via the row's "Graph"
 * button, plus the Copy Summary / Share / close controls. Split out of
 * `History.tsx`; the tab file owns the detail loading state and the share
 * modal, the panel owns its own layout.
 */
import type { ReactElement } from 'react';
import type { RunDetail } from '../../lib/api';
import type { SparkMode } from '../../state';
import { FrameGraph } from '../../components/FrameGraph';
import { EmptyNote } from '../../components/EmptyNote';
import { Tooltip } from '../../components/Tooltip';
import { FrameHistogram } from './histogram';
import { LowPctHistoryChart } from './low-pct-chart';
import { buildLabel } from './helpers';
import { CloseIcon, CopyIcon, DownloadIcon, FilmIcon, ShareIcon } from './icons';

export function DetailPanel({
  detail,
  detailMode,
  onDetailMode,
  copied,
  onCopySummary,
  onShare,
  onExportCsv,
  onExportJson,
  onClose,
  sparkMode,
}: {
  /** The loaded detail for the open run, or null while loading / on failure. */
  detail: RunDetail | null;
  /** 'series' = time series, 'hist' = distribution, 'lows' = 1%/0.1% low over time. */
  detailMode: 'series' | 'hist' | 'lows';
  onDetailMode: (mode: 'series' | 'hist' | 'lows') => void;
  /** Brief "Copied" feedback on the Copy Summary button. */
  copied: boolean;
  onCopySummary: () => void;
  onShare: () => void;
  /** Raw-data export: the per-sample series + summary stats as CSV. */
  onExportCsv: () => void;
  /** Raw-data export: the full run detail as one JSON file. */
  onExportJson: () => void;
  onClose: () => void;
  sparkMode: SparkMode;
}): ReactElement {
  const detailRecord = detail?.record ?? null;
  return (
    <div className="card">
      <div className="row mb-8">
        <h3 className="m-0 icon-h">
          <FilmIcon />
          {detailRecord !== null
            ? `${detailRecord.scene_name} — ${buildLabel(detailRecord)}`
            : 'Run detail'}
        </h3>
        <span className="spacer" />
        <div className="sparktoggle">
          <button
            type="button"
            className={detailMode === 'series' ? 'on' : ''}
            aria-pressed={detailMode === 'series'}
            onClick={() => onDetailMode('series')}
          >
            Time series
          </button>
          <button
            type="button"
            className={detailMode === 'hist' ? 'on' : ''}
            aria-pressed={detailMode === 'hist'}
            onClick={() => onDetailMode('hist')}
          >
            Distribution
          </button>
          <button
            type="button"
            className={detailMode === 'lows' ? 'on' : ''}
            aria-pressed={detailMode === 'lows'}
            onClick={() => onDetailMode('lows')}
          >
            Lows over time
          </button>
        </div>
        {copied && <span className="meta-fine">Copied</span>}
        <Tooltip content="Copy a plain-text summary of this run">
          <button
            type="button"
            className="hr-icon-btn"
            disabled={detail === null}
            aria-label="Copy Summary"
            onClick={onCopySummary}
          >
            <CopyIcon />
          </button>
        </Tooltip>
        <Tooltip content="Open a shareable report card for this run">
          <button
            type="button"
            className="hr-icon-btn"
            disabled={detail === null}
            aria-label="Share"
            onClick={onShare}
          >
            <ShareIcon />
          </button>
        </Tooltip>
        <Tooltip content="Export this run's per-sample series and summary stats as CSV">
          <button
            type="button"
            className="hr-icon-btn"
            disabled={detail === null}
            aria-label="Export CSV"
            onClick={onExportCsv}
          >
            <DownloadIcon />
          </button>
        </Tooltip>
        <Tooltip content="Export this run's full detail (samples, hitches, stats) as JSON">
          <button
            type="button"
            className="hr-icon-btn"
            disabled={detail === null}
            aria-label="Export JSON"
            onClick={onExportJson}
          >
            <DownloadIcon />
          </button>
        </Tooltip>
        <Tooltip content="Close">
          <button type="button" className="hr-icon-btn" aria-label="Close run detail" onClick={onClose}>
            <CloseIcon />
          </button>
        </Tooltip>
      </div>

      {detailRecord !== null && (
        <div className="meta-fine mb-8">
          Scene hash <span className="mono">{detailRecord.scene_macro_hash}</span>
        </div>
      )}

      {detailRecord !== null &&
        (detailRecord.stats.bottleneck.gpu_bound_percent !== null ||
          detailRecord.stats.bottleneck.cpu_bound_percent !== null ||
          detailRecord.stats.bottleneck.balanced_percent !== null) && (
          <div className="meta-fine mb-8">
            GPU-bound{' '}
            <span className="mono">
              {(detailRecord.stats.bottleneck.gpu_bound_percent ?? 0).toFixed(0)}%
            </span>{' '}
            of this run · CPU-bound{' '}
            <span className="mono">
              {(detailRecord.stats.bottleneck.cpu_bound_percent ?? 0).toFixed(0)}%
            </span>{' '}
            · balanced{' '}
            <span className="mono">
              {(detailRecord.stats.bottleneck.balanced_percent ?? 0).toFixed(0)}%
            </span>
          </div>
        )}

      {detailRecord !== null && detailRecord.background_stats !== null && (
        <div className="meta-fine mb-8">
          Background load — avg CPU{' '}
          <span className="mono">{detailRecord.background_stats.avg_cpu_percent.toFixed(1)}%</span> ·
          peak <span className="mono">{detailRecord.background_stats.peak_cpu_percent.toFixed(1)}%</span>{' '}
          · avg RAM{' '}
          <span className="mono">{Math.round(detailRecord.background_stats.avg_ram_mb)} MB</span> ·
          peak <span className="mono">{Math.round(detailRecord.background_stats.peak_ram_mb)} MB</span>{' '}
          · <span className="mono">{detailRecord.background_stats.sample_count}</span> samples
          {detailRecord.contaminated && (
            <span className="muted">
              {' '}— contaminated: this run is excluded from A/B, drift, and repeatability comparisons
            </span>
          )}
        </div>
      )}

      {detail === null ? (
        <div className="meta-fine">Loading run detail…</div>
      ) : detailMode === 'lows' ? (
        <LowPctHistoryChart history={detailRecord?.low_pct_history ?? []} />
      ) : detail.samples.length === 0 ? (
        <EmptyNote>No per-frame samples saved for this run.</EmptyNote>
      ) : (
        <>
          {detailMode === 'hist' ? (
            <FrameHistogram samples={detail.samples} />
          ) : (
            <>
              <FrameGraph samples={detail.samples} mode={sparkMode} />
              <div className="legend">
                <span>
                  <span className="sw" style={{ background: 'var(--accent)' }} />
                  Frame time (ms)
                </span>
              </div>
            </>
          )}
          {detail.segments.length > 0 && (
            <div className="table-scroll mt-10">
              <table>
                <thead>
                  <tr>
                    <th>Pass</th>
                    <th>Avg FPS</th>
                    <th>1% Low</th>
                    <th>Hitches</th>
                    <th>Frame share</th>
                  </tr>
                </thead>
                <tbody>
                  {detail.segments.map(seg => (
                    <tr key={seg.index}>
                      <td>
                        <b>{seg.index + 1}</b>
                        <span className="muted ml-6">
                          {seg.index === 0 ? 'first quarter' : seg.index === 3 ? 'last quarter' : `quarter ${seg.index + 1}`}
                        </span>
                      </td>
                      <td className="num">{seg.stats.avg_fps.toFixed(1)}</td>
                      <td className="num">{seg.stats.low_1pct_fps.toFixed(1)}</td>
                      <td className="num">{seg.stats.hitch_count}</td>
                      <td className="num">{seg.frame_share_percent.toFixed(1)}%</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </>
      )}

      {detail !== null && detail.metrics.length > 0 && (
        <div style={{ marginTop: 14 }}>
          <div className="meta-fine" style={{ marginBottom: 6 }}>
            Collected metrics (probe side-channel)
          </div>
          <div className="table-scroll">
            <table>
              <thead>
                <tr>
                  <th>Metric</th>
                  <th>Samples</th>
                  <th>Min</th>
                  <th>Avg</th>
                  <th>Max</th>
                </tr>
              </thead>
              <tbody>
                {detail.metrics.map(m => (
                  <tr key={m.metric}>
                    <td>
                      <b>{m.metric}</b>
                    </td>
                    <td className="num">{m.sample_count}</td>
                    <td className="num">{m.min.toFixed(2)}</td>
                    <td className="num">{m.avg.toFixed(2)}</td>
                    <td className="num">{m.max.toFixed(2)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          {detail.metrics_skipped > 0 && (
            <div className="meta-fine" style={{ marginTop: 6 }}>
              {detail.metrics_skipped} malformed line{detail.metrics_skipped === 1 ? '' : 's'} skipped
              across the run's collector files.
            </div>
          )}
        </div>
      )}
    </div>
  );
}