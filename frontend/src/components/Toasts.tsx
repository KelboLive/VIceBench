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
 * live in the store.
 *
 * Error toasts carry a "Details" link into the App settings error-log card:
 * the toast itself vanishes on its own timer, so the link is the only way to
 * reach the full record of what went wrong. The link stops propagation so its
 * click (and Enter/Space) belongs to the link, not the toast's dismiss.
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
              onKeyDown={e => e.stopPropagation()}
            >
              Details
            </button>
          )}
          {t.action && (
            <button
              type="button"
              className="toast-details"
              onClick={e => {
                e.stopPropagation();
                t.action?.onClick();
              }}
              onKeyDown={e => e.stopPropagation()}
            >
              {t.action.label}
            </button>
          )}
        </div>
      ))}
    </div>
  );
}