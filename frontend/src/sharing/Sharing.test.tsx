// @vitest-environment jsdom
/** Scenes that arrive as files and leave as one, above whichever tab is open. */
import { act, fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { SharedScene } from '../lib/api';
import { StoreProvider, useStore } from '../state';
import { makeAppState } from '../test-fixtures';
import { Toasts } from '../components/Toasts';
import { useSharing } from './context';
import { SharingProvider } from './Sharing';

const { apiMock, listenMock } = vi.hoisted(() => ({
  apiMock: {
    getState: vi.fn(),
    takeOpenedScenes: vi.fn(),
    lookAtScene: vi.fn(),
    sceneDetails: vi.fn(),
    addScene: vi.fn(),
    tryScene: vi.fn(),
    copySceneFile: vi.fn(),
    exportSceneDialog: vi.fn(),
    flyScene: vi.fn(),
    stopPreview: vi.fn(),
  },
  listenMock: vi.fn(),
}));
vi.mock('../lib/api', () => ({ api: apiMock }));
vi.mock('@tauri-apps/api/event', () => ({ listen: listenMock }));

const drive = (overrides?: Partial<SharedScene>): SharedScene => ({
  name: 'Coast drive',
  added_as: 'Coast drive',
  already: false,
  kind: 'Drive',
  path: [
    { x: -661, y: 348 },
    { x: 1607, y: 352 },
  ],
  from_map: true,
  smooth: false,
  duration_s: 265,
  vehicle: 'Sultan',
  style: 'Fast',
  weather: 'am_rain',
  has_settings: true,
  needs_heights: false,
  vehicle_needs_kerosene: false,
  requires_mods: [],
  layer: null,
  can_try: true,
  bytes: 14_200,
  ...overrides,
});

const events = new Map<string, (e: { payload: unknown }) => void>();
const flush = () => act(async () => void (await new Promise(done => setTimeout(done, 0))));
const button = (name: string | RegExp) => screen.getByRole('button', { name });

function Probe() {
  const { tab, setTab } = useStore();
  const { share } = useSharing();
  return (
    <>
      <output>{tab}</output>
      <button onClick={() => share('Coast drive')}>share</button>
      <button onClick={() => setTab('history')}>leave</button>
    </>
  );
}

async function show(files: { file: string; text: string }[] = []) {
  apiMock.takeOpenedScenes.mockResolvedValueOnce(files);
  render(
    <StoreProvider>
      <SharingProvider>
        <Probe />
        <Toasts />
      </SharingProvider>
    </StoreProvider>,
  );
  await flush();
}

beforeEach(() => {
  for (const fn of Object.values(apiMock)) fn.mockReset();
  const state = makeAppState();
  apiMock.getState.mockResolvedValue({ ...state, attached: true });
  apiMock.takeOpenedScenes.mockResolvedValue([]);
  for (const fn of ['addScene', 'tryScene', 'flyScene', 'exportSceneDialog'] as const) apiMock[fn].mockResolvedValue({ ...state, attached: true });
  apiMock.copySceneFile.mockResolvedValue(undefined);
  apiMock.lookAtScene.mockImplementation((text: string) =>
    text === 'broken' ? Promise.reject(new Error("This isn't a VIceBench scene, or it's damaged.")) : Promise.resolve(drive({ name: text, added_as: text })),
  );
  apiMock.sceneDetails.mockResolvedValue(drive());
  events.clear();
  listenMock.mockImplementation((name: string, on: (e: { payload: unknown }) => void) => {
    events.set(name, on);
    return Promise.resolve(() => undefined);
  });
});

describe('a scene that arrives', () => {
  it('is shown first, and added when asked', async () => {
    await show([{ file: 'a.vicescene', text: 'Coast drive' }]);
    expect(screen.getByRole('heading', { name: 'Coast drive' })).toBeInTheDocument();
    for (const word of ['Sultan', 'Fast, around traffic', 'Rain', /km$/, /about 4 minutes/, /Runs use the sender/])
      expect(screen.getByText(word)).toBeInTheDocument();
    expect(apiMock.addScene).not.toHaveBeenCalled();
    fireEvent.click(button('Add scene'));
    await flush();
    expect(apiMock.addScene).toHaveBeenCalledWith('Coast drive');
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(screen.getByText('scenes')).toBeInTheDocument();
  });

  it('can be opened from Windows while the app runs, tried, and turned down', async () => {
    await show();
    expect(screen.queryByRole('dialog')).toBeNull();
    apiMock.takeOpenedScenes.mockResolvedValueOnce([{ file: 'b.vicescene', text: 'Port walk' }]);
    act(() => events.get('scenes-opened')?.({ payload: null }));
    await flush();
    fireEvent.click(button('Try it now'));
    await flush();
    expect(apiMock.tryScene).toHaveBeenCalledWith('Port walk');
    fireEvent.click(button('Not now'));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(apiMock.addScene).not.toHaveBeenCalled();
  });

  it('several come one after the other, or all at once, and a broken one says so', async () => {
    await show(['broken', 'One', 'Two', 'Three'].map(text => ({ file: `${text}.vicescene`, text })));
    await flush();
    expect(screen.getByText(/“broken.vicescene”: This isn't a VIceBench scene/)).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'One' })).toBeInTheDocument();
    fireEvent.click(button('Skip'));
    await flush();
    expect(screen.getByRole('heading', { name: 'Two' })).toBeInTheDocument();
    fireEvent.click(button('Add all 2'));
    await flush();
    expect(apiMock.addScene.mock.calls).toEqual([['Two'], ['Three']]);
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('says what it will be called, and when it is here already', async () => {
    apiMock.lookAtScene.mockResolvedValue(drive({ added_as: 'Coast drive 2' }));
    await show([{ file: 'a.vicescene', text: 'x' }]);
    expect(screen.getByText(/so it’s added as “Coast drive 2”/)).toBeInTheDocument();
    fireEvent.click(button('Not now'));
    apiMock.lookAtScene.mockResolvedValue(drive({ already: true }));
    apiMock.takeOpenedScenes.mockResolvedValueOnce([{ file: 'a.vicescene', text: 'y' }]);
    act(() => events.get('scenes-opened')?.({ payload: null }));
    await flush();
    expect(screen.getByText('You already have this scene.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Add scene' })).toBeNull();
  });

  it('steps aside for installing what it needs, and comes back', async () => {
    apiMock.lookAtScene.mockResolvedValue(drive({ requires_mods: ['Kerosene', 'NVE'] }));
    await show([{ file: 'a.vicescene', text: 'x' }]);
    expect(screen.getByText('NVE')).toBeInTheDocument();
    fireEvent.click(button('Install Kerosene'));
    await flush();
    expect(screen.getByText('app')).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).toBeNull();
    fireEvent.click(button('leave'));
    await flush();
    expect(screen.getByRole('dialog')).toBeInTheDocument();
  });
});

describe('files dropped on the window', () => {
  const file = (name: string) => Object.assign(new File([], name), { text: () => Promise.resolve(name.replace(/\..*/, '')) });
  const carrying = (...files: File[]) => ({
    dataTransfer: { types: ['Files'], files, items: files.map(() => ({ kind: 'file' })), dropEffect: 'none' },
  });

  it('says so while they hang over it, then shows the scenes among them', async () => {
    await show();
    const files = carrying(file('One.vicescene'), file('Two.vmacro.json'), file('photo.png'));
    fireEvent.dragOver(document.body, files);
    expect(screen.getByText('Drop them to have a look')).toBeInTheDocument();
    expect(screen.getByText('3 files')).toBeInTheDocument();
    fireEvent.drop(document.body, files);
    await flush();
    expect(screen.queryByText('Drop them to have a look')).toBeNull();
    expect(screen.getByText('“photo.png” isn’t a scene file.')).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'One' })).toBeInTheDocument();
    expect(button('Add all 2')).toBeInTheDocument();
  });

  it('leaves other drags alone', async () => {
    await show();
    const notStopped = fireEvent.dragOver(document.body, { dataTransfer: { types: ['text/plain'], items: [], files: [] } });
    expect(notStopped).toBe(true);
    expect(screen.queryByText(/to have a look/)).toBeNull();
  });
});

