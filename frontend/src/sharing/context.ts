/** Scenes on their way in and out: files to look into, and a scene to share.
 * `Sharing.tsx` shows both, above whichever tab is open. */
import { createContext, useContext } from 'react';
import type { OpenedScene } from '../lib/api';

export interface Sharing {
  /** Look into these, one after the other, before anything is added. */
  open: (files: OpenedScene[]) => void;
  /** Show the ways to give this scene to somebody. */
  share: (name: string) => void;
}

export const SharingContext = createContext<Sharing>({ open: () => undefined, share: () => undefined });

export const useSharing = () => useContext(SharingContext);

/** What the backend says when a planned route became a scene. That message
 * comes with the way to share it. */
export const JUST_SAVED = /^"(.+)" is saved\.$/;
