// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import { render } from '@testing-library/react';
import type { WaypointPoint } from './waypoint-path-diagram';
import { WaypointPathDiagram } from './waypoint-path-diagram';

function point(x: number, y: number, overrides: Partial<WaypointPoint> = {}): WaypointPoint {
  return { x, y, z: 0, direction: null, ...overrides };
}

describe('WaypointPathDiagram', () => {
  it('renders nothing for an empty point list', () => {
    const { container } = render(
      <WaypointPathDiagram points={[]} highlightIndex={null} ariaLabel="empty" />,
    );
    expect(container.querySelector('svg')).toBeNull();
  });

  it('plots exactly one dot per point, for a small (2-point) fixture', () => {
    const { container } = render(
      <WaypointPathDiagram
        points={[point(0, 0), point(10, 10)]}
        highlightIndex={1}
        ariaLabel="2 points"
      />,
    );
    expect(container.querySelectorAll('circle')).toHaveLength(2);
    // A connecting line is drawn once two or more points exist.
    expect(container.querySelectorAll('path')).toHaveLength(1);
  });

  it('plots exactly one dot per point, for a larger (8-point) fixture', () => {
    const points = Array.from({ length: 8 }, (_, i) => point(i * 15, Math.sin(i) * 20));
    const { container } = render(
      <WaypointPathDiagram points={points} highlightIndex={7} ariaLabel="8 points" />,
    );
    expect(container.querySelectorAll('circle')).toHaveLength(8);
  });

  it('highlights only the given index', () => {
    const points = [point(0, 0), point(10, 0), point(20, 0)];
    const { container } = render(
      <WaypointPathDiagram points={points} highlightIndex={1} ariaLabel="3 points" />,
    );
    const circles = [...container.querySelectorAll('circle')];
    expect(circles[1].getAttribute('r')).not.toBe(circles[0].getAttribute('r'));
    expect(circles[0].getAttribute('r')).toBe(circles[2].getAttribute('r'));
  });

  it('highlights nothing when highlightIndex is null (read-only route display)', () => {
    const points = [point(0, 0), point(10, 0), point(20, 0)];
    const { container } = render(
      <WaypointPathDiagram points={points} highlightIndex={null} ariaLabel="3 points" />,
    );
    const circles = [...container.querySelectorAll('circle')];
    expect(circles[0].getAttribute('r')).toBe(circles[1].getAttribute('r'));
    expect(circles[1].getAttribute('r')).toBe(circles[2].getAttribute('r'));
  });

  it('auto-scales to fit a wide spread of world coordinates', () => {
    const points = [point(-5000, 2000), point(8000, -3000)];
    const { container } = render(
      <WaypointPathDiagram points={points} highlightIndex={null} ariaLabel="2 points" />,
    );
    const circles = [...container.querySelectorAll('circle')];
    // Both dots must land inside the 220×140 viewBox, not off-canvas.
    for (const c of circles) {
      const cx = Number(c.getAttribute('cx'));
      const cy = Number(c.getAttribute('cy'));
      expect(cx).toBeGreaterThanOrEqual(0);
      expect(cx).toBeLessThanOrEqual(220);
      expect(cy).toBeGreaterThanOrEqual(0);
      expect(cy).toBeLessThanOrEqual(140);
    }
  });

  it('degrades gracefully for a near-zero-size bounding box (points a few units apart)', () => {
    const points = [point(100, 100), point(100.5, 100.2)];
    const { container } = render(
      <WaypointPathDiagram points={points} highlightIndex={null} ariaLabel="2 points" />,
    );
    const circles = [...container.querySelectorAll('circle')];
    // The two dots render at distinct-but-sane positions rather than the
    // view blowing up to show a near-zero-size span.
    expect(circles).toHaveLength(2);
    const [a, b] = circles;
    const dx = Number(a.getAttribute('cx')) - Number(b.getAttribute('cx'));
    const dy = Number(a.getAttribute('cy')) - Number(b.getAttribute('cy'));
    expect(Math.hypot(dx, dy)).toBeLessThan(40);
  });

  describe('direction ticks', () => {
    it('draws no tick for a point with no direction', () => {
      const { container } = render(
        <WaypointPathDiagram
          points={[point(0, 0, { direction: null })]}
          highlightIndex={null}
          ariaLabel="1 point"
        />,
      );
      expect(container.querySelectorAll('line')).toHaveLength(0);
    });

    it('draws one tick per point that carries a direction', () => {
      const points = [point(0, 0, { direction: 0 }), point(10, 0, { direction: 90 })];
      const { container } = render(
        <WaypointPathDiagram points={points} highlightIndex={null} ariaLabel="2 points" />,
      );
      expect(container.querySelectorAll('line')).toHaveLength(2);
    });

    it('points a 0° tick straight up and a 90° tick to the left, as the game turns', () => {
      const points = [point(50, 50, { direction: 0 }), point(50, 50, { direction: 90 })];
      const { container } = render(
        <WaypointPathDiagram points={points} highlightIndex={null} ariaLabel="2 points" />,
      );
      const lines = [...container.querySelectorAll('line')];
      const north = lines[0];
      const west = lines[1];
      // Same origin (both points coincide); 0° should move the endpoint up
      // (smaller y) with no horizontal change, 90° should move it left
      // (smaller x) with no vertical change.
      expect(Number(north.getAttribute('x1'))).toBeCloseTo(Number(north.getAttribute('x2')), 1);
      expect(Number(north.getAttribute('y2'))).toBeLessThan(Number(north.getAttribute('y1')));
      expect(Number(west.getAttribute('x2'))).toBeLessThan(Number(west.getAttribute('x1')));
      expect(Number(west.getAttribute('y1'))).toBeCloseTo(Number(west.getAttribute('y2')), 1);
    });

    it('a 180° tick points opposite a 0° tick', () => {
      const points = [point(50, 50, { direction: 0 }), point(50, 50, { direction: 180 })];
      const { container } = render(
        <WaypointPathDiagram points={points} highlightIndex={null} ariaLabel="2 points" />,
      );
      const [north, south] = [...container.querySelectorAll('line')];
      expect(Number(north.getAttribute('y2'))).toBeLessThan(Number(north.getAttribute('y1')));
      expect(Number(south.getAttribute('y2'))).toBeGreaterThan(Number(south.getAttribute('y1')));
    });
  });

  describe('z (height) cue', () => {
    it('renders every dot identically when every point shares the same z', () => {
      const points = [point(0, 0, { z: 50 }), point(10, 0, { z: 50 }), point(20, 0, { z: 50 })];
      const { container } = render(
        <WaypointPathDiagram points={points} highlightIndex={null} ariaLabel="3 points" />,
      );
      const circles = [...container.querySelectorAll('circle')];
      const radii = circles.map(c => c.getAttribute('r'));
      const opacities = circles.map(c => c.getAttribute('opacity'));
      expect(new Set(radii).size).toBe(1);
      expect(new Set(opacities).size).toBe(1);
    });

    it('gives the highest point the largest radius and opacity across a height range', () => {
      const points = [point(0, 0, { z: 0 }), point(10, 0, { z: 50 }), point(20, 0, { z: 100 })];
      const { container } = render(
        <WaypointPathDiagram points={points} highlightIndex={null} ariaLabel="3 points" />,
      );
      const [low, mid, high] = [...container.querySelectorAll('circle')];
      const r = (c: Element) => Number(c.getAttribute('r'));
      const o = (c: Element) => Number(c.getAttribute('opacity'));
      expect(r(low)).toBeLessThan(r(mid));
      expect(r(mid)).toBeLessThan(r(high));
      expect(o(low)).toBeLessThan(o(mid));
      expect(o(mid)).toBeLessThan(o(high));
    });

    it('keeps the z cue subtle next to the highlight bump', () => {
      // A low, non-highlighted point must never out-size a highlighted one.
      const points = [point(0, 0, { z: 0 }), point(10, 0, { z: 100 })];
      const { container } = render(
        <WaypointPathDiagram points={points} highlightIndex={0} ariaLabel="2 points" />,
      );
      const [highlighted, tall] = [...container.querySelectorAll('circle')];
      expect(Number(highlighted.getAttribute('r'))).toBeGreaterThan(Number(tall.getAttribute('r')));
    });
  });

  describe('shared-component regression coverage', () => {
    it('renders a camera-waypoint dataset (yaw-as-look-direction)', () => {
      const camWaypoints: WaypointPoint[] = [
        { x: 0, y: 0, z: 0, direction: 0 },
        { x: 10, y: 10, z: 20, direction: 135 },
      ];
      const { container } = render(
        <WaypointPathDiagram
          points={camWaypoints}
          highlightIndex={1}
          ariaLabel="Top-down path of 2 camera stops"
        />,
      );
      expect(container.querySelectorAll('circle')).toHaveLength(2);
      expect(container.querySelectorAll('line')).toHaveLength(2);
    });

    it('renders a route-waypoint dataset (heading-as-travel-direction)', () => {
      const routeWaypoints: WaypointPoint[] = [
        { x: 0, y: 0, z: 0, direction: 10 },
        { x: 50, y: -20, z: 5, direction: 200 },
        { x: 120, y: 40, z: -15, direction: 310 },
      ];
      const { container } = render(
        <WaypointPathDiagram
          points={routeWaypoints}
          highlightIndex={null}
          ariaLabel="Top-down path of 3 route waypoints"
        />,
      );
      expect(container.querySelectorAll('circle')).toHaveLength(3);
      expect(container.querySelectorAll('line')).toHaveLength(3); // one direction tick per stop
      expect(container.querySelectorAll('path')).toHaveLength(1); // the connecting path line
    });
  });
});
