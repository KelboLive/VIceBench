import { forwardRef, type ComponentPropsWithoutRef } from 'react';

/** Quiet data-chip tones. Callers pass Title Case text (UI text rules). */
type PillTone = 'default' | 'good' | 'warn' | 'bad' | 'accent';

/** Spreads any other `<span>` prop through (e.g. `Tooltip`'s cloned-on
 *  hover/focus handlers and `aria-describedby`) so a `Pill` can itself be a
 *  `Tooltip` anchor. */
export const Pill = forwardRef<
  HTMLSpanElement,
  {
    tone?: PillTone;
    className?: string;
  } & ComponentPropsWithoutRef<'span'>
>(function Pill({ tone = 'default', className, children, ...rest }, ref) {
  const cls = tone === 'default' ? 'pill' : `pill ${tone}`;
  return (
    <span ref={ref} className={className ? `${cls} ${className}` : cls} {...rest}>
      {children}
    </span>
  );
});