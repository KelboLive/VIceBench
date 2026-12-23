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

/**
 * Vanilla-JS layer that keeps `ReportFrameChart`'s Flow/Bars/Dots toggle and
 * hover tooltip alive once the card is frozen to `outerHTML` with no React
 * runtime. It never re-renders anything: `ReportFrameChart` already rendered
 * all three view-mode `<svg>`s (inactive ones `display:none`) plus a hidden
 * cursor `<g>` in each, so this only (a) flips `display` on click, using the
 * `data-rfc-mode`/`data-rfc-svg` attributes `ReportFrameChart` embedded for
 * exactly this purpose, and (b) on hover, re-derives a sample index from the
 * mouse position with the SAME `pad`/`lo`/`hi` scale `toPoints` used to draw
 * the points in the first place (read back out of the `<script
 * type="application/json">` block next to the chart), so it can never place
 * the tooltip at a different point than what's actually drawn.
 *
 * Runs once per exported page, over every `[data-report-chart]` it finds (a
 * report has at most one today, but this doesn't assume that). Each chart's
 * setup is wrapped in its own try/catch: if the embedded JSON is missing or
 * malformed, that one chart just stays a static (but fully readable) SVG —
 * it never takes the rest of the page down with it.
 */
const REPORT_CHART_SCRIPT = `(function () {
  document.querySelectorAll('[data-report-chart]').forEach(function (chart) {
    try {
      var dataEl = chart.querySelector('script.rfc-data');
      if (!dataEl) return;
      var cfg = JSON.parse(dataEl.textContent);
      var values = cfg.values, w = cfg.width, h = cfg.height, pad = cfg.pad, lo = cfg.lo, hi = cfg.hi;
      var n = values.length;
      if (!n) return;
      var sx = (w - 2 * pad) / Math.max(1, n - 1);
      var sy = (h - 2 * pad) / (hi - lo || 1);
      var xOf = function (i) { return pad + i * sx; };
      var yOf = function (v) { return h - pad - (v - lo) * sy; };
      var tip = chart.querySelector('.rfc-tip');
      var svgs = Array.prototype.slice.call(chart.querySelectorAll('[data-rfc-svg]'));
      var buttons = Array.prototype.slice.call(chart.querySelectorAll('[data-rfc-mode]'));

      function setMode(mode) {
        svgs.forEach(function (svg) {
          svg.style.display = svg.getAttribute('data-rfc-svg') === mode ? 'block' : 'none';
        });
        buttons.forEach(function (btn) {
          var on = btn.getAttribute('data-rfc-mode') === mode;
          btn.classList.toggle('on', on);
          btn.setAttribute('aria-pressed', on ? 'true' : 'false');
        });
        if (tip) tip.style.display = 'none';
      }
      buttons.forEach(function (btn) {
        btn.addEventListener('click', function () { setMode(btn.getAttribute('data-rfc-mode')); });
      });

      function showHover(svg, i) {
        var cursor = svg.querySelector('[data-rfc-cursor]');
        if (!cursor) return;
        var line = cursor.querySelector('[data-rfc-cursor-line]');
        var dot = cursor.querySelector('[data-rfc-cursor-dot]');
        var x = xOf(i), y = yOf(values[i]);
        line.setAttribute('x1', x); line.setAttribute('x2', x);
        dot.setAttribute('cx', x); dot.setAttribute('cy', y);
        cursor.style.display = 'block';
        if (tip) {
          tip.style.display = 'block';
          tip.style.left = (x + 8) + 'px';
          tip.style.top = '2px';
          tip.textContent = '#' + i + ' \\u00b7 ' + values[i].toFixed(2) + ' ms';
        }
      }
      function hideHover(svg) {
        var cursor = svg.querySelector('[data-rfc-cursor]');
        if (cursor) cursor.style.display = 'none';
        if (tip) tip.style.display = 'none';
      }

      svgs.forEach(function (svg) {
        svg.addEventListener('mousemove', function (e) {
          var r = svg.getBoundingClientRect();
          var xv = ((e.clientX - r.left) / r.width) * w;
          var i = Math.max(0, Math.min(n - 1, Math.round((xv - pad) / sx)));
          showHover(svg, i);
        });
        svg.addEventListener('mouseleave', function () { hideHover(svg); });
      });
    } catch (err) {
      // Leave this chart exactly as frozen — static but readable — rather
      // than let one malformed chart break the rest of the exported page.
      if (window.console && console.warn) console.warn('VIceBench report: interactive chart script failed', err);
    }
  });
})();`;

/** Builds a self-contained HTML document wrapping `node`'s current markup,
 *  with the app's own stylesheets inlined and a dark page background so it
 *  reads correctly even with no `<body>` classes applied outside the app.
 *  Also inlines `REPORT_CHART_SCRIPT`, which brings any `ReportFrameChart`
 *  inside `node` back to life with no React — a no-op page (and a no-op
 *  `querySelectorAll`) when `node` doesn't contain one. */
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
<script>
${REPORT_CHART_SCRIPT}
</script>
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
