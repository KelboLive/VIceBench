import { describe, expect, it } from 'vitest';
import { whatsNew } from './app-update';

describe('whatsNew', () => {
  it('keeps what names each change', () => {
    const notes =
      'An introduction.\n\n### Added\n\n- **In-game menu** — `F11` opens it.\n- **Draw a route.** On the map.\n  a second line\n\n### Fixed\n\n- Labels no longer overlap when `x`. More about it.\n';
    expect(whatsNew(notes)).toEqual([
      { title: 'Added', items: ['In-game menu', 'Draw a route'] },
      { title: 'Fixed', items: ['Labels no longer overlap when x'] },
    ]);
  });

  it('copes with notes that have no headings, or none at all', () => {
    expect(whatsNew('* See [the page](https://x.y) for more')).toEqual([
      { title: 'New', items: ['See the page for more'] },
    ]);
    expect(whatsNew('')).toEqual([]);
    expect(whatsNew('## Empty\n\nJust prose.')).toEqual([]);
  });
});
