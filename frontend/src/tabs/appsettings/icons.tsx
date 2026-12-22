/**
 * Small inline icons for the App settings tab, redrawn from Tabler Icons'
 * shapes (24x24 viewBox, stroke="currentColor", strokeWidth 1.8, round caps
 * and joins) — the same hand-drawn-SVG convention as `App.tsx`'s `RailIcon`
 * and `Scenes.tsx`'s `.sc-detail h5 svg`. No icon font, no CDN: VIceBench is
 * offline-capable by design.
 */
import type { ReactElement } from 'react';

const common = {
  viewBox: '0 0 24 24',
  fill: 'none' as const,
  stroke: 'currentColor',
  strokeWidth: 1.8,
  strokeLinecap: 'round' as const,
  strokeLinejoin: 'round' as const,
  'aria-hidden': true,
};

/** CPU: a chip with pins — the hardware snapshot card + the quick-glance strip. */
export function CpuIcon(): ReactElement {
  return (
    <svg {...common}>
      <rect x="6" y="6" width="12" height="12" rx="1.5" />
      <rect x="9.5" y="9.5" width="5" height="5" />
      <path d="M9 3v3M15 3v3M9 18v3M15 18v3M3 9h3M3 15h3M18 9h3M18 15h3" />
    </svg>
  );
}

/** Git branch: the GPU driver version, in the quick-glance strip. */
export function GitBranchIcon(): ReactElement {
  return (
    <svg {...common}>
      <circle cx="6" cy="6" r="2.5" />
      <circle cx="6" cy="18" r="2.5" />
      <circle cx="18" cy="9" r="2.5" />
      <path d="M6 8.5v7M6 10c0 3 3 3 6 3h2.5" />
      <path d="M18 11.5V15" />
    </svg>
  );
}

/** Rocket: the runner pick — in the quick-glance strip and the Runner card. */
export function RocketIcon(): ReactElement {
  return (
    <svg {...common}>
      <path d="M12 3c3 1.5 5 5 5 9.5-1.8 1-3.3 1.7-5 1.7s-3.2-.7-5-1.7C7 8 9 4.5 12 3Z" />
      <circle cx="12" cy="10" r="1.6" />
      <path d="M8.5 14.5 6 19l3.5-1.5M15.5 14.5 18 19l-3.5-1.5" />
    </svg>
  );
}

/** Folder: configurable paths. */
export function FolderIcon(): ReactElement {
  return (
    <svg {...common}>
      <path d="M4 6.5A1.5 1.5 0 0 1 5.5 5h4l2 2.5h7A1.5 1.5 0 0 1 20 9v8.5A1.5 1.5 0 0 1 18.5 19h-13A1.5 1.5 0 0 1 4 17.5Z" />
    </svg>
  );
}

/** Plug: companion plugins. */
export function PlugIcon(): ReactElement {
  return (
    <svg {...common}>
      <path d="M9 3v5M15 3v5M7 8h10v3a5 5 0 0 1-10 0Z" />
      <path d="M12 16v5" />
    </svg>
  );
}

/** Check: used inline in "installed" status chips. */
export function CheckIcon(): ReactElement {
  return (
    <svg {...common}>
      <polyline points="5 13 10 18 19 7" />
    </svg>
  );
}

/** Chevron pointing right, rotating to point down when expanded — the
 * collapsed-diagnostics affordance's caret. */
export function ChevronRightIcon(): ReactElement {
  return (
    <svg {...common}>
      <polyline points="9 5 16 12 9 19" />
    </svg>
  );
}

/** Sliders: run defaults (duration, looping, checkpoint gate, hotkey). */
export function SlidersIcon(): ReactElement {
  return (
    <svg {...common}>
      <path d="M5 6h9M17 6h2M5 12h2M10 12h9M5 18h12M20 18h0" />
      <circle cx="16" cy="6" r="2" />
      <circle cx="7" cy="12" r="2" />
      <circle cx="16" cy="18" r="2" />
    </svg>
  );
}

/** Monitor: the HUD overlay card. */
export function MonitorIcon(): ReactElement {
  return (
    <svg {...common}>
      <rect x="3" y="4.5" width="18" height="12" rx="1.5" />
      <path d="M8 20h8M12 16.5V20" />
    </svg>
  );
}

/** Gauge: the frame-timing & hitches measurement-tuning panel. */
export function GaugeIcon(): ReactElement {
  return (
    <svg {...common}>
      <path d="M4 15a8 8 0 1 1 16 0" />
      <path d="M12 15l4-5.5" />
      <path d="M12 15h.01" />
    </svg>
  );
}

/** Shield with a check: the contract-drift diagnostic. */
export function ShieldCheckIcon(): ReactElement {
  return (
    <svg {...common}>
      <path d="M12 3.5 5 6v6c0 4.2 3 7.4 7 8.5 4-1.1 7-4.3 7-8.5V6Z" />
      <polyline points="9 12 11.3 14.3 15.5 10" />
    </svg>
  );
}

/** File with lines: the error-log export card. */
export function FileTextIcon(): ReactElement {
  return (
    <svg {...common}>
      <path d="M7 3.5h7l4 4v13H7Z" />
      <path d="M14 3.5v4h4M9.5 12.5h6M9.5 16h6" />
    </svg>
  );
}

/** Flag: the getting-started re-open card. */
export function FlagIcon(): ReactElement {
  return (
    <svg {...common}>
      <path d="M6 21V4" />
      <path d="M6 4.5c2-1.3 4-1.3 6 0s4 1.3 6 0v9c-2 1.3-4 1.3-6 0s-4-1.3-6 0Z" />
    </svg>
  );
}
