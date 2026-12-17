import type { ReactNode } from 'react';

/** Quiet data-chip tones. Callers pass Title Case text (UI text rules). */
export type PillTone = 'default' | 'good' | 'warn' | 'bad' | 'accent';

export function Pill({
  tone = 'default',
  title,
  className,
  children,
}: {
  tone?: PillTone;
  title?: string;
  className?: string;
  children: ReactNode;
}) {
  const cls = tone === 'default' ? 'pill' : `pill ${tone}`;
  return (
    <span className={className ? `${cls} ${className}` : cls} title={title}>
      {children}
    </span>
  );
}