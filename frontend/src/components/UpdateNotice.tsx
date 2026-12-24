/**
 * "VIceBench 0.18.0 is out": a button in the rail that stays until it's
 * installed, and the dialog it opens. Nothing pops up by itself.
 */
import { useEffect, useRef, useState, type ReactElement } from 'react';
import { openUrl } from '@tauri-apps/plugin-opener';
import { installUpdate, lookForUpdate, useAppUpdate, whatsNew } from '../lib/app-update';
import { useStore } from '../state';
import { Modal } from './Modal';

export function UpdateNotice(): ReactElement | null {
  const { state } = useStore();
  const { found, progress } = useAppUpdate();
  const [open, setOpen] = useState(false);

  // Once, when VIceBench has started.
  const asked = useRef(false);
  const wanted = state?.config.check_for_updates ?? false;
  useEffect(() => {
    if (!wanted || asked.current) return;
    asked.current = true;
    void lookForUpdate(true);
  }, [wanted]);

  if (found === null) return null;
  return (
    <>
      <button type="button" className="update-notice" onClick={() => setOpen(true)}>
        <span className="update-notice-title">
          {progress === null ? 'Update available' : `Updating… ${Math.round(progress * 100)}%`}
        </span>
        <span className="update-notice-version">VIceBench {found.version}</span>
      </button>
      {open && <UpdateDialog onClose={() => setOpen(false)} />}
    </>
  );
}

export function UpdateDialog({ onClose }: { onClose: () => void }): ReactElement | null {
  const { found, progress, error } = useAppUpdate();
  if (found === null) return null;
  const news = whatsNew(found.notes);
  const busy = progress !== null;
  const browse = () => void openUrl(found.page).catch(e => console.error('open_url failed', e));
  return (
    <Modal
      title={`VIceBench ${found.version}`}
      onClose={onClose}
      footer={
        <>
          <button type="button" className="btn ghost" onClick={onClose}>
            {busy ? 'Hide' : 'Later'}
          </button>
          {found.can_install ? (
            <button
              type="button"
              className="btn primary"
              disabled={busy}
              onClick={() => void installUpdate()}
            >
              {busy ? 'Updating…' : error !== null ? 'Try again' : 'Update and restart'}
            </button>
          ) : (
            <button type="button" className="btn primary" onClick={browse}>
              Open the download page
            </button>
          )}
        </>
      }
    >
      <div className="card shortcuts-card">
        <h2 className="shortcuts-title">VIceBench {found.version} is out</h2>
        {news.map(group => (
          <div key={group.title} className="update-news">
            <h3>{group.title}</h3>
            <ul>
              {group.items.map(item => (
                <li key={item}>{item}</li>
              ))}
            </ul>
          </div>
        ))}
        <p className="desc">
          <button type="button" className="settings-link" onClick={browse}>
            Read the full notes
          </button>
        </p>
        {busy ? (
          <div className="update-progress">
            <div
              className="abx-progress-track"
              role="progressbar"
              aria-label="Download"
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={Math.round(progress * 100)}
            >
              <div className="abx-progress-fill" style={{ width: `${progress * 100}%` }} />
            </div>
            <p className="desc">Downloading. VIceBench closes and comes back by itself.</p>
          </div>
        ) : (
          <p className="desc">
            {found.can_install
              ? 'Your scenes, runs and settings stay as they are.'
              : 'This one can’t be installed from here. Download it and run the installer; your scenes, runs and settings stay as they are.'}
          </p>
        )}
        {error !== null && (
          <p className="update-error" role="alert">
            {error}
          </p>
        )}
      </div>
    </Modal>
  );
}
