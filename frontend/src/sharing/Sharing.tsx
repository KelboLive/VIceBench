/**
 * Scenes that arrive as files, and scenes that leave as one. A file gets here
 * by a double-click in Windows, dropped on the window, or picked under "Add
 * scenes"; each is shown before anything is added.
 */
import { useCallback, useEffect, useMemo, useState, type ReactElement, type ReactNode } from 'react';
import { listen } from '@tauri-apps/api/event';
import { api, type OpenedScene, type SharedScene } from '../lib/api';
import { useCommandRunner } from '../lib/useCommandRunner';
import { useStore } from '../state';
import { SceneArrived } from './SceneArrived';
import { ShareScene } from './ShareScene';
import { SharingContext } from './context';

const IS_SCENE = /\.(vicescene|json)$/i;
/** No scene comes near it. A video dropped by mistake does. */
const BIGGEST = 64 * 1024 * 1024;

const carriesFiles = (e: DragEvent) => e.dataTransfer?.types.includes('Files') ?? false;

/** How many files hang over the window, or `null`; `onDrop` gets them. */
function useDroppedFiles(onDrop: (files: File[]) => void): number | null {
  const [over, setOver] = useState<number | null>(null);
  useEffect(() => {
    // Windows says nothing when a drag ends outside, or with Escape. While
    // it's over the window it keeps saying so, a few times a second.
    let quiet = 0;
    const leave = () => {
      window.clearTimeout(quiet);
      setOver(null);
    };
    const onOver = (e: DragEvent) => {
      if (!carriesFiles(e)) return;
      // Also what keeps the window from opening the file itself.
      e.preventDefault();
      if (e.dataTransfer !== null) e.dataTransfer.dropEffect = 'copy';
      setOver([...(e.dataTransfer?.items ?? [])].filter(item => item.kind === 'file').length || 1);
      window.clearTimeout(quiet);
      quiet = window.setTimeout(leave, 1000);
    };
    const onLeave = (e: DragEvent) => {
      if (e.relatedTarget === null) leave();
    };
    const drop = (e: DragEvent) => {
      if (!carriesFiles(e)) return;
      e.preventDefault();
      leave();
      onDrop([...(e.dataTransfer?.files ?? [])]);
    };
    window.addEventListener('dragenter', onOver);
    window.addEventListener('dragover', onOver);
    window.addEventListener('dragleave', onLeave);
    window.addEventListener('drop', drop);
    return () => {
      window.clearTimeout(quiet);
      window.removeEventListener('dragenter', onOver);
      window.removeEventListener('dragover', onOver);
      window.removeEventListener('dragleave', onLeave);
      window.removeEventListener('drop', drop);
    };
  }, [onDrop]);
  return over;
}

export function SharingProvider({ children }: { children: ReactNode }): ReactElement {
  const { state, tab, setTab, pushToast } = useStore();
  const { busy, run } = useCommandRunner('Adding a scene');
  const [waiting, setWaiting] = useState<OpenedScene[]>([]);
  const [look, setLook] = useState<{ of: OpenedScene; scene: SharedScene } | null>(null);
  const [sharing, setSharing] = useState<string | null>(null);
  /** Away to install what it needs: it comes back when they do. */
  const [aside, setAside] = useState(false);

  const open = useCallback((files: OpenedScene[]) => {
    if (files.length === 0) return;
    setSharing(null);
    setAside(false);
    setWaiting(before => [...before, ...files]);
  }, []);
  const share = useCallback((name: string) => setSharing(name), []);
  const stopSharing = useCallback(() => setSharing(null), []);
  const next = useCallback(() => setWaiting(before => before.slice(1)), []);

  // Opened from Windows: at the start, and while running.
  useEffect(() => {
    let gone = false;
    let stop: (() => void) | null = null;
    const take = () => {
      api
        .takeOpenedScenes()
        .then(open)
        .catch(err => console.error('take_opened_scenes failed', err));
    };
    listen('scenes-opened', take)
      .then(unlisten => {
        if (gone) unlisten();
        else stop = unlisten;
      })
      .catch(err => console.error('scenes-opened listen failed', err));
    take();
    return () => {
      gone = true;
      stop?.();
    };
  }, [open]);

  const over = useDroppedFiles(
    useCallback(
      (files: File[]) => {
        const scenes = files.filter(f => IS_SCENE.test(f.name) && f.size <= BIGGEST);
        const [other] = files.filter(f => !scenes.includes(f));
        if (other !== undefined) {
          pushToast(
            files.length - scenes.length === 1
              ? `“${other.name}” isn’t a scene file.`
              : `${files.length - scenes.length} of these aren’t scene files.`,
            'Warn',
          );
        }
        Promise.all(scenes.map(async f => ({ file: f.name, text: await f.text() })))
          .then(open)
          .catch(() => pushToast('Those files couldn’t be read. Try them again.', 'Error'));
      },
      [open, pushToast],
    ),
  );

  // Looked at when its turn comes, and again when the scenes change: what it
  // would be called depends on the ones before it.
  const first = waiting[0] ?? null;
  const scenes = state?.scenes;
  useEffect(() => {
    if (first === null) return;
    let gone = false;
    api
      .lookAtScene(first.text)
      .then(scene => {
        if (!gone) setLook({ of: first, scene });
      })
      .catch(err => {
        if (gone) return;
        pushToast(`“${first.file}”: ${err instanceof Error ? err.message : String(err)}`, 'Error');
        next();
      });
    return () => {
      gone = true;
    };
  }, [first, scenes, next, pushToast]);

  useEffect(() => {
    if (tab !== 'app') setAside(false);
  }, [tab]);

  const add = async () => {
    if (first !== null && (await run(() => api.addScene(first.text)))) {
      if (waiting.length === 1) setTab('scenes');
      next();
    }
  };
  const addAll = async () => {
    for (const file of waiting) {
      // One that isn't a scene says so, and the rest go on.
      await run(() => api.addScene(file.text));
    }
    setWaiting([]);
    setTab('scenes');
  };
  const install = () => {
    setAside(true);
    pushToast('The scene is back when you leave App settings.', 'Info');
  };
  const show = () => {
    if (waiting.length === 1) setTab('scenes');
    next();
  };

  const value = useMemo(() => ({ open, share }), [open, share]);
  return (
    <SharingContext.Provider value={value}>
      {children}
      {sharing !== null && <ShareScene key={sharing} name={sharing} onClose={stopSharing} />}
      {sharing === null && !aside && first !== null && look !== null && look.of === first && (
        <SceneArrived
          scene={look.scene}
          left={waiting.length}
          busy={busy}
          onAdd={() => void add()}
          onAddAll={() => void addAll()}
          onTry={() => void run(() => api.tryScene(first.text))}
          onStop={() => void run(() => api.stopPreview())}
          onShow={show}
          onInstall={install}
          onClose={next}
        />
      )}
      {over !== null && (
        <div className="drop-here" role="status">
          <div>
            <b>Drop {over === 1 ? 'it' : 'them'} to have a look</b>
            <span>{over === 1 ? '1 file' : `${over} files`}</span>
          </div>
        </div>
      )}
    </SharingContext.Provider>
  );
}
