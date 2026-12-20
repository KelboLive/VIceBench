/**
 * The raw settings.ini preview: what the editor would write, as raw ini
 * tokens (never display-formatted), with the Copy button — collapsed under a
 * "Show what will be written" disclosure by default, since it's a
 * developer-facing surface mid-way through the tuning flow. Split out of
 * `GameSettings.tsx`; the copy action arrives as a callback prop and the tab
 * file owns the "Copied" feedback timer.
 */
import { useState, type ReactElement } from 'react';

export function IniPreviewCard({
  pendingMap,
  copied,
  onCopy,
}: {
  /** The pending map as [key, raw token] pairs, in insertion order. */
  pendingMap: Array<[string, string]>;
  /** Brief "Copied" feedback on the Copy button. */
  copied: boolean;
  onCopy: () => void;
}): ReactElement {
  /** Disclosure state — frontend-only, starts collapsed. */
  const [open, setOpen] = useState(false);
  return (
    <div className={open ? 'card group-card' : 'card group-card collapsed'}>
      <div
        className="group-head clickable"
        role="button"
        tabIndex={0}
        aria-expanded={open ? 'true' : 'false'}
        onClick={() => setOpen(v => !v)}
        onKeyDown={e => {
          if (e.key === 'Enter' || e.key === ' ') {
            e.preventDefault();
            setOpen(v => !v);
          }
        }}
      >
        <span className="caret" aria-hidden="true">
          <svg
            width="12"
            height="12"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="2.6"
            strokeLinecap="round"
            strokeLinejoin="round"
          >
            <polyline points="6 9 12 15 18 9" />
          </svg>
        </span>
        <h3>Show what will be written</h3>
      </div>
      <div className="group-body">
        <div className="ini-head">
          <span className="spacer" />
          <button type="button" className="btn small ghost" onClick={onCopy}>
            {copied ? 'Copied' : 'Copy'}
          </button>
        </div>
        <pre className="ini">
          <span className="sec">[ViceBench]</span>
          {'\n'}
          {pendingMap.length === 0 ? (
            <span className="muted">; every setting is at Default — nothing to write</span>
          ) : (
            pendingMap.map(([key, value]) => (
              <span key={key}>
                {'\n'}
                <span className="k">{key}</span>=<span className="v">{value}</span>
              </span>
            ))
          )}
        </pre>
      </div>
    </div>
  );
}