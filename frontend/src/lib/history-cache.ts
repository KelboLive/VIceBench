/**
 * The saved runs, fetched only when they changed. Every command is answered with
 * the whole `AppState`, and with a few hundred runs in it nearly all of that would
 * be runs the window has already. So the backend leaves them out and says which
 * version of the list there is (`history_rev`); this puts them back in, before
 * anything else sees the answer.
 */
import type { History, RunRecord } from './api.generated';

interface HasHistory {
  history: RunRecord[];
  history_rev: number;
}

const hasHistory = (answer: unknown): answer is HasHistory =>
  typeof answer === 'object' && answer !== null && 'history_rev' in answer && 'history' in answer;

let have: History | null = null;
/** One that's on its way, for everything that's answered meanwhile. */
let coming: Promise<History> | null = null;

export async function withHistory<T>(answer: T, fetch: () => Promise<History>): Promise<T> {
  if (!hasHistory(answer)) return answer;
  // At least that version: a newer list is as good.
  if (have === null || have.rev < answer.history_rev) {
    coming ??= fetch().finally(() => {
      coming = null;
    });
    const got = await coming;
    if (have === null || got.rev > have.rev) have = got;
    // Asked for before the last change, by an earlier answer.
    if (have.rev < answer.history_rev) return withHistory(answer, fetch);
  }
  return { ...answer, history: have.runs };
}

/** For tests: as after opening the window. */
export function forgetHistory(): void {
  have = null;
  coming = null;
}
