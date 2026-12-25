import { useEffect, useEffectEvent } from 'react';
import { listen } from '@tauri-apps/api/event';

/**
 * Hears what the backend says for as long as the component is there. `on` is
 * always the latest one, without listening anew: between two listeners an event
 * would be lost.
 */
export function useBackendEvent<T = null>(name: string, on: (payload: T) => void, onDeaf?: () => void): void {
  const heard = useEffectEvent((payload: T) => on(payload));
  const deaf = useEffectEvent(() => onDeaf?.());
  useEffect(() => {
    let gone = false;
    let stop: (() => void) | null = null;
    listen<T>(name, event => {
      if (!gone) heard(event.payload);
    })
      .then(unlisten => {
        if (gone) unlisten();
        else stop = unlisten;
      })
      .catch(err => {
        // Only without a backend: a page in a plain browser.
        console.error(`ViceBench: ${name} listen failed`, err);
        if (!gone) deaf();
      });
    return () => {
      gone = true;
      stop?.();
    };
  }, [name]);
}
