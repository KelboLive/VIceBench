import type { MessageKind } from '../lib/api';
import { FOCUS_CARDS } from '../lib/focus';
import { useStore } from '../state';

const KIND_CLASS: Record<MessageKind, string> = {
  Info: 'info',
  Warn: 'warn',
  Error: 'error',
};

/**
 * Bottom-right toast stack. Auto-dismiss (3300 ms), click- and keyboard-dismiss
 * live in the store. `Escape` dismisses a toast no matter which element inside
 * it has focus (the toast body, "Details", or an `action` button).
 *
 * Error toasts carry a "Details" link into the App settings error-log card:
 * the toast itself vanishes on its own timer, so the link is the only way to
 * reach the full record of what went wrong. The link stops propagation so its
 * click (and Enter/Space) belongs to the link, not the toast's dismiss — it
 * deliberately does *not* dismiss the toast.
 *
 * A toast's optional `action` (see the "Toast action contract" doc comment
 * above `ToastItem` in `state.tsx`) renders the same way, except clicking or
 * activating it *also* dismisses the toast, since an action is a shortcut
 * through the toast rather than a competing surface. Its accessible name
 * combines the label with the toast's own text (`aria-label`) so it still
 * reads sensibly out of context for a screen-reader user tabbing through the
 * stack.
 */
export function Toasts() {
  const { toasts, dismissToast, focusAppSettings } = useStore();
  return (
    <div id="toasts" role="status" aria-live="polite">
      {toasts.map(t => (
        <div
          key={t.id}
          className={`toast ${KIND_CLASS[t.kind]}${t.out ? ' out' : ''}`}
          role="button"
          tabIndex={0}
          title="Click or press Enter to dismiss"
          onClick={() => dismissToast(t.id)}
          onKeyDown={e => {
            if (e.key === 'Enter' || e.key === ' ') {
              e.preventDefault();
              dismissToast(t.id);
            } else if (e.key === 'Escape') {
              // Escape must dismiss even when the Details/action link has
              // focus — see the nested buttons' own onKeyDown below, which
              // lets Escape (and only Escape) bubble up to this handler.
              dismissToast(t.id);
            }
          }}
        >
          {t.text}
          {t.kind === 'Error' && (
            <button
              type="button"
              className="toast-details"
              onClick={e => {
                e.stopPropagation();
                focusAppSettings(FOCUS_CARDS.errorlog);
              }}
              onKeyDown={e => {
                if (e.key !== 'Escape') e.stopPropagation();
              }}
            >
              Details
            </button>
          )}
          {t.action && (
            <button
              type="button"
              className="toast-details"
              aria-label={`${t.action.label}: ${t.text}`}
              onClick={e => {
                e.stopPropagation();
                t.action?.onClick();
                dismissToast(t.id);
              }}
              onKeyDown={e => {
                if (e.key !== 'Escape') e.stopPropagation();
              }}
            >
              {t.action.label}
            </button>
          )}
        </div>
      ))}
    </div>
  );
}