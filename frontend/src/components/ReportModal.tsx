/**
 * The "Share report" popup: shows a `ReportCard`/`AbReportCard` over a
 * backdrop with "Save as image" / "Save as HTML" buttons. No existing modal
 * component in this codebase to reuse (checked) — this is deliberately
 * minimal: a fixed-position dim backdrop, Escape-to-close, and the card
 * itself captured straight out of the live DOM via `report-export.ts`, so
 * what gets exported is pixel-identical to what's shown here.
 */
import { useEffect, useRef, useState, type ReactElement, type ReactNode } from 'react';
import { exportReportPng, exportReportHtml } from '../lib/report-export';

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

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose]);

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
    <div
      role="dialog"
      aria-modal="true"
      aria-label={title}
      style={{
        position: 'fixed',
        inset: 0,
        zIndex: 50,
        background: 'rgba(0,0,0,0.55)',
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        padding: 24,
      }}
      onClick={e => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div style={{ display: 'flex', flexDirection: 'column', gap: 12, maxWidth: '100%' }}>
        <div ref={cardRef}>{children}</div>

        <div className="row" style={{ justifyContent: 'flex-end' }}>
          {error && <span style={{ color: 'var(--bad)', fontSize: 12.5 }}>{error}</span>}
          <button type="button" className="btn ghost" onClick={onClose}>
            Close
          </button>
          <button type="button" className="btn" disabled={busy !== null} onClick={() => handleSave('html')}>
            {busy === 'html' ? 'Saving…' : 'Save as HTML'}
          </button>
          <button type="button" className="btn teal" disabled={busy !== null} onClick={() => handleSave('png')}>
            {busy === 'png' ? 'Saving…' : 'Save as image'}
          </button>
        </div>
      </div>
    </div>
  );
}