describe('a scene to share', () => {
  it('is copied as a file, or saved as one', async () => {
    await show();
    fireEvent.click(button('share'));
    await flush();
    expect(screen.getByText(/km, Sultan, rain\. A 14 KB file\./)).toBeInTheDocument();
    fireEvent.click(button('Copy the file'));
    await flush();
    expect(apiMock.copySceneFile).toHaveBeenCalledWith('Coast drive');
    expect(button('Copied, now paste it')).toBeInTheDocument();
    fireEvent.click(button('Save it somewhere…'));
    await flush();
    expect(apiMock.exportSceneDialog).toHaveBeenCalledWith('Coast drive');
  });

  it('is offered right after a planned route is saved', async () => {
    await show();
    act(() => events.get('telemetry')?.({ payload: { ...makeAppState(), latest: null, new_samples: [], new_hitches: [], finished_run_id: null, toast: { text: '"Coast "2" drive" is saved.', kind: 'Info' } } }));
    fireEvent.click(button(/^Share it/));
    await flush();
    expect(apiMock.sceneDetails).toHaveBeenCalledWith('Coast "2" drive');
  });

  it('asks to fly a new flight once first', async () => {
    apiMock.sceneDetails.mockResolvedValue(drive({ kind: 'Flight', needs_heights: true }));
    await show();
    fireEvent.click(button('share'));
    await flush();
    fireEvent.click(button('Fly it once'));
    await flush();
    expect(apiMock.flyScene).toHaveBeenCalledWith('Coast drive');
  });
});
