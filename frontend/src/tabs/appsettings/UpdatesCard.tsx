/** Which VIceBench this is, whether there's a newer one, and looking for it. */
import { useState, type ReactElement } from 'react';
import { UpdateDialog } from '../../components/UpdateNotice';
import { lookForUpdate, THIS_VERSION, useAppUpdate } from '../../lib/app-update';
import { RocketIcon } from './icons';

export function UpdatesCard(props: {
  atStartup: boolean;
  onAtStartup: (on: boolean) => void;
}): ReactElement {
  const { found, checking, checked, error } = useAppUpdate();
  const [open, setOpen] = useState(false);
  return (
    <div className="card">
      <h3 className="with-icon">
        <RocketIcon />
        Updates
      </h3>
      <div className="kv as-row">
        <span className="key">VIceBench {THIS_VERSION}</span>
        <span className="val">
          {found !== null ? (
            <button type="button" className="btn small primary" onClick={() => setOpen(true)}>
              Update to {found.version}…
            </button>
          ) : (
            <button
              type="button"
              className="btn small ghost"
              disabled={checking}
              onClick={() => void lookForUpdate()}
            >
              {checking ? 'Checking…' : 'Check now'}
            </button>
          )}
        </span>
        <span className="about" aria-live="polite">
          {error ?? (found !== null ? 'A new version is out.' : checked ? 'You have the latest version.' : '')}
        </span>
      </div>
      <div className="kv as-row">
        <span className="key">Look for updates when VIceBench starts</span>
        <span className="val">
          <input
            type="checkbox"
            aria-label="Look for updates when VIceBench starts"
            checked={props.atStartup}
            onChange={e => props.onAtStartup(e.target.checked)}
          />
        </span>
        <span className="about">Nothing is installed until you say so.</span>
      </div>
      {open && <UpdateDialog onClose={() => setOpen(false)} />}
    </div>
  );
}
