/**
 * A reusable dialog chrome: dimmed backdrop, Escape-to-close, click-outside-
 * to-close, `role="dialog"`/`aria-modal`, and a focus trap. Extracted out of
 * `ReportModal` (the report-share popup), which was the first modal in this
 * codebase and had grown this logic as a one-off — now every modal in the app
 * reuses it instead of drifting into a slightly different implementation.
 *
 * The focus trap cycles Tab/Shift+Tab within the modal's own focusable
 * elements, focuses the first one on open (a caller can still steal focus
 * elsewhere in its own effect — e.g. onto a search box — since this runs
 * before paint and that effect runs after), and restores focus to whatever
 * triggered the modal once it closes. No portal: every caller renders this
 * at a point in the tree with no `transform`/`filter` ancestor that would
 * break its `position: fixed` backdrop, so one isn't needed yet — add one if
 * a future caller's ancestor does.
 */
import { useEffect, useRef, type ReactElement, type ReactNode } from 'react';

const FOCUSABLE_SELECTOR =
  'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

/** Every focusable element inside a container, in DOM order. */
function focusable(container: HTMLElement): HTMLElement[] {
  return Array.from(container.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR));
}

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
  const dialogRef = useRef<HTMLDivElement | null>(null);

  // Focus the first focusable element on open, and restore focus to
  // whatever had it beforehand (the trigger element, typically) on close.
  useEffect(() => {
    const previouslyFocused = document.activeElement;
    const container = dialogRef.current;
    if (container !== null) {
      const first = focusable(container)[0];
      first?.focus();
    }
    return () => {
      if (previouslyFocused instanceof HTMLElement) previouslyFocused.focus();
    };
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        onClose();
        return;
      }
      if (e.key !== 'Tab') return;
      const container = dialogRef.current;
      if (container === null) return;
      const els = focusable(container);
      if (els.length === 0) return;
      const first = els[0];
      const last = els[els.length - 1];
      if (e.shiftKey && document.activeElement === first) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && document.activeElement === last) {
        e.preventDefault();
        first.focus();
      } else if (!container.contains(document.activeElement)) {
        // Focus slipped outside the dialog (e.g. a programmatic blur) —
        // pull it back in rather than letting Tab escape to the page behind.
        e.preventDefault();
        (e.shiftKey ? last : first).focus();
      }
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
      ref={dialogRef}
    >
      <div className="modal-body">
        {children}
        {footer && <div className="row modal-footer">{footer}</div>}
      </div>
    </div>
  );
}
