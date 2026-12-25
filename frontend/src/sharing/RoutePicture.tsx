/** A route on the map, to look at: as much of the map as the route needs. */
import { useMemo, type CSSProperties, type ReactElement } from 'react';
import mapPicture from '../../../src-tauri/hud-assets/map.jpg';
import { MAP_HEIGHT, MAP_WIDTH, metresBetween, type Spot } from '../tabs/scenes/planner/geo';

/** The least of the map to show, in its pixels: closer it's only blur. */
const CLOSEST = 170;
const ROOM = 1.32;
/** Ends closer together than this are one place, in metres. */
const SAME_PLACE = 40;

const clamp = (n: number, low: number, high: number) => Math.min(Math.max(n, low), high);

export function RoutePicture({
  line,
  shape,
  small = false,
  label,
}: {
  line: Spot[];
  /** Its width divided by its height. */
  shape: number;
  /** A thumbnail: no letters on the pins. */
  small?: boolean;
  label: string;
}): ReactElement | null {
  const view = useMemo(() => {
    const xs = line.map(p => p.x);
    const ys = line.map(p => p.y);
    const [left, right] = [Math.min(...xs), Math.max(...xs)];
    const [top, bottom] = [Math.min(...ys), Math.max(...ys)];
    const width = Math.min(MAP_WIDTH, Math.max(CLOSEST, (right - left) * ROOM, (bottom - top) * ROOM * shape));
    const height = width / shape;
    return {
      width,
      height,
      x: clamp((left + right - width) / 2, 0, MAP_WIDTH - width),
      y: clamp((top + bottom - height) / 2, 0, MAP_HEIGHT - height),
    };
  }, [line, shape]);
  if (line.length === 0) return null;

  const points = line.map(p => `${p.x.toFixed(2)},${p.y.toFixed(2)}`).join(' ');
  const start = line[0];
  const end = line[line.length - 1];
  const at = (p: Spot): CSSProperties => ({
    left: `${((p.x - view.x) / view.width) * 100}%`,
    top: `${((p.y - view.y) / view.height) * 100}%`,
  });
  return (
    <div className={small ? 'route-pic small' : 'route-pic'} style={{ aspectRatio: shape }} role="img" aria-label={label}>
      <svg viewBox={`${view.x} ${view.y} ${view.width} ${view.height}`} aria-hidden="true">
        <image href={mapPicture} width={MAP_WIDTH} height={MAP_HEIGHT} />
        {line.length > 1 && (
          <>
            <polyline className="under" points={points} />
            <polyline className="over" points={points} />
          </>
        )}
      </svg>
      {line.length > 1 && metresBetween(start, end) > SAME_PLACE && (
        <span className="route-pin finish" style={at(end)}>
          {small ? '' : 'B'}
        </span>
      )}
      <span className="route-pin" style={at(start)}>
        {small || line.length === 1 ? '' : 'A'}
      </span>
      {!small && <small>Map: gtadb.org, CC BY 4.0, recolored</small>}
    </div>
  );
}
