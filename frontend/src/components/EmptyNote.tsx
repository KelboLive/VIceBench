import type { ReactNode } from 'react';

/** Dashed empty-state note (compare hint, settings no-match, empty graph). */
export function EmptyNote({ icon, children }: { icon?: ReactNode; children: ReactNode }) {
  return (
    <div className="empty-note">
      {icon}
      <span>{children}</span>
    </div>
  );
}

/** The little bar-chart glyph used by the compare hint. */
export function CompareIcon() {
  return (
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
      <path d="M3 20h18M7 20v-8M12 20V6M17 20v-5" />
    </svg>
  );
}

/** The magnifier glyph used by empty search states. */
export function SearchIcon() {
  return (
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round">
      <circle cx="11" cy="11" r="7" />
      <line x1="16.5" y1="16.5" x2="21" y2="21" />
    </svg>
  );
}