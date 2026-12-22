/**
 * The "confirm a destructive action" popup — replaces the native
 * `window.confirm()` calls hand-duplicated across AbTest, GameSettings,
 * History (x3) and Scenes (x2). A native confirm blocks the whole page,
 * can't be styled, and reads differently across browsers; this is the same
 * `Modal` chrome every other popup in this app uses, with a
 * destructive-styled confirm button.
 *
 * Pair with `useConfirmDialog` rather than rendering this directly — the hook
 * owns the open/closed state and the pending action, so a call site just does
 * `requestConfirm(message, () => doTheThing())`.
 */
import type { ReactElement } from 'react';
import { Modal } from './Modal';

export function ConfirmDialog({
  message,
  confirmLabel = 'Delete',
  onConfirm,
  onCancel,
}: {
  message: string;
  confirmLabel?: string;
  onConfirm: () => void;
  onCancel: () => void;
}): ReactElement {
  return (
    <Modal
      title="Confirm"
      onClose={onCancel}
      footer={
        <>
          <button type="button" className="btn ghost" onClick={onCancel}>
            Cancel
          </button>
          <button type="button" className="btn danger" onClick={onConfirm}>
            {confirmLabel}
          </button>
        </>
      }
    >
      <p style={{ margin: 0 }}>{message}</p>
    </Modal>
  );
}
