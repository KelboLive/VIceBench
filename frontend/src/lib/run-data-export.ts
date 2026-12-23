/**
 * Per-run raw data export: turns a loaded `RunDetail` (History's detail
 * panel already fetches this for the frame graph/histogram/lows chart — see
 * `tabs/history/detail-panel.tsx`) into plain CSV/JSON a spreadsheet or
 * script can read, since `report-export.ts`'s PNG/HTML only produce a
 * shareable picture.
 *
 * Two shapes, mirroring what the task actually asked for:
 * - "Export CSV": the full per-sample series (one row per `Snapshot` — fps,
 *   frame_ms, CPU/RAM/VRAM, NVIDIA GPU telemetry) as one file, plus the run's
 *   summary stats (avg fps, 1%/0.1% low, hitches, CPU/VRAM/RAM/GPU, ...) as
 *   a second, small file — two separate save dialogs, since CSV can't
 *   naturally nest the two. The CSV column names mirror `samples.csv`/
 *   `run.json` on disk, so an export and the saved file agree.
 * - "Export JSON": one file with everything (record, samples, hitches)
 *   nested, since JSON has no such limit.
 *
 * Saving goes through `api.exportTextFileDialog` — the same "text to a
 * path the person picks" primitive `report-export.ts`'s
 * `exportReportHtml` uses (`export_text_file_dialog` is its content-neutral
 * sibling in `commands/misc.rs`), so this stays consistent with the app's
 * existing file-producing actions instead of inventing a Blob/download-link
 * path that only works in a browser tab, not the Tauri webview.
 */
import { api } from './api';
import type { RunDetail, RunRecord, Snapshot } from './api';
import { buildLabel } from './format';

/** Quotes a CSV field per RFC 4180 whenever it contains a comma, quote, or
 *  newline (scene names and free-text fields can contain any of these) —
 *  any embedded quote is doubled. Plain fields are left unquoted. */
