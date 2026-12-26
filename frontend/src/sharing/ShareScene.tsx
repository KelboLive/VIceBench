/** One of your scenes, for somebody else. */
import { useEffect, useMemo, useState, type ReactElement } from 'react';
import { api, type SharedScene } from '../lib/api';
import { Modal } from '../components/Modal';
import { useCommandRunner } from '../lib/useCommandRunner';
import { useLive, useStore } from '../state';
import { RoutePicture } from './RoutePicture';
import { howFar, inShort, lineOf, sizeOf } from './words';

export function ShareScene({ name, onClose }: { name: string; onClose: () => void }): ReactElement | null {
  const { state, pushToast } = useStore();
  const { live } = useLive();
  const { busy, run } = useCommandRunner('Sharing a scene');
  const [scene, setScene] = useState<SharedScene | null>(null);
  const [copying, setCopying] = useState(false);
  const [copied, setCopied] = useState(false);

  // Again when the scenes change: flying it once measures its heights.
  const scenes = state?.scenes;
  useEffect(() => {
    let gone = false;
    api
      .sceneDetails(name)
      .then(details => {
        if (!gone) setScene(details);
      })
      .catch(err => {
        if (gone) return;
        pushToast(err instanceof Error ? err.message : String(err), 'Error');
        onClose();
      });
    return () => {
      gone = true;
    };
  }, [name, scenes, pushToast, onClose]);

  // "Copied" for as long as it takes to read.
  useEffect(() => {
    if (!copied) return;
    const back = window.setTimeout(() => setCopied(false), 4000);
    return () => window.clearTimeout(back);
  }, [copied]);

  const line = useMemo(() => (scene === null ? [] : lineOf(scene)), [scene]);
  if (scene === null) return null;

  const copy = async () => {
    setCopying(true);
    try {
      await api.copySceneFile(name);
      setCopied(true);
    } catch (err) {
      pushToast(err instanceof Error ? err.message : String(err), 'Error');
    } finally {
      setCopying(false);
    }
  };
  const attached = live?.attached ?? false;
  const playing = live?.playing ?? false;

  return (
    <Modal title="Share this scene" onClose={onClose}>
      <div className="share-card">
        <h2>Share this scene</h2>
        <p className="share-lead">
          Copy it, then paste it into Discord or an email with Ctrl+V. Whoever gets it double-clicks the file to open it in
          VIceBench.
        </p>
        <div className="share-file">
          {line.length > 0 && <RoutePicture line={line} shape={1.45} small label={`The way ${name} goes, on the map`} />}
          <div>
            <b>{name}</b>
            <span>
              {inShort(scene, howFar(line))} A {sizeOf(scene.bytes)} file.
            </span>
          </div>
        </div>
        {scene.needs_heights && (
          <div className="share-tip">
            <p>
              This flight hasn’t been flown yet. Fly it once first, and whoever gets it doesn’t have to wait while the game
              measures the ground.
            </p>
            <button
              type="button"
              className="btn small"
              disabled={busy || playing || !attached}
              title={attached ? undefined : 'Start the game first'}
              onClick={() => void run(() => api.flyScene(name))}
            >
              {playing ? 'In the game now' : 'Fly it once'}
            </button>
            {!attached && <p>Start the game to fly it.</p>}
          </div>
        )}
        {scene.has_settings && (
          <p className="share-fine">Your game settings go with it, so their results compare with yours.</p>
        )}
        <div className="share-actions">
          <button type="button" className={copied ? 'btn primary done' : 'btn primary'} disabled={copying} onClick={() => void copy()}>
            {copied ? 'Copied, now paste it' : 'Copy the file'}
          </button>
          <button type="button" className="btn" disabled={busy} onClick={() => void run(() => api.exportSceneDialog(name))}>
            Save it somewhere…
          </button>
          <span className="spacer" />
          <button type="button" className="btn ghost" onClick={onClose}>
            Done
          </button>
        </div>
        <span className="visually-hidden" role="status">
          {copied ? 'The file is copied.' : ''}
        </span>
      </div>
    </Modal>
  );
}
