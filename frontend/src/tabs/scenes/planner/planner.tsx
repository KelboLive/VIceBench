/**
 * Plan a scene on the map: click a route, choose how to go along it (drive,
 * walk or fly the camera), and save it as a scene. Nothing has to be recorded
 * and the game doesn't have to be open.
 *
 * Takes the Scenes tab's place while it's open. All the geometry is in
 * geo.ts; the backend turns the result into a scene (`scene_plan.rs`).
 */
import { PluginLink } from '../../../components/PluginLink';
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type PointerEvent,
  type ReactElement,
} from 'react';
import type { LocationCatalogEntry, ScenePlan, VehicleCatalogEntry } from '../../../lib/api';
import { Dropdown } from '../../../components/Dropdown';
import { WEATHERS } from '../../../lib/weather';
import { CatalogPickerModal, type CatalogPickerItem } from '../catalog-picker';
import { DRIVE_STYLES, aboutLong } from '../helpers';
import {
  MAP_HEIGHT,
  MAP_WIDTH,
  along,
  cutOff,
  legsOf,
  lengthOf,
  metresBetween,
  nearestRoad,
  pathOf,
  toGame,
  toMap,
  type Kind,
  type Spot,
} from './geo';
import { nameFor, placeAt, type Place } from './places';
import mapPicture from '../../../../../src-tauri/hud-assets/map.jpg';

type Point = Spot & { id: number };

type Look = NonNullable<ScenePlan['look']>;

interface Draft {
  kind: Kind;
  points: Point[];
  /** Typed by hand; empty follows the route. */
  name: string;
  vehicle: { name: string; label: string };
  driveSpeed: string;
  style: ScenePlan['style'];
  walkSpeed: string;
  flySpeed: string;
  height: string;
  /** The height it ends at; empty stays the same. */
  endHeight: string;
  tilt: string;
  look: Look;
  /** What the camera watches, for `look` "Spot". */
  spot: Spot | null;
  lean: boolean;
  weather: string;
  streets: boolean;
  roundTrip: boolean;
}

const EMPTY: Draft = {
  kind: 'Drive',
  points: [],
  name: '',
  vehicle: { name: 'sultan', label: 'Sultan' },
  driveSpeed: '22.2',
  style: 'Fast',
  walkSpeed: '1.5',
  flySpeed: '15',
  height: '40',
  endHeight: '',
  tilt: '-15',
  look: 'Ahead',
  spot: null,
  lean: true,
  weather: '',
  streets: false,
  roundTrip: false,
};

/** Kept while the app is open, so leaving the map to look something up
 * doesn't throw the route away. */
let kept: Draft = EMPTY;

const KINDS: { kind: Kind; label: string }[] = [
  { kind: 'Drive', label: 'Drive' },
  { kind: 'Walk', label: 'Walk' },
  { kind: 'Fly', label: 'Fly the camera' },
];
/** Metres a second. */
const DRIVE_SPEEDS = [
  { value: '13.9', label: 'Relaxed, 50 km/h' },
  { value: '22.2', label: 'Normal, 80 km/h' },
  { value: '33.3', label: 'Fast, 120 km/h' },
  { value: '50', label: 'Flat out, 180 km/h' },
];
const WALK_SPEEDS = [
  { value: '1.5', label: 'Walk' },
  { value: '3.5', label: 'Run' },
  { value: '6', label: 'Sprint' },
];
const FLY_SPEEDS = [
  { value: '8', label: 'Slow, 30 km/h' },
  { value: '15', label: 'Normal, 55 km/h' },
  { value: '30', label: 'Fast, 110 km/h' },
];
const HEIGHTS = [
  { value: '8', label: 'Low, 8 m' },
  { value: '20', label: 'Lamp posts, 20 m' },
  { value: '40', label: 'Rooftops, 40 m' },
  { value: '100', label: 'High, 100 m' },
  { value: '250', label: 'Aerial, 250 m' },
];
const LOOKS = [
  { value: 'Ahead', label: 'Where it’s going' },
  { value: 'Spot', label: 'At a spot you pick' },
  { value: 'Sides', label: 'From side to side' },
  { value: 'Around', label: 'Slowly all around' },
];
const TILTS = [
  { value: '0', label: 'Level' },
  { value: '-15', label: 'A little down' },
  { value: '-35', label: 'Down' },
  { value: '-60', label: 'Steeply down' },
];
const WAYS = {
  Walk: [
    { value: 'free', label: 'The shortest way' },
    { value: 'streets', label: 'Along the streets' },
  ],
  Fly: [
    { value: 'free', label: 'A smooth curve' },
    { value: 'streets', label: 'Along the streets' },
  ],
};

