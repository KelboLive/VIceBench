/**
 * Small inline icons for the A/B tab's restyled cards — hand-redrawn from
 * Tabler Icons' shapes (no font/CDN dependency; the app is offline-capable by
 * design), following the same convention as `App.tsx`'s `RailIcon`: a 24x24
 * viewBox, `stroke="currentColor"`, 1.8 stroke width, round caps/joins.
 */
import type { ReactElement } from 'react';

const common = (size: number) => ({
  width: size,
  height: size,
  viewBox: '0 0 24 24',
  fill: 'none' as const,
  stroke: 'currentColor',
  strokeWidth: 1.8,
  strokeLinecap: 'round' as const,
  strokeLinejoin: 'round' as const,
  'aria-hidden': true as const,
});

/** Flag: marks (or sets) an option as the session's baseline/control arm. */
export function FlagIcon({ size = 14 }: { size?: number }): ReactElement {
  return (
    <svg {...common(size)}>
      <path d="M6 21V4" />
      <path d="M6 4.5c2.8-1.3 4.6 1.2 7.3 0s4.7 1.2 4.7 1.2v7.6c-2.6 1.3-4.6-1.2-7.3 0s-4.7-1.2-4.7-1.2z" />
    </svg>
  );
}

/** Bar chart: opens a session's verdict — same mark as the rail's "ab" tab. */
export function ChartBarIcon({ size = 14 }: { size?: number }): ReactElement {
  return (
    <svg {...common(size)}>
      <path d="M5 20V10M12 20V4M19 20v-7" />
    </svg>
  );
}

/** Play: tag new runs to this session ("Run N×"). */
export function PlayerPlayIcon({ size = 14 }: { size?: number }): ReactElement {
  return (
    <svg {...common(size)}>
      <path d="M7 4.5l12.5 7.5-12.5 7.5z" />
    </svg>
  );
}

/** Trash: delete a session, or remove an option from the create form. */
export function TrashIcon({ size = 14 }: { size?: number }): ReactElement {
  return (
    <svg {...common(size)}>
      <path d="M5 7h14" />
      <path d="M9.5 7V5.2a1 1 0 0 1 1-1h3a1 1 0 0 1 1 1V7" />
      <path d="M7.2 7l.9 12.1a1 1 0 0 0 1 .9h5.8a1 1 0 0 0 1-.9L16.8 7" />
      <path d="M10.3 11v6M13.7 11v6" />
    </svg>
  );
}

/** Plus: add a new option to the create form. */
export function PlusIcon({ size = 14 }: { size?: number }): ReactElement {
  return (
    <svg {...common(size)}>
      <path d="M12 5v14M5 12h14" />
    </svg>
  );
}

/** Square-stop: stop tagging runs to the active session. */
export function PlayerStopIcon({ size = 14 }: { size?: number }): ReactElement {
  return (
    <svg {...common(size)}>
      <rect x="6" y="6" width="12" height="12" rx="2" />
    </svg>
  );
}
