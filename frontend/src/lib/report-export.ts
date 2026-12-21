/**
 * Shareable-report export: turns a rendered `ReportCard`/`AbReportCard` DOM
 * node into either
 *
 * - a PNG (via `html-to-image`, which rasterizes the live node — no second
 *   render pass to keep in sync with the component), for pasting straight
 *   into Discord/forum posts; or
 * - a standalone, self-contained HTML file: the node's resolved markup plus
 *   every loaded stylesheet's rules inlined, so it opens correctly with no
 *   external requests. The app's `@font-face` rules point at local
 *   `/fonts/...` paths that won't resolve outside the app, so a standalone
 *   file falls back to the next font in the stack — acceptable for a report
 *   whose numbers matter more than its typeface.
 *
 * Both the Tauri save-dialog commands this hands off to
 * (`export_report_png_dialog` / `export_report_html_dialog`) just pick a
 * path and write the bytes/text — see `commands/misc.rs`.
 *
 * `html-to-image` is loaded on demand (dynamic import in `capturePngBytes`)
 * so the rasterizer never ships in the initial bundle.
 */
import { api } from './api';

/** Rasterizes `node` to PNG bytes ready for `api.exportReportPngDialog`.
 *  `html-to-image` is dynamically imported on demand — it's only needed when
 *  the user actually shares a PNG, so it stays out of the initial bundle. */
export async function capturePngBytes(node: HTMLElement): Promise<Uint8Array> {
  const { toPng } = await import('html-to-image');
  const dataUrl = await toPng(node, { pixelRatio: 2 });
  const base64 = dataUrl.slice(dataUrl.indexOf(',') + 1);
  const binary = atob(base64);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
  return bytes;
}

/** Every loaded stylesheet's rules, concatenated — best-effort: a sheet from
 *  a different origin throws reading `.cssRules` and is skipped rather than
 *  failing the whole export over one inaccessible sheet. */
function allCssText(): string {
  const chunks: string[] = [];
  for (const sheet of Array.from(document.styleSheets)) {
    try {
      for (const rule of Array.from(sheet.cssRules)) chunks.push(rule.cssText);
    } catch {
      // Cross-origin or otherwise inaccessible sheet — skip it.
    }
  }
  return chunks.join('\n');
}

/** Builds a self-contained HTML document wrapping `node`'s current markup,
 *  with the app's own stylesheets inlined and a dark page background so it
 *  reads correctly even with no `<body>` classes applied outside the app. */
export function buildStandaloneHtml(node: HTMLElement, title: string): string {
  return `<!DOCTYPE html>
<html>
<head>
<meta charset="utf-8">
<title>${escapeHtml(title)}</title>
<style>
body { margin: 0; padding: 24px; background: #0a0712; display: flex; justify-content: center; }
${allCssText()}
</style>
</head>
<body>
${node.outerHTML}
</body>
</html>
`;
}

function escapeHtml(s: string): string {
  return s.replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]!);
}

/** Captures `node` as a PNG and hands it to the save dialog. `baseName`
 *  becomes `<baseName>.png` (no path separators — it's a display name, not a
 *  path, so this doesn't need `run_record`'s stricter id validation). */
export async function exportReportPng(node: HTMLElement, baseName: string): Promise<void> {
  const bytes = await capturePngBytes(node);
  await api.exportReportPngDialog(Array.from(bytes), `${sanitizeFileName(baseName)}.png`);
}

/** Serializes `node` to a standalone HTML file and hands it to the save
 *  dialog. */
export async function exportReportHtml(node: HTMLElement, baseName: string, title: string): Promise<void> {
  const html = buildStandaloneHtml(node, title);
  await api.exportReportHtmlDialog(html, `${sanitizeFileName(baseName)}.html`);
}

/** A display name as a safe suggested file name: strips characters that are
 *  invalid (or awkward) in a Windows file name. Not a security boundary —
 *  the backend's save dialog still ultimately decides the path — just a
 *  friendlier default than a scene name full of punctuation. */
function sanitizeFileName(name: string): string {
  const cleaned = name.replace(/[/\\:*?"<>|]/g, '-').trim();
  return cleaned.length > 0 ? cleaned : 'vicebench-report';
}
