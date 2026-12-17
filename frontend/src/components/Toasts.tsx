import type { MessageKind } from '../lib/api';
import { useStore } from '../state';

const KIND_CLASS: Record<MessageKind, string> = {
  Info: 'info',
  Warn: 'warn',
  Error: 'error',
};

/** Bottom-right toast stack. Auto-dismiss (3300 ms), click- and keyboard-dismiss live in the store. */
export function Toasts() {
  const { toasts, dismissToast } = useStore();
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
        </div>
      ))}
    </div>
  );
}