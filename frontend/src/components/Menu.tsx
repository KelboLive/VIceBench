/**
 * A button that opens a short list of actions: the "…" on a scene, "Add
 * scenes", History's "More". Drawn on top of everything, so a scrolling list
 * can't cut it off, and closed by picking one, Escape, a click elsewhere or
 * scrolling. Arrow keys walk it.
 */
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactElement, type ReactNode } from 'react';
import { createPortal } from 'react-dom';

export interface MenuItem {
  label: string;
  onClick: () => void;
  danger?: boolean;
  disabled?: boolean;
}

export function Menu({
  label,
  children,
  items,
  disabled = false,
  className = 'btn small ghost',
}: {
  /** What the button is called, for a picture of one. */
  label?: string;
  children: ReactNode;
  items: MenuItem[];
  disabled?: boolean;
  className?: string;
}): ReactElement {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement | null>(null);
  const list = useRef<HTMLDivElement | null>(null);

  const close = useCallback((refocus: boolean) => {
    setOpen(false);
    if (refocus) button.current?.focus();
  }, []);

  // Under the button, right edges together; above it when there's no room.
  useLayoutEffect(() => {
    if (!open || button.current === null || list.current === null) return;
    const at = button.current.getBoundingClientRect();
    const size = list.current.getBoundingClientRect();
    const below = at.bottom + 8;
    const top = below + size.height > window.innerHeight - 8 ? at.top - 8 - size.height : below;
    list.current.style.top = `${Math.max(8, top)}px`;
    list.current.style.left = `${Math.max(8, at.right - size.width)}px`;
    list.current.querySelector<HTMLElement>('button:not(:disabled)')?.focus({ preventScroll: true });
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const elsewhere = (e: Event) => {
      const target = e.target as Node;
      if (!list.current?.contains(target) && !button.current?.contains(target)) close(false);
    };
    const away = () => close(false);
    document.addEventListener('mousedown', elsewhere);
    window.addEventListener('scroll', elsewhere, true);
    window.addEventListener('resize', away);
    return () => {
      document.removeEventListener('mousedown', elsewhere);
      window.removeEventListener('scroll', elsewhere, true);
      window.removeEventListener('resize', away);
    };
  }, [open, close]);

  return (
    <>
      <button
        ref={button}
        type="button"
        className={className}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={label}
        disabled={disabled}
        onClick={() => setOpen(o => !o)}
      >
        {children}
      </button>
      {open &&
        createPortal(
          <div
            ref={list}
            className="menu-pop"
            role="menu"
            aria-label={label}
            onKeyDown={e => {
              if (e.key === 'Escape' || e.key === 'Tab') {
                e.preventDefault();
                return close(true);
              }
              const step = e.key === 'ArrowDown' ? 1 : e.key === 'ArrowUp' ? -1 : 0;
              if (step === 0) return;
              e.preventDefault();
              const all = [...e.currentTarget.querySelectorAll<HTMLElement>('button:not(:disabled)')];
              const next = all.indexOf(document.activeElement as HTMLElement) + step;
              all[(next + all.length) % all.length]?.focus();
            }}
          >
            {items.map(item => (
              <button
                key={item.label}
                type="button"
                role="menuitem"
                className={item.danger ? 'dd-opt danger' : 'dd-opt'}
                disabled={item.disabled}
                onClick={() => {
                  close(true);
                  item.onClick();
                }}
              >
                {item.label}
              </button>
            ))}
          </div>,
          document.body,
        )}
    </>
  );
}

/** The three dots. */
export function MoreIcon(): ReactElement {
  return (
    <svg aria-hidden="true" width="18" height="4" viewBox="0 0 18 4" fill="currentColor">
      <circle cx="2" cy="2" r="2" />
      <circle cx="9" cy="2" r="2" />
      <circle cx="16" cy="2" r="2" />
    </svg>
  );
}
