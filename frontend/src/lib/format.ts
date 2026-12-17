/**
 * Display formatting helpers. These shape what the screen shows — never what
 * gets written to settings.ini or sent to a command. Raw tokens stay raw
 * everywhere except through `dispVal`, which only touches rendered labels.
 */

/** Known acronyms that stay uppercase when a choice value is displayed. */
const ACRONYMS: Record<string, string> = {
  off: 'Off',
  on: 'On',
  dlss: 'DLSS',
  fsr: 'FSR',
  xess: 'XeSS',
  cas: 'CAS',
  rcas: 'RCAS',
};

/** Sentence-case a raw ini token for display; acronyms keep their caps. */
export function dispVal(token: string): string {
  if (!token) return token;
  return ACRONYMS[token] ?? token[0].toUpperCase() + token.slice(1);
}

/** Seconds as m:ss (recording labels, hitch tooltips). */
export function fmtClock(sec: number): string {
  const m = Math.floor(sec / 60);
  const s = Math.floor(sec % 60);
  return `${m}:${String(s).padStart(2, '0')}`;
}

/** Seconds as mm:ss (run clock, HUD progress). */
export function fmtMmSs(sec: number): string {
  const m = Math.floor(sec / 60);
  const s = Math.floor(sec % 60);
  return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
}

/** Milliseconds to whole GB with one decimal (VRAM/RAM tiles). */
export function mbToGb(mb: number): number {
  return mb / 1024;
}

/** A run's started_at (ISO-ish string from the backend) as "YYYY-MM-DD HH:MM". */
export function fmtRunDate(startedAt: string): string {
  const d = new Date(startedAt);
  if (Number.isNaN(d.getTime())) return startedAt;
  const p = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`;
}

/**
 * A scene's recorded timestamp as "YYYY-MM-DD" for the scene-row meta line.
 * The backend sends either RFC3339 ("2026-12-10T14:30:00-05:00") or a plain
 * date; both begin with the date, so the first 10 characters are it. Slicing
 * (rather than `new Date`) avoids a plain date being re-interpreted in local
 * time, which can shift the day.
 */
export function fmtRecordedDate(iso: string | null): string | null {
  // `!iso` covers null, '' and a runtime-undefined field (if a backend ever
  // omits it) so the meta line never renders a dangling "· recorded ".
  if (!iso) return null;
  return /^\d{4}-\d{2}-\d{2}/.test(iso) ? iso.slice(0, 10) : iso;
}