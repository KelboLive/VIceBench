import type { CSSProperties, ReactElement, ReactNode } from 'react';

/**
 * The amber "◆" warning banner used across tabs (restart-needed, Kerosene
 * missing, fairness warnings, corrupt watches…). One component so the glyph,
 * spacing, and markup stay identical everywhere — the `◆&nbsp;<span>` pair was
 * hand-copied into 8 sites across 7 files.
 */
export function WarnBanner({
  children,
  className,
  style,
}: {
  children: ReactNode;
  className?: string;
  style?: CSSProperties;
}): ReactElement {
  return (
    <div className={`banner warn${className ? ` ${className}` : ''}`} style={style}>
      ◆&nbsp;
      <span>{children}</span>
    </div>
  );
}