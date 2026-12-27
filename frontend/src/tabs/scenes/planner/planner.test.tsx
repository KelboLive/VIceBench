// @vitest-environment jsdom
/** The planner's own behaviour: clicks become points, and points become the
 * plan that's sent. The geometry is tested in geo.test.ts. */
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';

import type { ScenePlan } from '../../../lib/api';
import { Planner } from './planner';
import { nameFor, type Place } from './places';

// jsdom has no pointer to capture.
HTMLElement.prototype.setPointerCapture = () => {};

const PLACES: Place[] = [
  { name: 'Pier', region: 'Vice City', x: 100, y: 100 },
  { name: 'Lodge', region: 'Kelly County', x: 900, y: 900 },
];

type Save = (plan: ScenePlan) => Promise<boolean>;

function open(over: { attached?: boolean; trying?: boolean } = {}) {
  const props = {
    busy: false,
    attached: true,
    hasVicehook: true,
    sceneNames: [] as string[],
    locations: [],
    vehicles: [],
    onNeedVehicles: vi.fn(),
    onSave: vi.fn<Save>().mockResolvedValue(true),
    onTry: vi.fn<(plan: ScenePlan) => void>(),
    trying: false,
    onStop: vi.fn(),
    onClose: vi.fn(),
    ...over,
  };
  render(<Planner {...props} />);
  return props;
}

/** The window is 900 x 700 here, with nothing laid out. */
function click(x: number, y: number) {
  const map = screen.getByRole('application');
  fireEvent.pointerDown(map, { button: 0, clientX: x, clientY: y });
  fireEvent.pointerUp(map, { button: 0, clientX: x, clientY: y });
}

async function save(label = 'Save as a scene') {
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: label }));
    await Promise.resolve();
  });
}