/** The watched spot, where a point's id goes. */
const SPOT = -1;

/** Degrees the camera is turned from the way it's going, clockwise, a `share`
 * of the way along: the same as `scene_plan.rs` gives the stops. */
function panned(look: Look, share: number, stops: number): number {
  const at = share * Math.max(1, stops - 1);
  if (look === 'Sides') return -50 * Math.sin((at / 8) * 2 * Math.PI);
  if (look === 'Around') return -(at / 12) * 360;
  return 0;
}

/** Where between the points somewhere on the line belongs: where it adds the
 * least to the way. */
function between(points: Spot[], at: Spot, roundTrip: boolean): number {
  let best = points.length;
  let least = Infinity;
  for (let i = 1; i < points.length + (roundTrip ? 1 : 0); i++) {
    const [a, b] = [points[i - 1], points[i % points.length]];
    const more = metresBetween(a, at) + metresBetween(at, b) - metresBetween(a, b);
    if (more < least) [best, least] = [i, more];
  }
  return best;
}

const MIN_ZOOM = 0.15;
const MAX_ZOOM = 4;
const clamp = (v: number, low: number, high: number) => Math.min(high, Math.max(low, v));

interface View {
  x: number;
  y: number;
  zoom: number;
}

/** A drive's points are on roads. */
const settled = (kind: Kind, points: Point[]): Point[] =>
  kind === 'Drive' ? points.map(p => ({ ...p, ...(nearestRoad(p) ?? { x: p.x, y: p.y }) })) : points;

/** The view that shows all of `line` in a window of this size. */
function fitted(line: Spot[], width: number, height: number): View {
  if (line.length === 0) {
    const zoom = Math.max(MIN_ZOOM, Math.min(width / MAP_WIDTH, height / MAP_HEIGHT) * 1.6);
    return { x: 1740, y: 1500, zoom };
  }
  const xs = line.map(p => p.x);
  const ys = line.map(p => p.y);
  const [left, right] = [Math.min(...xs), Math.max(...xs)];
  const [top, bottom] = [Math.min(...ys), Math.max(...ys)];
  const zoom = Math.min(
    1.6,
    (width - 160) / Math.max(60, right - left),
    (height - 190) / Math.max(60, bottom - top),
  );
  return { x: (left + right) / 2, y: (top + bottom) / 2, zoom: clamp(zoom, MIN_ZOOM, MAX_ZOOM) };
}

