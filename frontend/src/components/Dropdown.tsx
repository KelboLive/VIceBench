import { useCallback, useEffect, useId, useRef, useState } from 'react';
import type { ReactElement } from 'react';

export interface DDOption {
  value: string;
  label: string;
}

/**
 * Themed custom dropdown that replaces the native <select> popup.
 * Renders only the existing `.dd` / `.dd-btn` / `.dd-caret` / `.dd-pop` /
 * `.dd-opt` classes from globals.css — no OS-default-styled controls.
 *
 * `value` is the RAW token (never display-formatted); `label` is what gets
 * shown. `buttonLabel` optionally overrides the trigger's text — used when
 * the trigger should show something other than the selected option's label
 * (the topbar runner picker shows the layer in effect, not just the pick);
 * the checkmark and aria-selected still follow `value`. Mirrors the mockup's
 * `ddify()` behavior: the button toggles the popover, picking an option fires
 * `onChange(value)` and closes, and the popover closes on outside click or
 * Escape.
 *
 * Keyboard: the trigger is a real <button> (Enter/Space toggle it); opening
 * focuses the selected option, ArrowUp/ArrowDown move focus between options,
 * Enter/Space select, and closing hands focus back to the trigger.
 */
export function Dropdown(props: {
  value: string;
  options: DDOption[];
  onChange: (value: string) => void;
  disabled?: boolean;
  ariaLabel?: string;
  className?: string;
  /** Overrides the trigger's label; selection still follows `value`. */
  buttonLabel?: string;
}): ReactElement {
  const { value, options, onChange, disabled = false, ariaLabel, className, buttonLabel } = props;
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement | null>(null);
  const btnRef = useRef<HTMLButtonElement | null>(null);
  const popRef = useRef<HTMLDivElement | null>(null);
  // Unique id for the listbox so the trigger's aria-controls points at THIS
  // popover even when several dropdowns sit on one screen.
  const listId = useId();

  // Close the popover. `refocus` hands focus back to the trigger, which is
  // what we want for Escape / option-select / disable (the focused option is
  // about to be display:none'd and would otherwise drop focus to <body>).
  // An OUTSIDE click must NOT refocus — the person deliberately clicked
  // somewhere else, and yanking focus back to the trigger would steal it.
  const close = useCallback((refocus = true) => {
    setOpen(false);
    if (refocus) btnRef.current?.focus();
  }, []);

  // Outside click + Escape close the popover while it is open.
  useEffect(() => {
    if (!open) return;
    const onDocClick = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) close(false);
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') close(true);
    };
    document.addEventListener('click', onDocClick);
    document.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('click', onDocClick);
      document.removeEventListener('keydown', onKeyDown);
    };
  }, [open, close]);

  // Arrow-key model while open: opening focuses the selected (or first)
  // option, then ArrowUp/ArrowDown move focus between options (wrapping).
  // Enter/Space select via the native button behavior. Re-arms only on the
  // open transition; the handler re-queries the DOM so it stays current.
  useEffect(() => {
    if (!open) return;
    const opts = () =>
      Array.from(popRef.current?.querySelectorAll<HTMLButtonElement>('.dd-opt') ?? []);
    const sel = options.findIndex(o => o.value === value);
    opts()[sel >= 0 ? sel : 0]?.focus();
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
      const cur = opts();
      if (cur.length === 0) return;
      e.preventDefault();
      const at = cur.indexOf(document.activeElement as HTMLButtonElement);
      const next =
        e.key === 'ArrowDown'
          ? at < 0 ? 0 : (at + 1) % cur.length
          : at < 0 ? cur.length - 1 : (at - 1 + cur.length) % cur.length;
      cur[next]?.focus();
    };
    document.addEventListener('keydown', onKeyDown);
    return () => document.removeEventListener('keydown', onKeyDown);
    // options/value are read only at the open transition; re-arm on open only.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  // If the control becomes disabled while open, force it shut.
  useEffect(() => {
    if (disabled) close();
  }, [disabled, close]);

  const selected = options.find(o => o.value === value);
  const selectedLabel = selected?.label ?? value;
  const wrapperCls = ['dd', open ? 'open' : '', className ?? ''].filter(Boolean).join(' ');

  return (
    <div className={wrapperCls} ref={rootRef}>
      <button
        type="button"
        ref={btnRef}
        className="dd-btn"
        disabled={disabled}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={listId}
        aria-label={ariaLabel}
        onClick={() => setOpen(o => !o)}
      >
        <span>{buttonLabel ?? selectedLabel}</span>
        {/* The ▾ glyph is deliberate, NOT a duplicate of the Disclosure SVG
            caret: this is a dropdown affordance (rotates 180° when the
            popover opens, `.dd.open .dd-caret`), while the group heads use a
            bordered chip caret that rotates -90° when collapsed. Different
            components, different motion, different styling — kept separate on
            purpose. */}
        <span className="dd-caret" aria-hidden="true">▾</span>
      </button>
      <div className="dd-pop" ref={popRef} id={listId} role="listbox">
        {options.map(opt => (
          <button
            key={opt.value}
            type="button"
            role="option"
            aria-selected={opt.value === value}
            className={opt.value === value ? 'dd-opt sel' : 'dd-opt'}
            onClick={() => {
              onChange(opt.value);
              close();
            }}
          >
            {opt.label}
          </button>
        ))}
      </div>
    </div>
  );
}
