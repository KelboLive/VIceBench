/**
 * The "Share report" popup: shows a `ReportCard`/`AbReportCard` in the
 * shared `Modal` chrome, with "Save as image" / "Save as HTML" buttons in
 * its footer. The card is captured straight out of the live DOM via
 * `report-export.ts`, so what gets exported is pixel-identical to what's
 * shown here.
 */
import { useRef, useState, type ReactElement, type ReactNode } from 'react';
import { exportReportPng, exportReportHtml } from '../lib/report-export';
import { Modal } from './Modal';

export function ReportModal({
  title,
  baseName,
  onClose,
  children,
}: {
  title: string;
  baseName: string;
  onClose: () => void;
  children: ReactNode;
}): ReactElement {
  const cardRef = useRef<HTMLDivElement>(null);
  const [busy, setBusy] = useState<'png' | 'html' | null>(null);
  const [error, setError] = useState<string | null>(null);

  async function handleSave(kind: 'png' | 'html') {
    const node = cardRef.current;
    if (!node) return;
    setBusy(kind);
    setError(null);
    try {
      if (kind === 'png') await exportReportPng(node, baseName);
      else await exportReportHtml(node, baseName, title);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(null);
    }
  }

  return (
    <Modal
      title={title}
      onClose={onClose}
      footer={
        <>
          {error && <span className="group-sub" style={{ color: 'var(--bad)' }}>{error}</span>}
          <button type="button" className="btn ghost" onClick={onClose}>
            Close
          </button>
          <button type="button" className="btn" disabled={busy !== null} onClick={() => handleSave('html')}>
            {busy === 'html' ? 'Saving…' : 'Save as HTML'}
          </button>
          <button type="button" className="btn teal" disabled={busy !== null} onClick={() => handleSave('png')}>
            {busy === 'png' ? 'Saving…' : 'Save as image'}
          </button>
        </>
      }
    >
      <div ref={cardRef}>{children}</div>
    </Modal>
  );
}
