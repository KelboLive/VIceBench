/**
 * The raw settings.ini preview: what the editor would write, as raw ini
 * tokens (never display-formatted), with the Copy button — collapsed under a
 * "Show what will be written" disclosure by default, since it's a
 * developer-facing surface mid-way through the tuning flow. Split out of
 * `GameSettings.tsx`; the copy action arrives as a callback prop and the tab
 * file owns the "Copied" feedback timer.
 */
import { useState, type ReactElement } from 'react';
import { Disclosure } from '../../components/Disclosure';
import { IniPreviewIcon } from './icons';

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
    <Disclosure
      title="Show what will be written"
      icon={<IniPreviewIcon />}
      collapsed={!open}
      onToggle={() => setOpen(v => !v)}
    >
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
    </Disclosure>
  );
}