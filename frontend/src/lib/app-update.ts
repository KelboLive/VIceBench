/**
 * VIceBench updating itself: what's known about a newer version, shared by the
 * notice in the rail and the card in App settings.
 */
import { useSyncExternalStore } from 'react';
import { listen } from '@tauri-apps/api/event';
import { version } from '../../package.json';
import { api, type AppUpdate } from './api';

/** The version that's running. */
export const THIS_VERSION: string = version;

export interface UpdateState {
  /** The newer version there is. */
  found: AppUpdate | null;
  checking: boolean;
  /** Whether GitHub has been asked and answered since VIceBench started. */
  checked: boolean;
  /** How far the download is, from 0 to 1; `null` when nothing is downloading. */
  progress: number | null;
  /** Why it didn't work. */
  error: string | null;
}

const NOTHING: UpdateState = {
  found: null,
  checking: false,
  checked: false,
  progress: null,
  error: null,
};

let state = NOTHING;
const readers = new Set<() => void>();

function set(partial: Partial<UpdateState>): void {
  state = { ...state, ...partial };
  readers.forEach(read => read());
}

const why = (e: unknown): string => (e instanceof Error ? e.message : String(e));

export function useAppUpdate(): UpdateState {
  return useSyncExternalStore(
    read => {
      readers.add(read);
      return () => readers.delete(read);
    },
    () => state,
  );
}

/** Asks for a newer version. `quietly` (at startup) keeps a failure to itself:
 * being offline isn't worth a word then. */
export async function lookForUpdate(quietly = false): Promise<void> {
  if (state.checking || state.progress !== null) return;
  set({ checking: true, error: null });
  try {
    set({ found: await api.checkAppUpdate(), checked: true });
  } catch (e) {
    if (!quietly) set({ error: why(e) });
  } finally {
    set({ checking: false });
  }
}

/** Downloads and installs the version that was found. VIceBench closes and comes
 * back as the new one, so this only ever returns when that didn't work. */
export async function installUpdate(): Promise<void> {
  const { found, progress } = state;
  if (found === null || progress !== null) return;
  set({ progress: 0, error: null });
  let stop: (() => void) | null = null;
  try {
    stop = await listen<number>('update-progress', event => {
      // A last one can still arrive after it failed.
      if (state.progress !== null) set({ progress: event.payload });
    });
    await api.installAppUpdate(found.version);
  } catch (e) {
    set({ progress: null, error: why(e) });
  } finally {
    stop?.();
  }
}

/** For tests: as if VIceBench just started. */
export function forgetUpdate(): void {
  state = NOTHING;
}

export interface WhatsNew {
  title: string;
  items: string[];
}

/** The release notes in short: each heading with the first words of its entries
 * (the bold ones, which name the change, or else the first sentence). */
export function whatsNew(notes: string): WhatsNew[] {
  const groups: WhatsNew[] = [];
  const plain = (text: string) =>
    text
      .replace(/\[([^\]]*)\]\([^)]*\)/g, '$1')
      .replace(/[*`]/g, '')
      .trim();
  for (const line of notes.split(/\r?\n/)) {
    const heading = /^#{1,4}\s+(.+)$/.exec(line);
    if (heading) {
      groups.push({ title: plain(heading[1]), items: [] });
      continue;
    }
    const entry = /^[-*]\s+(.+)$/.exec(line);
    if (!entry) continue;
    if (groups.length === 0) groups.push({ title: 'New', items: [] });
    const bold = /^\*\*(.+?)\*\*/.exec(entry[1]);
    const short = plain(bold ? bold[1] : entry[1].split(/(?<=[.!?])\s/)[0]);
    groups[groups.length - 1].items.push(short.replace(/[.:]$/, ''));
  }
  return groups.filter(group => group.items.length > 0);
}
