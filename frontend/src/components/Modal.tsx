/**
 * A reusable dialog chrome: dimmed backdrop, Escape-to-close, click-outside-
 * to-close, `role="dialog"`/`aria-modal`. Extracted out of `ReportModal`
 * (the report-share popup), which was the first modal in this codebase and
 * had grown this logic as a one-off — now a second modal can reuse it
 * instead of drifting into a slightly different implementation.
 *
 * Deliberately minimal: no focus trap, no portal. Good enough for the
 * occasional confirm/share popup this app has today; a future modal with
 * heavier needs (nested focus management, animated enter/exit) should
 * extend this rather than fork it.
 */
import { useEffect, type ReactElement, type ReactNode } from 'react';

export function Modal({
  title,
  onClose,
  children,
  footer,
}: {
  title: string;
  onClose: () => void;
  children: ReactNode;
  footer?: ReactNode;
}): ReactElement {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose]);

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label={title}
      className="modal-backdrop"
      onClick={e => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="modal-body">
        {children}
        {footer && <div className="row modal-footer">{footer}</div>}
      </div>
    </div>
  );
}