describe('Planner', () => {
  // The draft outlives the screen on purpose: start each test without one.
  beforeEach(async () => {
    const { unmount } = render(
      <Planner
        busy={false}
        attached
        hasVicehook
        sceneNames={[]}
        locations={[]}
        vehicles={[]}
        onNeedVehicles={() => {}}
        onSave={() => Promise.resolve(true)}
        onTry={() => {}}
        trying={false}
        onStop={() => {}}
        onClose={() => {}}
      />,
    );
    for (;;) {
      const remove = screen.queryAllByRole('button', { name: /^Remove point/ })[0];
      if (remove === undefined) break;
      fireEvent.click(remove);
    }
    fireEvent.click(screen.getByRole('button', { name: 'Walk' }));
    unmount();
  });

  it('turns clicks into a walk', async () => {
    const props = open();
    click(300, 300);
    click(500, 400);
    expect(screen.getAllByRole('button', { name: /^Remove point/ })).toHaveLength(2);
    await save();
    const [plan] = props.onSave.mock.calls[0];
    expect(plan).toMatchObject({ kind: 'Walk', speed: 1.5, vehicle: null, weather: '', name: 'Map walk' });
    expect(plan.path).toHaveLength(2);
    // Right and down on the screen is east and south in the game.
    expect(plan.path[1].x).toBeGreaterThan(plan.path[0].x);
    expect(plan.path[1].y).toBeLessThan(plan.path[0].y);
  });

  it('says what is missing rather than saving half a route', async () => {
    const props = open();
    click(300, 300);
    await save();
    expect(props.onSave).not.toHaveBeenCalled();
    expect(screen.getByRole('status').textContent).toContain('second point');
  });

  it('puts a point clicked on the line in between, and undoes it', async () => {
    const props = open();
    click(300, 300);
    click(500, 300);
    click(400, 304);
    await save();
    const xs = props.onSave.mock.calls[0][0].path.map(p => p.x);
    expect(xs).toHaveLength(3);
    expect([...xs].sort((a, b) => a - b)).toEqual(xs);
    cleanup();

    open();
    click(300, 300);
    click(500, 300);
    fireEvent.click(screen.getByRole('button', { name: 'Undo' }));
    expect(screen.getAllByRole('button', { name: /^Remove point/ })).toHaveLength(1);
  });

  it('lets the camera watch a spot', async () => {
    const props = open();
    click(300, 300);
    click(500, 300);
    fireEvent.click(screen.getByRole('button', { name: 'Fly the camera' }));
    fireEvent.click(screen.getByRole('button', { name: /^Camera looks/ }));
    fireEvent.click(screen.getByText('At a spot you pick'));
    const eye = document.querySelector('.rp-pin.eye')!;
    const map = screen.getByRole('application');
    fireEvent.pointerDown(eye, { button: 0, clientX: 400, clientY: 300 });
    fireEvent.pointerMove(map, { clientX: 400, clientY: 500 });
    fireEvent.pointerUp(map, { button: 0, clientX: 400, clientY: 500 });
    await save();
    const [plan] = props.onSave.mock.calls[0];
    expect(plan.look).toBe('Spot');
    // Below the route on the screen: south of it in the game.
    expect(plan.spot!.y).toBeLessThan(plan.path[0].y - 100);
    expect(plan.lean).toBe(false);
    // Moving it isn't moving a point.
    expect(plan.path[0].y).toBeCloseTo(plan.path[plan.path.length - 1].y);
  });

  it('stops what’s being tried', () => {
    const props = open({ trying: true });
    fireEvent.click(screen.getByRole('button', { name: 'Stop' }));
    expect(props.onStop).toHaveBeenCalled();
  });

  it('works from the keyboard', () => {
    open();
    const map = screen.getByRole('application');
    fireEvent.keyDown(map, { key: 'Enter' });
    fireEvent.keyDown(map, { key: 'ArrowRight' });
    fireEvent.keyDown(map, { key: 'Enter' });
    expect(screen.getAllByRole('button', { name: /^Remove point/ })).toHaveLength(2);
    fireEvent.keyDown(map, { key: 'Backspace' });
    expect(screen.getAllByRole('button', { name: /^Remove point/ })).toHaveLength(1);
  });

  it('sends the camera’s height and tilt with a flight', async () => {
    const props = open();
    click(300, 300);
    click(500, 400);
    fireEvent.click(screen.getByRole('button', { name: 'Fly the camera' }));
    fireEvent.click(screen.getByRole('button', { name: 'Try it now' }));
    const [plan] = props.onTry.mock.calls[0];
    expect(plan).toMatchObject({ kind: 'Fly', height: 40, tilt: -15, look: 'Ahead', spot: null, end_height: null });
    expect(plan.path.length).toBeGreaterThan(2);
    // Trying keeps nothing, and the route stays for the next change.
    expect(props.onSave).not.toHaveBeenCalled();
    expect(screen.getAllByRole('button', { name: /^Remove point/ })).toHaveLength(2);
  });

  it('keeps the route for the next visit until it’s saved', async () => {
    open();
    click(300, 300);
    click(500, 400);
    cleanup();
    open();
    expect(screen.getAllByRole('button', { name: /^Remove point/ })).toHaveLength(2);
    await save();
    cleanup();
    open();
    expect(screen.queryAllByRole('button', { name: /^Remove point/ })).toHaveLength(0);
  });

  it('needs the game for trying it', () => {
    open({ attached: false });
    expect((screen.getByRole('button', { name: 'Try it now' }) as HTMLButtonElement).disabled).toBe(true);
    // And says so, without having to point at it.
    expect(screen.getByText(/^Start the game to try it/)).toBeTruthy();
  });

  it('says nothing about the game while it runs', () => {
    open();
    expect(screen.queryByText(/^Start the game to try it/)).toBeNull();
  });
});

describe('names', () => {
  it('says where from and to, and never repeats one', () => {
    const route = [PLACES[0], PLACES[1]];
    expect(nameFor('Drive', route, PLACES, [])).toBe('Vice City to Kelly County drive');
    expect(nameFor('Fly', [PLACES[0]], PLACES, ['vice city flight'])).toBe('Vice City flight 2');
  });
});
