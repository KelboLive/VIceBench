import { useCallback, useState } from 'react';
import { createElement } from 'react';
import { ConfirmDialog } from '../components/ConfirmDialog';

/**
 * Owns a `ConfirmDialog`'s open/closed state and pending action, so a call
 * site that used to block on `window.confirm(msg)` becomes:
 *
 *   requestConfirm(msg, () => doTheThing());
 *
 * and renders `{confirmDialog}` once, anywhere in its JSX tree. Confirming
 * runs the action and closes the dialog; cancelling (button, Escape, or a
 * click outside) just closes it — the action never runs.
 */
export function useConfirmDialog() {
  const [pending, setPending] = useState<{ message: string; confirmLabel?: string; onConfirm: () => void } | null>(
    null,
  );

  const requestConfirm = useCallback(
    (message: string, onConfirm: () => void, confirmLabel?: string) => {
      setPending({ message, confirmLabel, onConfirm });
    },
    [],
  );

  const confirmDialog = pending
    ? createElement(ConfirmDialog, {
        message: pending.message,
        confirmLabel: pending.confirmLabel,
        onConfirm: () => {
          pending.onConfirm();
          setPending(null);
        },
        onCancel: () => setPending(null),
      })
    : null;

  return { requestConfirm, confirmDialog };
}
