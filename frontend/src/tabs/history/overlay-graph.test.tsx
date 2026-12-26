// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import { render } from '@testing-library/react';
import type { Snapshot } from '../../lib/api';
import { OverlayGraph } from './overlay-graph';

describe('OverlayGraph', () => {
  it('puts runs on top of each other, whenever they were done', () => {
    const run = (began: number) =>
      Array.from({ length: 5 }, (_, i) => ({ t_ms: began + i * 1000, frame_ms: 10 + i }) as Snapshot);
    render(
      <OverlayGraph
        series={[
          { id: 'a', label: 'a', color: 'red', samples: run(300_000) },
          { id: 'b', label: 'b', color: 'blue', samples: run(1_200_000) },
        ]}
      />,
    );
    const [a, b] = [...document.querySelectorAll('path')].map(path => path.getAttribute('d'));
    expect(a).toMatch(/^M34\.0,/);
    expect(b).toBe(a);
    const times = [...document.querySelectorAll('.axis-x span')].map(s => s.textContent);
    expect(times).toEqual(['0s', '1s', '3s', '4s']);
  });
});