function csvField(value: string | number | boolean | null | undefined): string {
  const s = value === null || value === undefined ? '' : String(value);
  return /[",\r\n]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s;
}

function csvRow(fields: Array<string | number | boolean | null | undefined>): string {
  return fields.map(csvField).join(',');
}

/** Builds a CSV document (CRLF line endings, trailing newline) from a header
 *  row and data rows, quoting fields that need it. */
function toCsv(
  headers: string[],
  rows: Array<Array<string | number | boolean | null | undefined>>,
): string {
  return [headers, ...rows].map(csvRow).join('\r\n') + '\r\n';
}

/** Columns pulled straight off `Snapshot` — the same per-sample fields
 *  `FrameGraph`/`FrameHistogram`/`LowPctHistoryChart` already chart from
 *  `RunDetail.samples`, just as rows instead of a graph. */
const SAMPLE_COLUMNS = [
  't_ms',
  'fps',
  'frame_ms',
  'cpu_process_percent',
  'cpu_system_percent',
  'ram_process_mb',
  'ram_system_used_mb',
  'vram_used_mb',
  'vram_budget_mb',
  'vram_valid',
] as const satisfies ReadonlyArray<keyof Snapshot>;

/** The per-sample GPU telemetry, flattened into the same `gpu_*` column
 *  names and order `samples.csv` uses on disk (the backend's `SnapshotRow`
 *  in metrics.rs) — the export mirrors the saved file rather than silently
 *  dropping readings the JSON export keeps. `null` (unavailable) writes an
 *  empty cell, never a plausible-looking 0. */
const SAMPLE_GPU_COLUMNS: ReadonlyArray<readonly [string, (s: Snapshot) => number | null]> = [
  ['gpu_util_percent', s => s.gpu.util_percent],
  ['gpu_power_watts', s => s.gpu.power_watts],
  ['gpu_core_clock_mhz', s => s.gpu.core_clock_mhz],
  ['gpu_mem_clock_mhz', s => s.gpu.mem_clock_mhz],
  ['gpu_temp_c', s => s.gpu.temp_c],
];

/** The run's full per-sample series as CSV — one row per `Snapshot`. Empty
 *  (header-only) when the run has no saved samples, same case the detail
 *  panel already shows an `EmptyNote` for. */
export function buildSamplesCsv(samples: Snapshot[]): string {
  return toCsv(
    [...SAMPLE_COLUMNS, ...SAMPLE_GPU_COLUMNS.map(([header]) => header)],
    samples.map(s => [
      ...SAMPLE_COLUMNS.map(col => s[col]),
      ...SAMPLE_GPU_COLUMNS.map(([, get]) => get(s)),
    ]),
  );
}

/** The run's summary stats as a single CSV row — identifying columns
 *  (id/scene/runner/build/driver/date/hardware) plus every field
 *  `RunRecord.stats` carries, so the row stands on its own once it's out of
 *  the app (same column set `RunStore::export_all_csv`'s bulk export uses,
 *  for one run instead of all of them). */
export function buildSummaryCsv(record: RunRecord): string {
  const s = record.stats;
  const h = record.hardware;
  const headers = [
    'id',
    'scene_name',
    'runner',
    'build',
    'build_dirty',
    'driver_version',
    'started_at',
    'contaminated',
    'cpu_name',
    'gpu_name',
    'gpu_vram_total_mb',
    'ram_total_mb',
    'os',
    'sample_count',
    'duration_s',
    'avg_fps',
    'min_fps',
    'max_fps',
    'low_1pct_fps',
    'low_0_1pct_fps',
    'frame_ms_p50',
    'frame_ms_p95',
    'frame_ms_p99',
    'avg_cpu_process_percent',
    'peak_cpu_process_percent',
    'avg_cpu_system_percent',
    'avg_vram_mb',
    'peak_vram_mb',
    'vram_budget_mb',
    'vram_available',
    'avg_ram_process_mb',
    'peak_ram_process_mb',
    'hitch_count',
    'hitch_total_extra_ms',
    'worst_hitch_ms',
    // The NVIDIA GPU avg/peak stats `Stats.gpu` carries (GpuStatsSummary) —
    // `null` (a metric that never had a real reading) writes an empty cell.
    'gpu_avg_util_percent',
    'gpu_peak_util_percent',
    'gpu_avg_power_watts',
    'gpu_peak_power_watts',
    'gpu_avg_core_clock_mhz',
    'gpu_peak_core_clock_mhz',
    'gpu_avg_mem_clock_mhz',
    'gpu_peak_mem_clock_mhz',
    'gpu_avg_temp_c',
    'gpu_peak_temp_c',
    // Share of the run spent GPU-bound / CPU-bound / balanced (see
    // `Stats.bottleneck`, `BottleneckSummary`) — `null` (no GPU telemetry
    // this run) writes an empty cell, same as the gpu_* columns above.
    'bottleneck_gpu_bound_percent',
    'bottleneck_cpu_bound_percent',
    'bottleneck_balanced_percent',
  ];
  const row = [
    record.id,
    record.scene_name,
    record.runner ?? '',
    buildLabel(record),
    record.build.git_dirty,
    record.driver_version ?? '',
    record.started_at,
    record.contaminated,
    h.cpu_name,
    h.gpu_name,
    h.gpu_vram_total_mb,
    h.ram_total_mb,
    h.os,
    s.sample_count,
    s.duration_s,
    s.avg_fps,
    s.min_fps,
    s.max_fps,
    s.low_1pct_fps,
    s.low_0_1pct_fps,
    s.frame_ms_p50,
    s.frame_ms_p95,
    s.frame_ms_p99,
    s.avg_cpu_process_percent,
    s.peak_cpu_process_percent,
    s.avg_cpu_system_percent,
    s.avg_vram_mb,
    s.peak_vram_mb,
    s.vram_budget_mb,
    s.vram_available,
    s.avg_ram_process_mb,
    s.peak_ram_process_mb,
    s.hitch_count,
    s.hitch_total_extra_ms,
    s.worst_hitch_ms,
    s.gpu.avg_util_percent,
    s.gpu.peak_util_percent,
    s.gpu.avg_power_watts,
    s.gpu.peak_power_watts,
    s.gpu.avg_core_clock_mhz,
    s.gpu.peak_core_clock_mhz,
    s.gpu.avg_mem_clock_mhz,
    s.gpu.peak_mem_clock_mhz,
    s.gpu.avg_temp_c,
    s.gpu.peak_temp_c,
    s.bottleneck.gpu_bound_percent,
    s.bottleneck.cpu_bound_percent,
    s.bottleneck.balanced_percent,
  ];
  return toCsv(headers, [row]);
}

/** The complete run detail (record, samples, hitches, per-pass segments,
 *  collected probe metrics — everything `get_run_detail` returned for the
 *  open detail panel) as pretty-printed JSON. Nesting means, unlike the CSV
 *  pair above, one file covers both the raw series and the summary. */
export function buildRunDetailJson(detail: RunDetail): string {
  return JSON.stringify(detail, null, 2);
}

/** A detail's display name as a safe suggested file-name stem: strips
 *  characters invalid (or awkward) in a Windows file name. Not a security
 *  boundary — the backend's save dialog still ultimately decides the path —
 *  just a friendlier default than a scene name full of punctuation. Mirrors
 *  `report-export.ts`'s `sanitizeFileName`. */
function sanitizeFileName(name: string): string {
  const cleaned = name.replace(/[/\\:*?"<>|]/g, '-').trim();
  return cleaned.length > 0 ? cleaned : 'vicebench-run';
}

/** Exports the open run's raw data as CSV: the per-sample series and the
 *  summary stats, as two separate files (two save dialogs, one after the
 *  other) since a single CSV can't hold both shapes. */
export async function exportRunCsv(detail: RunDetail, baseName: string): Promise<void> {
  const stem = sanitizeFileName(baseName);
  await api.exportTextFileDialog(buildSamplesCsv(detail.samples), `${stem}-samples.csv`);
  await api.exportTextFileDialog(buildSummaryCsv(detail.record), `${stem}-summary.csv`);
}

/** Exports the open run's complete detail as one JSON file. */
export async function exportRunJson(detail: RunDetail, baseName: string): Promise<void> {
  const json = buildRunDetailJson(detail);
  await api.exportTextFileDialog(json, `${sanitizeFileName(baseName)}.json`);
}
