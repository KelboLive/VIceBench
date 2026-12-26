import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { History, RunRecord } from './api.generated';
import { forgetHistory, withHistory } from './history-cache';

const run = (id: string) => ({ id }) as RunRecord;
const list = (rev: number, ...ids: string[]): History => ({ rev, runs: ids.map(run) });
const answer = (history_rev: number) => ({ history: [] as RunRecord[], history_rev, other: 1 });
const ids = (state: { history: RunRecord[] }) => state.history.map(r => r.id);

describe('withHistory', () => {
  beforeEach(forgetHistory);

  it('fetches the runs once, and again when they changed', async () => {
    const fetch = vi.fn(() => Promise.resolve(list(0, 'a')));
    const first = await withHistory(answer(0), fetch);
    expect(first).toMatchObject({ other: 1 });
    expect(ids(first)).toEqual(['a']);
    const second = await withHistory(answer(0), fetch);
    // The very same list, so nothing that shows it has to be drawn again.
    expect(second.history).toBe(first.history);
    expect(fetch).toHaveBeenCalledTimes(1);

    fetch.mockResolvedValue(list(1, 'b', 'a'));
    expect(ids(await withHistory(answer(1), fetch))).toEqual(['b', 'a']);
    expect(fetch).toHaveBeenCalledTimes(2);
    // An answer from before that comes late.
    expect(ids(await withHistory(answer(0), fetch))).toEqual(['b', 'a']);
    expect(fetch).toHaveBeenCalledTimes(2);
  });

  it('shares one fetch, and asks again when that was too early', async () => {
    let give: (h: History) => void = () => {};
    const fetch = vi
      .fn<() => Promise<History>>()
      .mockImplementationOnce(() => new Promise(resolve => (give = resolve)))
      .mockResolvedValue(list(2, 'new'));
    const early = withHistory(answer(1), fetch);
    const late = withHistory(answer(2), fetch);
    expect(fetch).toHaveBeenCalledTimes(1);
    give(list(1, 'old'));
    expect(ids(await late)).toEqual(['new']);
    expect((await early).history).toHaveLength(1);
    expect(fetch).toHaveBeenCalledTimes(2);
  });

  it('fails like the command, and tries again with the next one', async () => {
    const fetch = vi.fn().mockRejectedValueOnce('gone').mockResolvedValue(list(1, 'a'));
    await expect(withHistory(answer(1), fetch)).rejects.toBe('gone');
    expect(ids(await withHistory(answer(1), fetch))).toEqual(['a']);
  });

  it('leaves other answers alone', async () => {
    const fetch = vi.fn();
    for (const other of [null, 'text', 3, [run('a')], { rev: 1, runs: [] }]) {
      expect(await withHistory(other, fetch)).toBe(other);
    }
    expect(fetch).not.toHaveBeenCalled();
  });
});
