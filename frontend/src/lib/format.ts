/**
 * Display formatting helpers. These shape what the screen shows — never what
 * gets written to settings.ini or sent to a command. Raw tokens stay raw
 * everywhere except through `dispVal`, which only touches rendered labels.
 */
import type { RunRecord } from './api';

/** Build label for display: user label, else git describe, else em dash.
 *  Canonical copy — shared by the History tab and the report cards. */
export function buildLabel(record: RunRecord): string {
  return record.build.label ?? record.build.git_describe ?? '—';
}

/** The "within noise" band for delta tone colors: below this the delta is
 *  muted (no direction claimed), above it the direction is colored. */
const DELTA_NOISE_PCT = 1;

/** Tone color for a % delta vs a baseline. `higherIsBetter` picks which
 *  direction counts as good (FPS up = good; frame-time down = good). Within
 *  the noise band the delta is muted — no direction claimed. */
export function deltaColor(pct: number, higherIsBetter: boolean): string {
  if (Math.abs(pct) < DELTA_NOISE_PCT) return 'var(--muted)';
  const improved = higherIsBetter ? pct > 0 : pct < 0;
  return improved ? 'var(--good)' : 'var(--bad)';
}

/** A % delta as "+12.3%" / "-4.5%" — the sign is the direction, one decimal. */
export function fmtSignedPct(pct: number): string {
  return `${pct >= 0 ? '+' : ''}${pct.toFixed(1)}%`;
}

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

/** Megabytes to GB with one decimal (VRAM/RAM tiles). */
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

/** `12s` under a minute, `1:02:30` past an hour, else `m:ss`: under a chart. */
export function fmtElapsed(ms: number): string {
  const total = Math.round(ms / 1000);
  if (total < 60) return `${total}s`;
  const hours = Math.floor(total / 3600);
  const minutes = String(Math.floor((total % 3600) / 60));
  const seconds = String(total % 60).padStart(2, '0');
  return hours > 0 ? `${hours}:${minutes.padStart(2, '0')}:${seconds}` : `${minutes}:${seconds}`;
}
