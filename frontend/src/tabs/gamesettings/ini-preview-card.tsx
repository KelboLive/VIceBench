/**
 * The raw settings.ini preview card: what the editor would write, as raw ini
 * tokens (never display-formatted), with the Copy button. Split out of
 * `GameSettings.tsx`; pure presentational — the copy action arrives as a
 * callback prop and the tab file owns the "Copied" feedback timer.
 */
import type { ReactElement } from 'react';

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
  return (
    <div className="card">
      <div className="ini-head">
        <h3>Raw settings.ini preview</h3>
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
  );
}