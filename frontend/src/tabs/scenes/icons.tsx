/**
 * Scenes tab icons — hand-redrawn inline SVGs, no external icon font/CDN,
 * same convention as `RailIcon` in `App.tsx` and `../history/icons.tsx`:
 * 24x24 viewBox, `stroke="currentColor"`, 1.8 stroke width, round
 * caps/joins, rendered at 16x16 by default (CSS resizes per context).
 */
import type { ReactElement } from 'react';

const common = {
  width: 16,
  height: 16,
  viewBox: '0 0 24 24',
  fill: 'none' as const,
  stroke: 'currentColor',
  strokeWidth: 1.8,
  strokeLinecap: 'round' as const,
  strokeLinejoin: 'round' as const,
  'aria-hidden': true as const,
};

/** Magnifying glass over a short list — the vehicle/weapon catalog picker's
 * "Browse…" trigger, next to the typed-name field it replaces the blind
 * guessing on. */
export function CatalogBrowseIcon(): ReactElement {
  return (
    <svg {...common}>
      <path d="M4 6h7M4 11h5" />
      <circle cx="15.5" cy="14.5" r="4" />
      <path d="M18.6 17.6 21 20" />
    </svg>
  );
}
