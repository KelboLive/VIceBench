/**
 * Run-id / A-B-id / timestamp helpers, mirroring the Rust backend's
 * `run_record` and `ab_test` id rules. Leaf module — pure functions, no
 * imports from the rest of `demo/`. These are the public surface re-exported
 * by `demo.ts` (pinned by src/test-vectors/demo-parity.test.ts).
 */

/**
 * The slug rule, mirroring `run_record::run_id_slug` in the Rust backend:
 * ASCII-only lowercasing (`to_ascii_lowercase` leaves every non-ASCII
 * character untouched), every Unicode alphanumeric survives, anything else
 * becomes '-', and leading/trailing '-' are trimmed. Pinned by the shared
 * vectors in src/test-vectors/demo-vectors.json.
 *
 * Known divergence surface: ~962 combining marks (diacritics, vowel signs)
 * that Rust's `is_alphanumeric` counts as alphabetic but JS `\p{L}`/`\p{N}`
 * don't — those become '-' here and survive there. Every letter and digit of
 * every script agrees; the vectors avoid those marks.
 */
export function runIdSlug(sceneName: string): string {
  let slug = '';
  for (const c of sceneName) {
    const lower = c >= 'A' && c <= 'Z' ? c.toLowerCase() : c;
    slug += /[\p{L}\p{N}]/u.test(lower) ? lower : '-';
  }
  return slug.replace(/^-+|-+$/g, '');
}

/** The id stamp — `chrono::Local::now().format("%Y-%m-%d_%H%M%S")` in local time. */
export function runStamp(at: Date): string {
  const pad = (v: number) => String(v).padStart(2, '0');
  return (
    `${at.getFullYear()}-${pad(at.getMonth() + 1)}-${pad(at.getDate())}` +
    `_${pad(at.getHours())}${pad(at.getMinutes())}${pad(at.getSeconds())}`
  );
}

/** Mirrors `run_record::build_run_id`: stamp alone when the slug is empty. */
export function buildRunId(stamp: string, slug: string): string {
  return slug ? `${stamp}_${slug}` : stamp;
}

/** `run_record::make_run_id` — `2026-12-16_193045_night-market-circuit`. */
export function makeRunId(sceneName: string, at: Date): string {
  return buildRunId(runStamp(at), runIdSlug(sceneName));
}

/** `ab_test::make_ab_id` — same shape as a run id: timestamp + slug. */
export function makeAbId(sceneName: string, at: Date): string {
  return buildRunId(runStamp(at), runIdSlug(sceneName));
}

/** `watch::make_watch_id` — same shape again: timestamp + slug. */
export function makeWatchId(sceneName: string, at: Date): string {
  return buildRunId(runStamp(at), runIdSlug(sceneName));
}

/** `run_record::validate_run_id` — the same id rules the backend enforces. */
export function isValidAbId(id: string): boolean {
  if (id === '' || id === '.' || id.includes('..')) return false;
  if (id.includes('/') || id.includes('\\')) return false;
  // eslint-disable-next-line no-control-regex
  if (/[\u0000-\u001f\u007f-\u009f]/.test(id)) return false;
  // Any ':' — drive prefixes and NTFS alternate data streams alike.
  if (id.includes(':')) return false;
  // Win32 strips trailing '.'/space per path component, so they collide.
  if (id.endsWith('.') || id.endsWith(' ')) return false;
  // Reserved device names (case-insensitive, extension included).
  if (/^(CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])(\..*)?$/i.test(id)) return false;
  return true;
}

/** `chrono::Local::now().to_rfc3339()` — local time with its UTC offset. */
export function toLocalRfc3339(at: Date): string {
  const pad = (v: number) => String(v).padStart(2, '0');
  const offsetMin = -at.getTimezoneOffset();
  const sign = offsetMin >= 0 ? '+' : '-';
  const abs = Math.abs(offsetMin);
  const offset = `${sign}${pad(Math.floor(abs / 60))}:${pad(abs % 60)}`;
  return (
    `${at.getFullYear()}-${pad(at.getMonth() + 1)}-${pad(at.getDate())}` +
    `T${pad(at.getHours())}:${pad(at.getMinutes())}:${pad(at.getSeconds())}${offset}`
  );
}