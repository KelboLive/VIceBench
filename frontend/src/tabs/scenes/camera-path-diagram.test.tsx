// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import { render } from '@testing-library/react';
import type { CamWaypointRow } from '../../lib/api';
import { CameraPathDiagram } from './camera-path-diagram';

function waypoint(x: number, y: number): CamWaypointRow {
  return { x, y, z: 0, leg_ms: null, label: null };
}

describe('CameraPathDiagram', () => {
  it('renders nothing for an empty waypoint list', () => {
    const { container } = render(<CameraPathDiagram waypoints={[]} highlightIndex={null} />);
    expect(container.querySelector('svg')).toBeNull();
  });

  it('plots exactly one dot per waypoint, for a small (2-point) fixture', () => {
    const { container } = render(
      <CameraPathDiagram waypoints={[waypoint(0, 0), waypoint(10, 10)]} highlightIndex={1} />,
    );
    expect(container.querySelectorAll('circle')).toHaveLength(2);
    // A connecting line is drawn once two or more points exist.
    expect(container.querySelectorAll('path')).toHaveLength(1);
  });

  it('plots exactly one dot per waypoint, for a larger (8-point) fixture', () => {
    const waypoints = Array.from({ length: 8 }, (_, i) => waypoint(i * 15, Math.sin(i) * 20));
    const { container } = render(<CameraPathDiagram waypoints={waypoints} highlightIndex={7} />);
    expect(container.querySelectorAll('circle')).toHaveLength(8);
  });

  it('highlights only the given index', () => {
    const waypoints = [waypoint(0, 0), waypoint(10, 0), waypoint(20, 0)];
    const { container } = render(<CameraPathDiagram waypoints={waypoints} highlightIndex={1} />);
    const circles = [...container.querySelectorAll('circle')];
    expect(circles[1].getAttribute('r')).not.toBe(circles[0].getAttribute('r'));
    expect(circles[0].getAttribute('r')).toBe(circles[2].getAttribute('r'));
  });

  it('auto-scales to fit a wide spread of world coordinates', () => {
    const waypoints = [waypoint(-5000, 2000), waypoint(8000, -3000)];
    const { container } = render(<CameraPathDiagram waypoints={waypoints} highlightIndex={null} />);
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

  it('degrades gracefully for a near-zero-size bounding box (stops a few units apart)', () => {
    const waypoints = [waypoint(100, 100), waypoint(100.5, 100.2)];
    const { container } = render(<CameraPathDiagram waypoints={waypoints} highlightIndex={null} />);
    const circles = [...container.querySelectorAll('circle')];
    // The two dots render at distinct-but-sane positions rather than the
    // view blowing up to show a near-zero-size span.
    expect(circles).toHaveLength(2);
    const [a, b] = circles;
    const dx = Number(a.getAttribute('cx')) - Number(b.getAttribute('cx'));
    const dy = Number(a.getAttribute('cy')) - Number(b.getAttribute('cy'));
    expect(Math.hypot(dx, dy)).toBeLessThan(40);
  });
});
