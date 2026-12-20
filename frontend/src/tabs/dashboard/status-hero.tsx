/**
 * A `.status-hero` with its dot toned good / warn / hollow-bad, split out of
 * `Dashboard.tsx` so both metabars can share it without importing the tab
 * file. Pure presentational.
 */
import type { ReactElement } from 'react';

export function StatusHero({ label, tone }: { label: string; tone: 'good' | 'warn' | 'bad' }): ReactElement {
  const heroStyle = tone === 'good' ? undefined : { color: tone === 'warn' ? 'var(--warn)' : 'var(--bad)' };
  const dotStyle =
    tone === 'warn'
      ? { background: 'var(--warn)', boxShadow: '0 0 8px var(--warn)' }
      : tone === 'bad'
        ? { color: 'var(--bad)' }
        : undefined;
  return (
    <span className="status-hero" style={heroStyle}>
      <span className={tone === 'bad' ? 'dot sm hollow' : 'dot sm'} style={dotStyle} />
      <span>{label}</span>
    </span>
  );
}