/**
 * Small inline SVG icons for the Game settings tab's icon-headed groups and
 * cards — no icon-font/CDN dependency, matching the precedent set by
 * `scenes/create-picker.tsx` and `App.tsx`'s `RailIcon` (hand-redrawn Tabler
 * Icons' shapes, `stroke="currentColor"` so each icon follows its header's
 * own text color, sized by the surrounding CSS rather than a fixed
 * width/height attribute).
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

/** Monitor/device glyph — the Picture group. */
export function PictureIcon(): ReactElement {
  return (
    <svg {...common}>
      <rect x="3" y="4.5" width="18" height="12" rx="1.6" />
      <path d="M8 20h8M12 16.5V20" />
    </svg>
  );
}

/** Sun glyph — the HDR tuning group. */
export function HdrIcon(): ReactElement {
  return (
    <svg {...common}>
      <circle cx="12" cy="12" r="4" />
      <path d="M12 3v2.2M12 18.8V21M4.4 12H6.6M17.4 12h2.2M6.1 6.1l1.6 1.6M16.3 16.3l1.6 1.6M17.9 6.1l-1.6 1.6M7.7 16.3l-1.6 1.6" />
    </svg>
  );
}

/** Flask glyph — the Experimental group. */
export function ExperimentalIcon(): ReactElement {
  return (
    <svg {...common}>
      <path d="M9 3h6M10 3v6.2L4.8 18a1.8 1.8 0 0 0 1.55 2.7h11.3A1.8 1.8 0 0 0 19.2 18L14 9.2V3" />
      <path d="M7.2 15h9.6" />
    </svg>
  );
}

const GROUP_ICONS: Record<string, () => ReactElement> = {
  picture: PictureIcon,
  hdr: HdrIcon,
  experimental: ExperimentalIcon,
};

/** Dispatch by `GroupDef.id` — unknown ids render nothing (the `h3` still
 *  reads fine without a leading icon). */
export function GroupIcon({ id }: { id: string }): ReactElement | null {
  const Icon = GROUP_ICONS[id];
  return Icon ? <Icon /> : null;
}

/** Code/file glyph — the raw settings.ini editor (registry-less fallback). */
export function RawEditorIcon(): ReactElement {
  return (
    <svg {...common}>
      <path d="M8 9l-3 3 3 3M16 9l3 3-3 3M13.5 6.5l-3 11" />
    </svg>
  );
}

/** Stacked-list glyph — the runtime registry update (check/review/apply). */
export function RegistryIcon(): ReactElement {
  return (
    <svg {...common}>
      <path d="M4 6.5h16M4 12h16M4 17.5h10" />
      <path d="M17.5 15.5l2 2 3.3-3.6" />
    </svg>
  );
}

/** Rocket glyph — launch-only settings (passed at launch, not written here). */
export function LaunchIcon(): ReactElement {
  return (
    <svg {...common}>
      <path d="M12 2.5c2.8 1.6 4.5 4.6 4.5 8.3 0 2.7-1 5.4-2.6 7.4l-1.9 2-1.9-2c-1.6-2-2.6-4.7-2.6-7.4 0-3.7 1.7-6.7 4.5-8.3Z" />
      <circle cx="12" cy="10.5" r="1.8" />
      <path d="M8 16.5l-2.5 2v-3.6M16 16.5l2.5 2v-3.6" />
    </svg>
  );
}

/** Text-file glyph — the raw settings.ini preview ("show what will be written"). */
export function IniPreviewIcon(): ReactElement {
  return (
    <svg {...common}>
      <path d="M7 3.5h7.5L18 7v13.5H7z" />
      <path d="M14.5 3.5V7H18M9.5 11.5h5M9.5 14.5h5M9.5 17.5h3" />
    </svg>
  );
}
