/**
 * History tab icons — hand-redrawn inline SVGs, no external icon font/CDN
 * (the app is offline-capable by design). Same convention as `RailIcon` in
 * `App.tsx`: 24x24 viewBox, `stroke="currentColor"`, 1.8 stroke width, round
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

/** Checklist: the runs-recorded stat. */
export function ListCheckIcon(): ReactElement {
  return (
    <svg {...common}>
      <path d="M4 6h8M4 12h8M4 18h5" />
      <path d="M15 6.5l1.7 1.7L20.5 4.5" />
      <path d="M15 16.5l1.7 1.7 3.8-3.7" />
    </svg>
  );
}

/** Movie reel: the scenes-tracked stat and the run-detail header. */
export function FilmIcon(): ReactElement {
  return (
    <svg {...common}>
      <rect x="3.5" y="5" width="17" height="14" rx="2" />
      <path d="M3.5 9h17M3.5 15h17M8.5 5v14M15.5 5v14" />
    </svg>
  );
}

/** Eye: the watching stat, Regression watch header, and the per-row pin
 *  action (same glyph as the concept — "pin this as what we watch"). */
export function EyeIcon(): ReactElement {
  return (
    <svg {...common}>
      <path d="M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12Z" />
      <circle cx="12" cy="12" r="3" />
    </svg>
  );
}

/** Repeat: the repeated-set stat and the Repeated runs header. */
export function RepeatIcon(): ReactElement {
  return (
    <svg {...common}>
      <path d="M4 7h11a4 4 0 0 1 4 4v1" />
      <path d="M8 3 4 7l4 4" />
      <path d="M20 17H9a4 4 0 0 1-4-4v-1" />
      <path d="M16 21l4-4-4-4" />
    </svg>
  );
}

/** Gauge: the Repeatability panel's header. */
export function GaugeIcon(): ReactElement {
  return (
    <svg {...common}>
      <path d="M4 16a8 8 0 1 1 16 0" />
      <path d="M12 16l4-5" />
      <path d="M12 16a1.3 1.3 0 1 1 0-2.6 1.3 1.3 0 0 1 0 2.6z" />
    </svg>
  );
}

/** Line chart: the per-run Graph action. */
export function ChartLineIcon(): ReactElement {
  return (
    <svg {...common}>
      <path d="M4 19h16" />
      <path d="M4 15l4-5 4 3 5-7 3 4" />
    </svg>
  );
}

/** Share nodes: the Share action. */
export function ShareIcon(): ReactElement {
  return (
    <svg {...common}>
      <circle cx="18" cy="5" r="2.5" />
      <circle cx="6" cy="12" r="2.5" />
      <circle cx="18" cy="19" r="2.5" />
      <path d="M8.2 10.8 15.8 6.2M8.2 13.2l7.6 4.6" />
    </svg>
  );
}

/** Trash can: the Delete action. */
export function TrashIcon(): ReactElement {
  return (
    <svg {...common}>
      <path d="M4 7h16" />
      <path d="M9 7V4.5A1.5 1.5 0 0 1 10.5 3h3A1.5 1.5 0 0 1 15 4.5V7" />
      <path d="M6 7l1 13a2 2 0 0 0 2 2h6a2 2 0 0 0 2-2l1-13" />
      <path d="M10 11v6M14 11v6" />
    </svg>
  );
}

/** Two overlapping squares: the Copy Summary action. */
export function CopyIcon(): ReactElement {
  return (
    <svg {...common}>
      <rect x="9" y="9" width="11" height="11" rx="2" />
      <path d="M5 15V6a2 2 0 0 1 2-2h9" />
    </svg>
  );
}

/** X: the close-detail-panel action. */
export function CloseIcon(): ReactElement {
  return (
    <svg {...common}>
      <path d="M6 6l12 12M18 6 6 18" />
    </svg>
  );
}

/** Downward arrow into a tray: the raw-data export actions (CSV/JSON). */
export function DownloadIcon(): ReactElement {
  return (
    <svg {...common}>
      <path d="M12 4v11" />
      <path d="M7.5 11.5 12 16l4.5-4.5" />
      <path d="M5 17v2a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2v-2" />
    </svg>
  );
}