export function Planner(props: {
  /** The kind of route to plan first. */
  start?: Kind;
  busy: boolean;
  /** The game is up, so a saved scene can be tried straight away. */
  attached: boolean;
  hasVicehook: boolean;
  sceneNames: string[];
  locations: LocationCatalogEntry[] | null;
  vehicles: VehicleCatalogEntry[] | null;
  /** The vehicle list is about to be shown. */
  onNeedVehicles: () => void;
  /** `true` once it's saved. */
  onSave: (plan: ScenePlan) => Promise<boolean>;
  /** Runs it once in the game, without saving it. */
  onTry: (plan: ScenePlan) => void;
  /** A route is being tried right now. */
  trying: boolean;
  onStop: () => void;
  onClose: () => void;
}): ReactElement {
  const { locations, vehicles, sceneNames } = props;
  const [draft, setDraft] = useState<Draft>(() =>
    props.start === undefined ? kept : { ...kept, kind: props.start, points: settled(props.start, kept.points) },
  );
  const { kind, points, streets, roundTrip } = draft;
  const [selected, setSelected] = useState<number | null>(null);
  const [say, setSay] = useState<string | null>(null);
  const [share, setShare] = useState<number | null>(null);
  const [picking, setPicking] = useState(false);
  const [size, setSize] = useState({ width: 900, height: 700 });
  const [view, setView] = useState<View>(() => fitted(kept.points, 900, 700));
  const mapRef = useRef<HTMLDivElement | null>(null);
  const drag = useRef<{ x: number; y: number; view: View; point: number | null; moved: boolean } | null>(null);
  const [dragging, setDragging] = useState<number | null>(null);

  useEffect(() => {
    kept = draft;
  }, [draft]);

  /** The points as they were, for undo. */
  const past = useRef<Point[][]>([]);
  const [undoable, setUndoable] = useState(false);
  const remember = (was: Point[]) => {
    past.current = [...past.current.slice(-49), was];
    setUndoable(true);
  };
  const undo = () => {
    const was = past.current.pop();
    setUndoable(past.current.length > 0);
    if (was === undefined) return;
    change({ points: was });
    setSelected(null);
    setSay(null);
  };

  const change = (patch: Partial<Draft>) => {
    setShare(null);
    setDraft(d => ({ ...d, ...patch }));
  };

  // ── The route ─────────────────────────────────────────────────────────
  const shape = useMemo(() => ({ kind, points, streets, roundTrip }), [kind, points, streets, roundTrip]);
  const legs = useMemo(() => legsOf(shape), [shape]);
  const line = useMemo(() => legs.flat(), [legs]);
  const metres = lengthOf(line);
  const speed = Number({ Drive: draft.driveSpeed, Walk: draft.walkSpeed, Fly: draft.flySpeed }[kind]);

  const places = useMemo<Place[]>(
    () =>
      (locations ?? []).flatMap(l =>
        l.x === null || l.y === null ? [] : [{ name: l.name, region: l.region, ...toMap({ x: l.x, y: l.y }) }],
      ),
    [locations],
  );
  const suggested = nameFor(kind, points, places, sceneNames);
  const name = draft.name.trim() === '' ? suggested : draft.name.trim();

  // Looked up once for each change of the points, not for every look around.
  const offRoad = useMemo(
    () => (kind === 'Drive' ? points.findIndex(p => nearestRoad(p) === null) : -1),
    [kind, points],
  );
  const problem = (() => {
    if (points.length === 0) return 'Add a start on the map first.';
    if (points.length === 1) return 'Add a second point first.';
    if (offRoad >= 0) return `Point ${offRoad + 1} is too far from a road to drive to. Move it closer to one.`;
    if (dragging === null) {
      const cut = cutOff(shape);
      if (cut >= 0) return `No road leads to point ${cut + 1}. It may be on an island. Move it to the mainland.`;
    }
    if (sceneNames.includes(name)) return `You already have a scene called “${name}”.`;
    return null;
  })();

  // ── Points ────────────────────────────────────────────────────────────
  const settle = useCallback(
    (at: Spot): Spot | null => {
      const inside = { x: clamp(at.x, 0, MAP_WIDTH), y: clamp(at.y, 0, MAP_HEIGHT) };
      return kind === 'Drive' ? nearestRoad(inside) : inside;
    },
    [kind],
  );
  const NO_ROAD = 'There’s no road within 120 m of there. Pick a spot closer to one.';

  const pick = (look: Look) => {
    if (look !== 'Spot' || draft.spot !== null) return change({ look });
    // In the middle of the route to begin with, to be dragged where it belongs.
    const around = points.length > 0 ? points : [view];
    const middle = (axis: 'x' | 'y') => around.reduce((sum, p) => sum + p[axis], 0) / around.length;
    change({ look, spot: { x: middle('x'), y: middle('y') } });
    setSay('Drag the eye onto what the camera should watch.');
  };
  const turnRound = () => {
    remember(points);
    change({ points: [...points].reverse() });
    setSelected(null);
  };

  /** On the line it goes in between, anywhere else at the end. */
  const add = (at: Spot, onLine = false) => {
    const spot = settle(at);
    if (spot === null) return setSay(NO_ROAD);
    const last = points[points.length - 1];
    if (!onLine && last !== undefined && metresBetween(last, spot) < 5) return;
    const id = Math.max(0, ...points.map(p => p.id)) + 1;
    const where = onLine ? between(points, spot, roundTrip) : points.length;
    remember(points);
    change({ points: [...points.slice(0, where), { ...spot, id }, ...points.slice(where)] });
    setSelected(id);
    if (onLine) return setSay(null);
    setSay(
      kind === 'Drive' && last !== undefined && metresBetween(last, spot) < 90
        ? 'That’s close to the last point. The driver may pass over points less than 90 m apart.'
        : null,
    );
  };
  const remove = (id: number) => {
    remember(points);
    change({ points: points.filter(p => p.id !== id) });
    setSelected(null);
    setSay(null);
  };
  const switchTo = (next: Kind) => {
    change({ kind: next, points: settled(next, points) });
    setSay(null);
  };

  // ── Moving around the map ─────────────────────────────────────────────
  const zoomBy = useCallback(
    (by: number, at?: Spot) =>
      setView(v => {
        const zoom = clamp(v.zoom * by, MIN_ZOOM, MAX_ZOOM);
        const dx = at === undefined ? 0 : at.x - size.width / 2;
        const dy = at === undefined ? 0 : at.y - size.height / 2;
        return { zoom, x: v.x + dx / v.zoom - dx / zoom, y: v.y + dy / v.zoom - dy / zoom };
      }),
    [size],
  );
  const inside = (e: { clientX: number; clientY: number }): Spot => {
    const box = mapRef.current!.getBoundingClientRect();
    return { x: e.clientX - box.left, y: e.clientY - box.top };
  };
  const spotAt = (p: Spot): Spot => ({
    x: view.x + (p.x - size.width / 2) / view.zoom,
    y: view.y + (p.y - size.height / 2) / view.zoom,
  });

  useLayoutEffect(() => {
    const el = mapRef.current;
    if (el === null || typeof ResizeObserver === 'undefined') return;
    let first = true;
    const observer = new ResizeObserver(() => {
      if (el.clientWidth === 0) return;
      setSize({ width: el.clientWidth, height: el.clientHeight });
      if (first) setView(fitted(kept.points, el.clientWidth, el.clientHeight));
      first = false;
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  // React's own wheel handler can't stop the page from scrolling.
  useEffect(() => {
    const el = mapRef.current;
    if (el === null) return;
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      const box = el.getBoundingClientRect();
      zoomBy(Math.exp(-clamp(e.deltaY, -120, 120) / 600), { x: e.clientX - box.left, y: e.clientY - box.top });
    };
    el.addEventListener('wheel', onWheel, { passive: false });
    return () => el.removeEventListener('wheel', onWheel);
  }, [zoomBy]);

  const onDown = (e: PointerEvent, point: number | null) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    mapRef.current?.focus({ preventScroll: true });
    mapRef.current?.setPointerCapture?.(e.pointerId);
    drag.current = { x: e.clientX, y: e.clientY, view, point, moved: false };
    if (point !== null && point !== SPOT) setSelected(point);
  };
  const onMove = (e: PointerEvent) => {
    const d = drag.current;
    if (d === null) return;
    if (!d.moved && Math.hypot(e.clientX - d.x, e.clientY - d.y) < 5) return;
    d.moved = true;
    if (d.point === null) {
      setView({
        ...d.view,
        x: d.view.x - (e.clientX - d.x) / d.view.zoom,
        y: d.view.y - (e.clientY - d.y) / d.view.zoom,
      });
      return;
    }
    setDragging(d.point);
    const at = spotAt(inside(e));
    if (d.point === SPOT) return change({ spot: at });
    change({ points: points.map(p => (p.id === d.point ? { ...p, ...at } : p)) });
  };
  const before = useRef<Point[]>(points);
  /** Close enough to the line on the screen to mean it. */
  const nearLine = (at: Spot) =>
    line.some((b, i) => {
      if (i === 0) return false;
      const a = line[i - 1];
      const square = (b.x - a.x) ** 2 + (b.y - a.y) ** 2;
      const k = square === 0 ? 0 : clamp(((at.x - a.x) * (b.x - a.x) + (at.y - a.y) * (b.y - a.y)) / square, 0, 1);
      return Math.hypot(a.x + (b.x - a.x) * k - at.x, a.y + (b.y - a.y) * k - at.y) * view.zoom < 9;
    });
  const onUp = (e: PointerEvent) => {
    const d = drag.current;
    drag.current = null;
    setDragging(null);
    if (d === null) return;
    if (d.point === null) {
      const at = spotAt(inside(e));
      if (!d.moved) add(at, nearLine(at));
      return;
    }
    if (!d.moved || d.point === SPOT) return;
    const spot = settle(spotAt(inside(e)));
    if (spot === null) {
      change({ points: before.current });
      setSay(NO_ROAD);
      return;
    }
    remember(before.current);
    change({ points: points.map(p => (p.id === d.point ? { ...p, ...spot } : p)) });
    setSay(null);
  };
  const onCancel = () => {
    if (drag.current?.point != null && drag.current.point !== SPOT && drag.current.moved) change({ points: before.current });
    drag.current = null;
    setDragging(null);
  };

  const showAll = () => setView(fitted(line.length > 0 ? line : points, size.width, size.height));
  const onKey = (e: KeyboardEvent) => {
    const step = 90 / view.zoom;
    const pan = (dx: number, dy: number) => setView(v => ({ ...v, x: v.x + dx, y: v.y + dy }));
    if (e.key === 'ArrowLeft') pan(-step, 0);
    else if (e.key === 'ArrowRight') pan(step, 0);
    else if (e.key === 'ArrowUp') pan(0, -step);
    else if (e.key === 'ArrowDown') pan(0, step);
    else if (e.key === 'Enter') add({ x: view.x, y: view.y });
    else if (e.key === '+' || e.key === '=') zoomBy(1.3);
    else if (e.key === '-') zoomBy(1 / 1.3);
    else if (e.key === 'z' && (e.ctrlKey || e.metaKey)) undo();
    else if (e.key === 'Backspace' || e.key === 'Delete') {
      const id = selected ?? points[points.length - 1]?.id;
      if (id !== undefined) remove(id);
    } else return;
    e.preventDefault();
  };

  // ── Preview ───────────────────────────────────────────────────────────
  const previewing = share !== null;
  useEffect(() => {
    if (!previewing) return;
    let frame = 0;
    let began: number | null = null;
    const took = clamp(metres / 400, 5, 14) * 1000;
    const step = (now: number) => {
      began ??= now;
      const at = (now - began) / took;
      setShare(at >= 1 ? null : at);
      if (at < 1) frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
  }, [previewing, metres]);

  // ── Saving ────────────────────────────────────────────────────────────
  const path = useMemo(() => (dragging === null ? pathOf(shape) : []), [shape, dragging]);
  const marker = (() => {
    if (share === null || line.length < 2) return null;
    const at = along(line, share);
    if (kind !== 'Fly') return at;
    const watched = draft.look === 'Spot' ? draft.spot : null;
    if (watched === null) return { ...at, turn: at.turn + panned(draft.look, share, path.length) };
    return { ...at, turn: (Math.atan2(watched.x - at.x, at.y - watched.y) * 180) / Math.PI };
  })();
  const planned = (): ScenePlan | null => {
    if (problem !== null) {
      setSay(problem);
      return null;
    }
    return {
      name,
      kind,
      path,
      speed,
      style: draft.style,
      vehicle: kind === 'Drive' ? draft.vehicle.name : null,
      height: Number(draft.height),
      tilt: Number(draft.tilt),
      look: draft.look,
      spot: draft.look === 'Spot' && draft.spot !== null ? toGame(draft.spot) : null,
      end_height: draft.endHeight === '' ? null : Number(draft.endHeight),
      lean: draft.look === 'Ahead' && draft.lean,
      weather: draft.weather,
    };
  };
  const save = async () => {
    const plan = planned();
    if (plan !== null && (await props.onSave(plan))) {
      const look = draft.look === 'Spot' ? 'Ahead' : draft.look;
      kept = { ...draft, points: [], spot: null, look, name: '' };
    }
  };
  const tryIt = () => {
    const plan = planned();
    if (plan !== null) props.onTry(plan);
  };

  const X = (x: number) => (x - view.x) * view.zoom + size.width / 2;
  const Y = (y: number) => (y - view.y) * view.zoom + size.height / 2;
  const drawn = (leg: Spot[]) => leg.map(p => `${X(p.x).toFixed(1)},${Y(p.y).toFixed(1)}`).join(' ');
  const last = points.length - 1;
  const role = (i: number) => (i === 0 ? 'Start' : i === last && !roundTrip ? 'Finish' : 'On the way');
  const pinClass = (i: number) => (i === 0 ? ' start' : i === last && !roundTrip ? ' finish' : '');

  const vehicleRows: CatalogPickerItem[] | null =
    vehicles?.map((v, i) => ({
      key: `${i}:${v.name}`,
      name: v.name,
      label: v.display,
      category: v.category,
      meta: null,
      resolvable: v.resolvable,
    })) ?? null;

  const choice = (label: string, value: string, options: { value: string; label: string }[], set: (v: string) => void) => (
    <div className="rp-choice">
      <span>{label}</span>
      <Dropdown value={value} options={options} ariaLabel={label} onChange={set} />
    </div>
  );

  return (
    <div className="rp">
      <section className="rp-panel" aria-label="Your route">
        <div className="rp-scroll">
        <div className="rp-top">
          <button type="button" className="btn small ghost quiet" onClick={props.onClose}>
            Back to scenes
          </button>
        </div>
        <div className="rp-kinds" role="group" aria-label="How to go">
          {KINDS.map(k => (
            <button key={k.kind} type="button" aria-pressed={kind === k.kind} onClick={() => switchTo(k.kind)}>
              {k.label}
            </button>
          ))}
        </div>
        <div className="rp-length">
          <b>{points.length > 1 ? `${(metres / 1000).toFixed(1)} km` : 'No route yet'}</b>
          {points.length > 1 && <span>{aboutLong(metres / speed)}</span>}
        </div>

        <ol className="rp-points">
          {points.length === 0 && (
            <li className="rp-empty">
              {kind === 'Drive'
                ? 'Click a road on the map for the start. Then click the places to drive to, in order.'
                : kind === 'Walk'
                  ? 'Click where to start walking. Then click the places to walk to, in order.'
                  : 'Click where the camera starts. Then click the places to fly over, in order.'}
            </li>
          )}
          {points.map((p, i) => {
            const at = placeAt(p, places);
            return (
              <li key={p.id} className={selected === p.id ? 'sel' : undefined}>
                <button
                  type="button"
                  className="rp-point"
                  aria-label={`Show point ${i + 1}, ${at.label}`}
                  onClick={() => {
                    setSelected(p.id);
                    setView(v => ({ x: p.x, y: p.y, zoom: Math.max(v.zoom, 0.9) }));
                  }}
                >
                  <span className={`rp-dot${pinClass(i)}`}>{i + 1}</span>
                  <span className="rp-where">
                    <b>{at.label}</b>
                    <small>{role(i)}</small>
                  </span>
                </button>
                <button
                  type="button"
                  className="rp-remove"
                  aria-label={`Remove point ${i + 1}`}
                  onClick={() => remove(p.id)}
                >
                  <svg viewBox="0 0 16 16" aria-hidden="true">
                    <path d="M4 4l8 8M12 4l-8 8" />
                  </svg>
                </button>
              </li>
            );
          })}
        </ol>

        <div className="rp-choices">
          {kind === 'Drive' && (
            <div className="rp-choice">
              <span>Vehicle</span>
              <button
                type="button"
                className="rp-pick"
                onClick={() => {
                  props.onNeedVehicles();
                  setPicking(true);
                }}
              >
                {draft.vehicle.label}
              </button>
            </div>
          )}
          {kind === 'Drive' && choice('Speed', draft.driveSpeed, DRIVE_SPEEDS, v => change({ driveSpeed: v }))}
          {kind === 'Drive' &&
            choice('Driving', draft.style, DRIVE_STYLES, v => change({ style: v as Draft['style'] }))}
          {kind === 'Walk' && choice('Pace', draft.walkSpeed, WALK_SPEEDS, v => change({ walkSpeed: v }))}
          {kind === 'Fly' && choice('Height', draft.height, HEIGHTS, v => change({ height: v }))}
          {kind === 'Fly' && choice('Speed', draft.flySpeed, FLY_SPEEDS, v => change({ flySpeed: v }))}
          {kind === 'Fly' &&
            choice(
              'Ends at',
              draft.endHeight,
              [{ value: '', label: 'The same height' }, ...HEIGHTS],
              v => change({ endHeight: v }),
            )}
          {kind === 'Fly' && choice('Camera looks', draft.look, LOOKS, v => pick(v as Look))}
          {kind === 'Fly' && draft.look !== 'Spot' && choice('Tilt', draft.tilt, TILTS, v => change({ tilt: v }))}
          {kind !== 'Drive' &&
            choice('Way', streets ? 'streets' : 'free', WAYS[kind], v => change({ streets: v === 'streets' }))}
          {choice(
            'Weather',
            draft.weather,
            [
              { value: '', label: 'As it is' },
              ...WEATHERS.map(w => ({ value: w.id, label: w.label })),
            ],
            v => change({ weather: v }),
          )}
          <button
            type="button"
            className="rp-choice rp-switch"
            role="switch"
            aria-checked={roundTrip}
            onClick={() => change({ roundTrip: !roundTrip })}
          >
            <span>End back at the start</span>
            <i aria-hidden="true" />
          </button>
          {kind === 'Fly' && draft.look === 'Ahead' && (
            <button
              type="button"
              className="rp-choice rp-switch"
              role="switch"
              aria-checked={draft.lean}
              onClick={() => change({ lean: !draft.lean })}
            >
              <span>Lean into the turns</span>
              <i aria-hidden="true" />
            </button>
          )}
        </div>

        {kind === 'Fly' && points.length > 1 && (
          <p className="rp-note">
            The first flight visits {path.length} places along the route to measure the ground, so the camera clears
            hills and buildings. After that it flies straight away.
          </p>
        )}

        </div>
        <label className="field rp-name">
          Name
          <input
            type="text"
            value={draft.name}
            placeholder={suggested}
            maxLength={80}
            onChange={e => change({ name: e.target.value })}
          />
        </label>
        <div className="rp-actions">
          <button type="button" className="btn primary" disabled={props.busy} onClick={() => void save()}>
            Save as a scene
          </button>
          <button
            type="button"
            className="btn ghost"
            disabled={!props.trying && (props.busy || !props.attached || !props.hasVicehook)}
            title={
              !props.hasVicehook
                ? 'Install the VIceBench plugin in App settings first.'
                : props.attached
                  ? 'Runs it once in the game, without saving or measuring.'
                  : 'Start the game first.'
            }
            onClick={() => (props.trying ? props.onStop() : tryIt())}
          >
            {props.trying ? 'Stop' : 'Try it now'}
          </button>
        </div>
        {!props.hasVicehook && (
          <p className="meta-fine mt-8">
            Trying it needs the VIceBench plugin. <PluginLink plugin="plugin-natives">Install it</PluginLink>
          </p>
        )}
        {props.hasVicehook && !props.attached && (
          <p className="meta-fine mt-8" role="status">
            Start the game to try it. You can save it without.
          </p>
        )}
      </section>

      <div
        ref={mapRef}
        className="rp-map"
        tabIndex={0}
        role="application"
        aria-label="Map of Leonida. Arrow keys move it, Enter adds a point in the middle, Backspace removes one, plus and minus zoom."
        onKeyDown={onKey}
        onPointerDown={e => onDown(e, null)}
        onPointerMove={onMove}
        onPointerUp={onUp}
        onPointerCancel={onCancel}
      >
        <img
          src={mapPicture}
          alt=""
          draggable={false}
          style={{
            width: MAP_WIDTH,
            height: MAP_HEIGHT,
            transform: `translate(${X(0)}px, ${Y(0)}px) scale(${view.zoom})`,
          }}
        />
        <svg aria-hidden="true" width={size.width} height={size.height}>
          {legs.map((leg, i) => (
            <polyline key={`under${i}`} className="under" points={drawn(leg)} />
          ))}
          {legs.map((leg, i) => (
            <polyline
              key={`over${i}`}
              className={
                kind === 'Walk' && !streets
                  ? 'over loose'
                  : roundTrip && legs.length > 1 && i === legs.length - 1
                    ? 'over back'
                    : 'over'
              }
              points={drawn(leg)}
            />
          ))}
        </svg>
        {points.map((p, i) => (
          <span
            key={p.id}
            className={`rp-pin${pinClass(i)}${selected === p.id ? ' sel' : ''}`}
            style={{ left: X(p.x), top: Y(p.y) }}
            onPointerDown={e => {
              before.current = points;
              onDown(e, p.id);
            }}
          >
            <span>{i + 1}</span>
          </span>
        ))}
        {kind === 'Fly' && draft.look === 'Spot' && draft.spot !== null && (
          <span
            className="rp-pin eye"
            title="What the camera watches. Drag it."
            style={{ left: X(draft.spot.x), top: Y(draft.spot.y) }}
            onPointerDown={e => onDown(e, SPOT)}
          >
            <span>
              <svg viewBox="0 0 24 24" aria-hidden="true">
                <path d="M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12z" />
                <circle cx="12" cy="12" r="2.8" />
              </svg>
            </span>
          </span>
        )}
        {marker !== null && (
          <svg
            className="rp-marker"
            aria-hidden="true"
            viewBox="0 0 26 26"
            style={{ left: X(marker.x), top: Y(marker.y), '--turn': `${marker.turn}deg` } as CSSProperties}
          >
            {kind === 'Fly' && <path className="sees" d="M13 13L-12-34a54 54 0 0 1 50 0z" />}
            <path d="M13 1l9 22-9-5-9 5z" />
          </svg>
        )}

        <div className="rp-say" role="status">
          {say !== null && <div>{say}</div>}
        </div>
        <div className="rp-tools" onPointerDown={e => e.stopPropagation()}>
          <button type="button" aria-label="Zoom in" onClick={() => zoomBy(1.4)}>
            <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M9 3v12M3 9h12" /></svg>
          </button>
          <button type="button" aria-label="Zoom out" onClick={() => zoomBy(1 / 1.4)}>
            <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M3 9h12" /></svg>
          </button>
          <button type="button" aria-label="Show the whole route" title="Show the whole route" onClick={showAll}>
            <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M2 6V2h4M12 2h4v4M16 12v4h-4M6 16H2v-4" /></svg>
          </button>
          <button type="button" aria-label="Undo" title="Undo (Ctrl+Z)" disabled={!undoable} onClick={undo}>
            <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M6.5 3L3 6.5 6.5 10M3 6.500h7a4.25 4.25 0 0 1 0 8.500H6.5" /></svg>
          </button>
          <button
            type="button"
            aria-label="Go the other way round"
            title="Go the other way round"
            disabled={points.length < 2}
            onClick={turnRound}
          >
            <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M5 2.500v13M2 5.500l3-3 3 3M13 15.500v-13M10 12.500l3 3 3-3" /></svg>
          </button>
          <button
            type="button"
            aria-label={previewing ? 'Stop the preview' : 'Preview the route'}
            title={previewing ? 'Stop the preview' : 'Preview the route'}
            disabled={points.length < 2}
            onClick={() => setShare(s => (s === null ? 0 : null))}
          >
            <svg viewBox="0 0 18 18" aria-hidden="true">
              <path className="solid" d={previewing ? 'M5 5h8v8H5z' : 'M6 3.5l8 5.5-8 5.5z'} />
            </svg>
          </button>
        </div>
        <div className="rp-foot">
          <span><kbd>Click</kbd> Add a point, on the line to add one between</span>
          <span><kbd>Drag</kbd> Move the map or a point</span>
          <span><kbd>Scroll</kbd> Zoom</span>
          <small>Map: gtadb.org, CC BY 4.0</small>
        </div>
      </div>

      {picking && (
        <CatalogPickerModal
          title="Choose a vehicle"
          noun="vehicle"
          rows={vehicleRows}
          onClose={() => setPicking(false)}
          onUseForScene={v => {
            const row = vehicles?.find(r => r.name === v);
            change({ vehicle: { name: v, label: row?.display ?? v } });
            setPicking(false);
          }}
        />
      )}
    </div>
  );
}
