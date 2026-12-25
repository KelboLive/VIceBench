// @vitest-environment jsdom
/**
 * Scenes — the record/save/replay tab. Minimal harness like Dashboard.test.tsx:
 * real store (StoreProvider) with the api module and the telemetry stream
 * stubbed. Focused on the saved-scene list: the layer pill (which layer Start
 * pins to), the creator-settings pill, and the setup jump for a scene whose
 * layer isn't set up.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, within } from '@testing-library/react';

import type { AppState, SceneRow } from '../lib/api';
import { StoreProvider, useStore } from '../state';
import { makeAppState } from '../test-fixtures';
import { Scenes, resolveRenamedScene } from './Scenes';

const { apiMock, listenMock } = vi.hoisted(() => ({
  apiMock: {
    getState: vi.fn(),
    keroseneStatus: vi.fn(),
    saveScene: vi.fn(),
    captureSceneState: vi.fn(),
    renameScene: vi.fn(),
    resolveVehicleName: vi.fn(),
    resolveWeaponName: vi.fn(),
    listVehicleCatalog: vi.fn(),
    listWeaponCatalog: vi.fn(),
    giveWeaponByName: vi.fn(),
    spawnVehicleByName: vi.fn(),
    updateSceneState: vi.fn(),
    driveScene: vi.fn(),
    addCamWaypoint: vi.fn(),
    removeCamWaypoint: vi.fn(),
    removeCamWaypoints: vi.fn(),
    moveCamWaypointUp: vi.fn(),
    moveCamWaypointDown: vi.fn(),
    reorderCamWaypoints: vi.fn(),
    setCamWaypointLabel: vi.fn(),
    jumpCamWaypointTo: vi.fn(),
    setCamWaypointLeg: vi.fn(),
    selectScene: vi.fn(),
    requestStartBenchmark: vi.fn(),
    exportSceneDialog: vi.fn(),
    deleteScene: vi.fn(),
  },
  listenMock: vi.fn(),
}));

vi.mock('../lib/api', () => ({ api: apiMock }));
vi.mock('@tauri-apps/api/event', () => ({ listen: listenMock }));

function makeScene(overrides?: Partial<SceneRow>): SceneRow {
  return {
    name: 'Downtown Cruise',
    category: 'Driving',
    requires_mods: [],
    starting_checkpoint: '',
    duration_s: 30,
    event_count: 12,
    recorded_at: null,
    content_hash: 'deadbeef',
    scene_state: null,
    creator_settings: null,
    layer: null,
    reference: false,
    waypoint_count: 0,
    waypoints: [],
    cam_waypoint_count: 0,
    on_foot: false,
    needs_heights: false,
    vehicle_needs_kerosene: false,
    ...overrides,
  };
}

/** Flush pending promise chains (bootstrap) under act. */
async function flush() {
  await act(async () => {
    await Promise.resolve();
  });
}

/** The "Browse…" button next to the given field's label ("Vehicle name" or
 *  "Weapon name") — both buttons share the same accessible name, so this
 *  scopes to the field's own row instead of relying on a disambiguating
 *  title (now a Tooltip, not an HTML attribute). */
function browseButtonFor(fieldLabel: string): HTMLElement {
  const row = screen.getByText(fieldLabel).closest('.row') as HTMLElement;
  return within(row).getByRole('button', { name: /Browse/ });
}

/** Renders the store's current tab so the setup-jump wiring is observable. */
function TabProbe() {
  const { tab, focus } = useStore();
  return (
    <div>
      <div data-testid="tab">{tab}</div>
      <div data-testid="focus">
        {focus === null ? '' : `${focus.card}|${focus.row ?? ''}|${focus.nonce}`}
      </div>
    </div>
  );
}

/** Renders the store's toast queue so command-error toasts are assertable. */
function ToastProbe() {
  const { toasts } = useStore();
  return (
    <div>
      {toasts.map((t) => (
        <div key={t.id} data-testid="toast">
          {t.text}
        </div>
      ))}
    </div>
  );
}

/**
 * A button that shoves a fresh `AppState` into the store, standing in for
 * whatever external refresh (a pending-scene poll, a save/import elsewhere)
 * can reorder or mutate `state.scenes` while an inline rename is mid-edit.
 */
function ApplyStateProbe({ next }: { next: AppState }) {
  const { applyState } = useStore();
  return (
    <button type="button" onClick={() => applyState(next)}>
      apply-external-state
    </button>
  );
}

/** Picks an action from a scene's "…" menu. */
function pick(scene: string, action: string) {
  fireEvent.click(screen.getByRole('button', { name: `More for ${scene}` }));
  fireEvent.click(screen.getByRole('menuitem', { name: action }));
}

async function renderScenes(overrides?: Partial<AppState>) {
  apiMock.getState.mockResolvedValue(makeAppState(overrides));
  const result = render(
    <StoreProvider>
      <Scenes />
      <TabProbe />
      <ToastProbe />
    </StoreProvider>,
  );
  await flush();
  return result;
}

beforeEach(() => {
  apiMock.getState.mockReset();
  apiMock.keroseneStatus.mockReset();
  apiMock.keroseneStatus.mockResolvedValue({ installed: false, asi_path: null, mods_dir: null });
  apiMock.saveScene.mockReset();
  apiMock.captureSceneState.mockReset();
  apiMock.renameScene.mockReset();
  apiMock.resolveVehicleName.mockReset();
  apiMock.resolveWeaponName.mockReset();
  apiMock.listVehicleCatalog.mockReset();
  apiMock.listWeaponCatalog.mockReset();
  apiMock.giveWeaponByName.mockReset();
  apiMock.spawnVehicleByName.mockReset();
  apiMock.updateSceneState.mockReset();
  apiMock.driveScene.mockReset();
  apiMock.addCamWaypoint.mockReset();
  apiMock.removeCamWaypoint.mockReset();
  apiMock.removeCamWaypoints.mockReset();
  apiMock.moveCamWaypointUp.mockReset();
  apiMock.moveCamWaypointDown.mockReset();
  apiMock.reorderCamWaypoints.mockReset();
  apiMock.setCamWaypointLabel.mockReset();
  apiMock.jumpCamWaypointTo.mockReset();
  apiMock.setCamWaypointLeg.mockReset();
  apiMock.selectScene.mockReset();
  apiMock.exportSceneDialog.mockReset();
  apiMock.deleteScene.mockReset();
  apiMock.saveScene.mockResolvedValue(makeAppState());
  apiMock.captureSceneState.mockResolvedValue(makeAppState());
  apiMock.renameScene.mockResolvedValue(makeAppState());
  apiMock.resolveVehicleName.mockResolvedValue('10887769197653048297');
  apiMock.resolveWeaponName.mockResolvedValue('1668290678');
  apiMock.listVehicleCatalog.mockResolvedValue([
    { name: 'tempesta', display: 'Tempesta', category: 'Super', resolvable: true },
    { name: 'emerus', display: 'Emerus', category: 'Super', resolvable: false },
  ]);
  apiMock.listWeaponCatalog.mockResolvedValue([
    { name: 'Duke 1922', category: 'Pistols', maker: 'Duke', class: 'Heavy Pistol', caliber: '.45 Cal', resolvable: true },
    { name: 'The Silver 1922', category: 'Unique variants', maker: null, class: null, caliber: null, resolvable: false },
  ]);
  apiMock.giveWeaponByName.mockResolvedValue(makeAppState());
  apiMock.spawnVehicleByName.mockResolvedValue(makeAppState());
  apiMock.updateSceneState.mockResolvedValue(makeAppState());
  apiMock.driveScene.mockResolvedValue(makeAppState());
  apiMock.addCamWaypoint.mockResolvedValue(makeAppState());
  apiMock.removeCamWaypoint.mockResolvedValue(makeAppState());
  apiMock.removeCamWaypoints.mockResolvedValue(makeAppState());
  apiMock.moveCamWaypointUp.mockResolvedValue(makeAppState());
  apiMock.moveCamWaypointDown.mockResolvedValue(makeAppState());
  apiMock.reorderCamWaypoints.mockResolvedValue(makeAppState());
  apiMock.setCamWaypointLabel.mockResolvedValue(makeAppState());
  apiMock.jumpCamWaypointTo.mockResolvedValue(makeAppState());
  apiMock.setCamWaypointLeg.mockResolvedValue(makeAppState());
  apiMock.selectScene.mockResolvedValue(makeAppState());
  apiMock.exportSceneDialog.mockResolvedValue(makeAppState());
  apiMock.deleteScene.mockResolvedValue(makeAppState());
  listenMock.mockReset();
  listenMock.mockResolvedValue(() => {});
});

const vodkaCapture = {
  runner: 'vodka' as const,
  values: { display_mode: '1' },
  registry: { kind: 'vendored' as const, source_url: null, fetched_at: null },
  captured_at: '2026-12-10T18:25:00+01:00',
};

const vodkaOption = { id: 'vodka' as const, display_name: 'VODKA', blurb: '' };
const cityOption = { id: 'larpcity' as const, display_name: 'LARPCity', blurb: '' };

describe('Scenes layer pill', () => {
  it('names the layer only when it is another one than the one in effect', async () => {
    const root = { config: { ...makeAppState().config, layer_roots: { vodka: 'C:\\VODKA' } } };
    const { unmount } = await renderScenes({
      scenes: [makeScene({ layer: 'vodka' })],
      runner: { pick: null, auto: 'larpcity', options: [vodkaOption, cityOption] },
      ...root,
    });
    expect(screen.getByText(/Runs on VODKA/)).toBeInTheDocument();
    unmount();
    await renderScenes({
      scenes: [makeScene({ layer: 'vodka' })],
      runner: { pick: null, auto: 'vodka', options: [vodkaOption] },
    });
    expect(screen.queryByText(/Runs on/)).toBeNull();
  });

  it('is absent when the scene carries no layer', async () => {
    await renderScenes({ scenes: [makeScene()] });
    expect(screen.queryByText(/Runs on/)).toBeNull();
  });

  it('names the creator-settings pill when the scene carries a picture', async () => {
    await renderScenes({
      scenes: [makeScene({ layer: 'vodka', creator_settings: vodkaCapture })],
      runner: { pick: null, auto: 'vodka', options: [vodkaOption] },
    });
    expect(screen.getByText('Uses its maker’s settings')).toBeInTheDocument();
  });

  it('is absent when the scene carries no creator-settings picture', async () => {
    // A scene recorded before the field existed (or with capture failed)
    // shows no pill — `scene.creator_settings !== null` is the sole gate.
    await renderScenes({
      scenes: [makeScene({ layer: 'vodka', creator_settings: null })],
      runner: { pick: null, auto: 'vodka', options: [vodkaOption] },
    });
    expect(screen.queryByText('Uses its maker’s settings')).toBeNull();
  });
});

describe('Scenes page', () => {
  it('shows the list, with the ways to make a scene behind New scene', async () => {
    const { unmount } = await renderScenes({ scenes: [makeScene()] });
    expect(screen.queryByText('Plan a route on the map')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'New scene' }));
    expect(screen.getByText('Plan a route on the map')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(screen.queryByText('Plan a route on the map')).toBeNull();
    unmount();
    // With nothing to list, they're the page.
    await renderScenes({ scenes: [] });
    expect(screen.getByText('Plan a route on the map')).toBeInTheDocument();
  });

  it('cannot start a benchmark while one is running', async () => {
    await renderScenes({
      scenes: [makeScene()],
      suite: { active: true, remaining: 1, total: 2, current_scene: 'Downtown Cruise', suite_kind_label: null },
    });
    expect(screen.getByRole('button', { name: 'Benchmark Downtown Cruise' })).toBeDisabled();
  });
});

describe('Scenes route drive', () => {
  it('only offers to follow a route when there is one', async () => {
    await renderScenes({ scenes: [makeScene({ waypoint_count: 0 })] });
    fireEvent.click(screen.getByRole('button', { name: 'More for Downtown Cruise' }));
    expect(screen.getAllByRole('menuitem').map(i => i.textContent)).toEqual(['Rename', 'Share as a file…', 'Delete…']);
    fireEvent.keyDown(screen.getByRole('menu'), { key: 'Escape' });
    expect(screen.queryByRole('menu')).toBeNull();
  });

  it('Drive route calls driveScene with the scene name', async () => {
    // The command resolves the scene by its stable name identity (the list may
    // have re-sorted since the snapshot), so the click passes the name, not the
    // index.
    await renderScenes({ scenes: [makeScene({ name: 'Harbor Loop', waypoint_count: 7 })] });
    pick('Harbor Loop', 'Drive the route');
    await flush();
    expect(apiMock.driveScene).toHaveBeenCalledTimes(1);
    expect(apiMock.driveScene).toHaveBeenCalledWith('Harbor Loop');
  });
});

describe('Scenes vehicle dependency flag', () => {
  it('flags a scene whose vehicle needs Kerosene but none is configured', async () => {
    // The backend sets `vehicle_needs_kerosene` when the scene carries a vehicle
    // and no addon folder is configured — the row warns before a run.
    await renderScenes({ scenes: [makeScene({ vehicle_needs_kerosene: true })] });
    expect(screen.getByRole('button', { name: 'Vehicle needs Kerosene · Install' })).toBeInTheDocument();
  });

  it('makes a missing Kerosene a way to install it, once, and says nothing alarming when it is there', async () => {
    const scenes = [makeScene({ requires_mods: ['Kerosene', 'Some mod'], vehicle_needs_kerosene: true })];
    const { unmount } = await renderScenes({ scenes });
    expect(screen.queryByText(/Vehicle needs/)).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Requires Kerosene · Install' }));
    expect(screen.getByTestId('focus').textContent).toBe('plugins|plugin-kerosene|1');
    // Not one of ours to install.
    expect(screen.getByText(/Uses Some mod/)).toBeInTheDocument();
    unmount();
    apiMock.keroseneStatus.mockResolvedValue({ installed: true, asi_path: null, mods_dir: null });
    await renderScenes({ scenes: [makeScene({ requires_mods: ['Kerosene'] })] });
    expect(screen.queryByRole('button', { name: /Requires Kerosene/ })).toBeNull();
  });

  it('does not flag a scene whose vehicle dependency is satisfied', async () => {
    // No vehicle, or the addon folder configured — the flag stays absent (the
    // default `vehicle_needs_kerosene: false`).
    await renderScenes({ scenes: [makeScene({ vehicle_needs_kerosene: false })] });
    expect(screen.queryByText(/Vehicle needs Kerosene/)).toBeNull();
  });
});

describe('Scenes setup affordance', () => {
  it('offers a jump to App settings when the scene layer is not set up', async () => {
    await renderScenes({
      scenes: [makeScene({ layer: 'larpcity' })],
      runner: { pick: null, auto: 'vodka', options: [vodkaOption, cityOption] },
      // Default config: every layer root is null, so LARPCity isn't set up.
    });
    expect(screen.getByRole('button', { name: 'Set up LARPCity' })).toBeInTheDocument();
  });

  it('jumps to the App tab when the setup button is clicked', async () => {
    await renderScenes({
      scenes: [makeScene({ layer: 'larpcity' })],
      runner: { pick: null, auto: 'vodka', options: [vodkaOption, cityOption] },
    });
    expect(screen.getByTestId('tab')).toHaveTextContent('dashboard');
    fireEvent.click(screen.getByRole('button', { name: 'Set up LARPCity' }));
    expect(screen.getByTestId('tab')).toHaveTextContent('app');
    // The jump is layer-aware: it targets the scene's own layer row, not a
    // fixed one (LARPCity → the 'larp' row).
    expect(screen.getByTestId('focus').textContent).toBe('paths|larp|1');
  });

  it('is absent when the scene layer is the one in effect', async () => {
    await renderScenes({
      scenes: [makeScene({ layer: 'vodka' })],
      runner: { pick: null, auto: 'vodka', options: [vodkaOption] },
    });
    expect(screen.queryByRole('button', { name: /Set up/ })).toBeNull();
  });

  it('is absent when the scene layer folder is set up', async () => {
    await renderScenes({
      scenes: [makeScene({ layer: 'larpcity' })],
      runner: { pick: null, auto: 'vodka', options: [vodkaOption, cityOption] },
      config: { ...makeAppState().config, layer_roots: { larpcity: 'C:\\LARPCity' } },
    });
    expect(screen.queryByRole('button', { name: /Set up/ })).toBeNull();
    expect(screen.getByText(/Runs on LARPCity/)).toBeInTheDocument();
  });
});

const pendingScene = {
  duration_s: 30,
  event_count: 12,
  category: '',
  requires_mods: [],
  starting_checkpoint: '',
  scene_state: null,
  waypoint_count: 0,
  waypoints: [],
  cam_waypoint_count: 0,
  last_cam_waypoint_leg_ms: null,
  cam_waypoints: [],
};

describe('Scenes pending editor surfacing', () => {
  it('shows the starting checkpoint outside the collapsed Advanced group', async () => {
    await renderScenes({ pending: pendingScene });
    // The Advanced group starts collapsed — a visible checkpoint input proves
    // it lives outside the disclosure now.
    expect(screen.getByRole('button', { name: 'Advanced setup' })).toHaveAttribute(
      'aria-expanded',
      'false',
    );
    expect(screen.getByPlaceholderText('e.g. Kerosene bookmark: Highway Loop Start')).toBeInTheDocument();
  });

  it('prompts visibly (with deep-links) when a capture plugin dir is unset', async () => {
    // Default config: both plugin dirs are null, so both prompts render.
    await renderScenes({ pending: pendingScene });
    expect(
      screen.getByText(/Capture Position, Capture Weapon and Capture Wanted Level need the VIceBench plugin/),
    ).toBeInTheDocument();
    expect(screen.getByText(/Capture Vehicle needs Kerosene/)).toBeInTheDocument();
    // The buttons themselves are disabled — the prompts are the way through.
    expect(screen.getByRole('button', { name: 'Capture Position' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Capture Wanted Level' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Capture Vehicle' })).toBeDisabled();

    const links = screen.getAllByRole('button', { name: 'Install it' });
    expect(links).toHaveLength(2);
    // First prompt → natives row, second → kerosene row; each jump is layer-
    // row aware and bumps the nonce.
    fireEvent.click(links[0]);
    expect(screen.getByTestId('focus').textContent).toBe('plugins|plugin-natives|1');
    fireEvent.click(links[1]);
    expect(screen.getByTestId('focus').textContent).toBe('plugins|plugin-kerosene|2');
  });

  it('keeps the prompts away once both plugin dirs are set', async () => {
    await renderScenes({
      pending: pendingScene,
      config: {
        ...makeAppState().config,
        vicehook_plugin_dir: 'C:/plugins/natives',
        kerosene_addon_dir: 'C:/addons/control',
      },
    });
    expect(screen.queryByText(/need the ViceBenchNatives plugin dir/)).toBeNull();
    expect(screen.queryByText(/needs a Kerosene addon dir/)).toBeNull();
    expect(screen.getByRole('button', { name: 'Capture Position' })).toBeEnabled();
    expect(screen.getByRole('button', { name: 'Capture Wanted Level' })).toBeEnabled();
    expect(screen.getByRole('button', { name: 'Capture Vehicle' })).toBeEnabled();
  });

  it('shows the capture buttons outside the collapsed Advanced group', async () => {
    await renderScenes({ pending: pendingScene });
    // The Advanced group starts collapsed — the capture buttons and the
    // "Starting state" header must live OUTSIDE the disclosure, so the step
    // people miss stays visible without expanding anything.
    const group = screen.getByText('Advanced setup').closest('.group-card');
    expect(group).not.toBeNull();
    expect(group!.contains(screen.getByRole('button', { name: 'Capture Position' }))).toBe(false);
    expect(group!.contains(screen.getByRole('button', { name: 'Capture All' }))).toBe(false);
    expect(screen.getByText('Starting state')).toBeInTheDocument();
  });
});

describe('Scenes pending route label', () => {
  it('labels a waypoint-less pending scene as walkthrough only', async () => {
    // pendingScene has waypoint_count: 0 — nothing was sampled, so there's
    // nothing to drive.
    await renderScenes({ pending: pendingScene });
    expect(screen.getByText('Walkthrough only')).toBeInTheDocument();
    expect(screen.queryByText(/Drivable route/)).toBeNull();
  });

  it('labels a pending scene with waypoints as a drivable route', async () => {
    await renderScenes({ pending: { ...pendingScene, waypoint_count: 3 } });
    expect(screen.getByText(/Drivable route · 3 waypoints/)).toBeInTheDocument();
    expect(screen.queryByText('Walkthrough only')).toBeNull();
  });
});

describe('Scenes bundled save & capture', () => {
  const draft = {
    duration_s: 12.5,
    event_count: 5,
    category: 'Driving',
    requires_mods: ['Kerosene'],
    starting_checkpoint: 'Highway bookmark',
    scene_state: null,
    waypoint_count: 0,
    waypoints: [],
    cam_waypoint_count: 0,
    last_cam_waypoint_leg_ms: null,
    cam_waypoints: [],
  };

  it('Save Scene carries the card drafts into one saveScene call', async () => {
    // The bundled save replaces the four old commands: ONE call carries the
    // name plus the category/checkpoint/requires drafts the card is showing
    // (the blur-commit setters are gone), so the saved scene holds exactly
    // what the user saw.
    await renderScenes({ pending: draft, recording_name: 'Draft Scene' });
    fireEvent.click(screen.getByRole('button', { name: 'Save Scene' }));
    await flush();
    expect(apiMock.saveScene).toHaveBeenCalledTimes(1);
    expect(apiMock.saveScene).toHaveBeenCalledWith(
      'Draft Scene',
      'Driving',
      'Highway bookmark',
      ['Kerosene'],
      null,
    );
  });

  it('Save Scene trims and filters the comma-separated Requires draft', async () => {
    await renderScenes({ pending: draft, recording_name: 'Draft Scene' });
    // The Requires field lives in the collapsed "Advanced setup" group — open
    // it, then edit the draft with messy comma-separated input.
    fireEvent.click(screen.getByRole('button', { name: 'Advanced setup' }));
    fireEvent.change(screen.getByDisplayValue('Kerosene'), {
      target: { value: ' Kerosene , Vanilla , ' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Save Scene' }));
    await flush();
    expect(apiMock.saveScene).toHaveBeenCalledWith(
      'Draft Scene',
      'Driving',
      'Highway bookmark',
      ['Kerosene', 'Vanilla'],
      null,
    );
  });

  it('Capture All fires one captureSceneState call when both plugin dirs are set', async () => {
    const overrides = {
      pending: draft,
      recording_name: 'Draft Scene',
      config: {
        ...makeAppState().config,
        vicehook_plugin_dir: 'C:/plugins/natives',
        kerosene_addon_dir: 'C:/addons/control',
      },
    };
    // The backend keeps the pending scene after a capture (scene_state filled
    // in), so the card stays mounted — mirror that in the resolved state.
    apiMock.captureSceneState.mockResolvedValue(makeAppState(overrides));
    await renderScenes(overrides);
    fireEvent.click(screen.getByRole('button', { name: 'Capture All' }));
    await flush();
    expect(apiMock.captureSceneState).toHaveBeenCalledTimes(1);
    // The bundle is the fast path, not a replacement — the individual capture
    // buttons stay, and both are enabled now that both dirs are set.
    expect(screen.getByRole('button', { name: 'Capture Position' })).toBeEnabled();
    expect(screen.getByRole('button', { name: 'Capture Vehicle' })).toBeEnabled();
  });

  it('Capture All stays disabled until both plugin dirs are set', async () => {
    // Default config: both dirs null — the bundle needs both plugins, so the
    // button is disabled (the per-part prompts below it are the way through).
    await renderScenes({ pending: draft, recording_name: 'Draft Scene' });
    expect(screen.getByRole('button', { name: 'Capture All' })).toBeDisabled();
  });
});

describe('Scenes name pickers', () => {
  // A pending scene with a captured-but-empty scene state: no vehicle, no
  // weapon. The vehicle picker stamps `vehicle_name` and the weapon picker
  // stamps `weapon_name` onto this state.
  const sceneState = {
    x: 0,
    y: 0,
    z: 0,
    heading: 0,
    location_catalog_id: null,
    weather: '',
    weather_frozen: false,
    clear_wanted_level: false,
    captured_wanted_level: null,
    vehicle_model_key: null,
    vehicle_name: null,
    weapon_hash: null,
    weapon_name: null,
    invincible: false,
  };
  const pending = {
    duration_s: 12.5,
    event_count: 5,
    category: 'Driving',
    requires_mods: [],
    starting_checkpoint: '',
    scene_state: sceneState,
    waypoint_count: 0,
    waypoints: [],
    cam_waypoint_count: 0,
    last_cam_waypoint_leg_ms: null,
    cam_waypoints: [],
  };

  it('resolves a typed vehicle name and stamps vehicle_name without storing the key', async () => {
    // Same validation round-trip as the weapon path below: resolveVehicleName
    // confirms the name, then updateSceneState stamps ONLY the name. The
    // 64-bit key is intentionally not stored — the backend re-resolves the
    // name at apply time, so a name-authored scene carries `vehicle_name`
    // and a null key.
    await renderScenes({ pending, recording_name: 'Draft Scene' });
    const input = screen.getByLabelText('Vehicle name');
    fireEvent.change(input, { target: { value: 'tempesta' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    await flush();
    expect(apiMock.resolveVehicleName).toHaveBeenCalledWith('tempesta');
    expect(apiMock.updateSceneState).toHaveBeenCalledTimes(1);
    expect(apiMock.updateSceneState.mock.calls[0][0]).toMatchObject({
      vehicle_name: 'tempesta',
      vehicle_model_key: null,
    });
  });

  it('surfaces the backend message when the vehicle name fails to resolve', async () => {
    // The catalog verifies only explicit-override keys, so most names land
    // here. The backend's actionable message (unknown names say so; unkeyed
    // names point at Capture Vehicle) must reach the toast as-is — the old
    // generic toast hid what to do instead. Nothing is committed either way.
    apiMock.resolveVehicleName.mockRejectedValue(
      new Error(
        '"emerus" is in the verified catalog, but its model key isn\'t verified — spawn it in Kerosene and Capture Vehicle instead.',
      ),
    );
    await renderScenes({ pending, recording_name: 'Draft Scene' });
    const input = screen.getByLabelText('Vehicle name');
    fireEvent.change(input, { target: { value: 'emerus' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    await flush();
    expect(apiMock.resolveVehicleName).toHaveBeenCalledWith('emerus');
    expect(apiMock.updateSceneState).not.toHaveBeenCalled();
    expect(screen.getByTestId('toast')).toHaveTextContent('Capture Vehicle');
  });

  it('resolves a typed weapon name and stamps weapon_name without storing the hash', async () => {
    // The picker is a validation round-trip: resolveWeaponName confirms the
    // name, then updateSceneState stamps ONLY the name. The returned hash is
    // intentionally not stored — the backend re-resolves the name at apply
    // time, so a name-authored scene carries `weapon_name` and a null hash.
    await renderScenes({ pending, recording_name: 'Draft Scene' });
    const input = screen.getByLabelText('Weapon name');
    fireEvent.change(input, { target: { value: 'Duke 1922' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    await flush();
    expect(apiMock.resolveWeaponName).toHaveBeenCalledWith('Duke 1922');
    expect(apiMock.updateSceneState).toHaveBeenCalledTimes(1);
    expect(apiMock.updateSceneState.mock.calls[0][0]).toMatchObject({
      weapon_name: 'Duke 1922',
      weapon_hash: null,
    });
  });

  it('shows the weapon name in the pending scene state line', async () => {
    // A name-authored scene (weapon_name set, hash null) shows the weapon by
    // name in the meta-fine line — the backend resolves it at apply time.
    await renderScenes({
      pending: { ...pending, scene_state: { ...sceneState, weapon_name: 'Duke 1922' } },
      recording_name: 'Draft Scene',
    });
    expect(screen.getByText(/weapon Duke 1922/)).toBeInTheDocument();
  });

  it('does not stamp when the name fails to resolve', async () => {
    // A rejected resolve (unknown name / unique variant) must not touch the
    // scene state — the backend message is surfaced, nothing is committed.
    apiMock.resolveWeaponName.mockRejectedValue(
      new Error('no weapon named "Foo" in the verified catalog'),
    );
    await renderScenes({ pending, recording_name: 'Draft Scene' });
    const input = screen.getByLabelText('Weapon name');
    fireEvent.change(input, { target: { value: 'Foo' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    await flush();
    expect(apiMock.resolveWeaponName).toHaveBeenCalledWith('Foo');
    expect(apiMock.updateSceneState).not.toHaveBeenCalled();
  });
});

describe('Scenes catalog picker wiring', () => {
  const sceneState = {
    x: 0,
    y: 0,
    z: 0,
    heading: 0,
    location_catalog_id: null,
    weather: '',
    weather_frozen: false,
    clear_wanted_level: false,
    captured_wanted_level: null,
    vehicle_model_key: null,
    vehicle_name: null,
    weapon_hash: null,
    weapon_name: null,
    invincible: false,
  };
  const pending = {
    duration_s: 12.5,
    event_count: 5,
    category: 'Driving',
    requires_mods: [],
    starting_checkpoint: '',
    scene_state: sceneState,
    waypoint_count: 0,
    waypoints: [],
    cam_waypoint_count: 0,
    last_cam_waypoint_leg_ms: null,
    cam_waypoints: [],
  };
  const bothPluginDirsConfigured = {
    ...makeAppState().config,
    vicehook_plugin_dir: 'C:/plugins/natives',
    kerosene_addon_dir: 'C:/addons/control',
  };

  it('fetches the vehicle catalog on first "Browse…" and shows it in a picker', async () => {
    await renderScenes({ pending, recording_name: 'Draft Scene' });
    fireEvent.click(browseButtonFor('Vehicle name'));
    await flush();
    expect(apiMock.listVehicleCatalog).toHaveBeenCalledTimes(1);
    expect(screen.getByText('Choose a vehicle')).toBeInTheDocument();
    expect(screen.getByText('Tempesta')).toBeInTheDocument();
    expect(screen.getByText('Emerus')).toBeInTheDocument();
  });

  it('"Use for this scene" in the vehicle picker resolves and stamps the name, then closes', async () => {
    await renderScenes({ pending, recording_name: 'Draft Scene' });
    fireEvent.click(browseButtonFor('Vehicle name'));
    await flush();
    fireEvent.click(screen.getByText('Use for this scene'));
    await flush();
    expect(apiMock.resolveVehicleName).toHaveBeenCalledWith('tempesta');
    expect(apiMock.updateSceneState.mock.calls[0][0]).toMatchObject({ vehicle_name: 'tempesta' });
    expect(screen.queryByText('Choose a vehicle')).not.toBeInTheDocument();
  });

  it('"Spawn now" calls spawn_vehicle_by_name and does not stamp the scene or close the picker', async () => {
    await renderScenes({ pending, recording_name: 'Draft Scene', config: bothPluginDirsConfigured });
    fireEvent.click(browseButtonFor('Vehicle name'));
    await flush();
    fireEvent.click(screen.getByText('Spawn now'));
    await flush();
    expect(apiMock.spawnVehicleByName).toHaveBeenCalledWith('tempesta');
    expect(apiMock.resolveVehicleName).not.toHaveBeenCalled();
    expect(apiMock.updateSceneState).not.toHaveBeenCalled();
    expect(screen.getByText('Choose a vehicle')).toBeInTheDocument();
  });

  it('disables "Spawn now" until both plugin dirs are configured', async () => {
    // Default config: both dirs null.
    await renderScenes({ pending, recording_name: 'Draft Scene' });
    fireEvent.click(browseButtonFor('Vehicle name'));
    await flush();
    expect(screen.getByText('Spawn now')).toBeDisabled();
  });

  it('a capture-only vehicle row (no verified model key) offers no actions', async () => {
    await renderScenes({ pending, recording_name: 'Draft Scene' });
    fireEvent.click(browseButtonFor('Vehicle name'));
    await flush();
    const emerusRow = screen.getByText('Emerus').closest('[role="option"]') as HTMLElement;
    expect(emerusRow.querySelector('button')).toBeNull();
  });

  it('fetches the weapon catalog on first "Browse…" and "Give now" calls give_weapon_by_name', async () => {
    await renderScenes({ pending, recording_name: 'Draft Scene', config: bothPluginDirsConfigured });
    fireEvent.click(browseButtonFor('Weapon name'));
    await flush();
    expect(apiMock.listWeaponCatalog).toHaveBeenCalledTimes(1);
    expect(screen.getByText('Duke 1922')).toBeInTheDocument();

    fireEvent.click(screen.getByText('Give now'));
    await flush();
    expect(apiMock.giveWeaponByName).toHaveBeenCalledWith('Duke 1922');
    expect(apiMock.updateSceneState).not.toHaveBeenCalled();
  });
});

describe('Scenes inline rename race', () => {
  /** Two distinct scenes, identified by their unique `name`. */
  const sceneA = makeScene({ name: 'Alpha Lap', content_hash: 'hash-a' });
  const sceneB = makeScene({ name: 'Bravo Lap', content_hash: 'hash-b' });

  async function renderWithProbe(initial: AppState, after: AppState) {
    apiMock.getState.mockResolvedValue(initial);
    const result = render(
      <StoreProvider>
        <Scenes />
        <ApplyStateProbe next={after} />
      </StoreProvider>,
    );
    await flush();
    return result;
  }

  it('renames the scene being edited, not whatever now sits at its old index', async () => {
    // Start the rename on row 0 (Alpha Lap).
    const initial = makeAppState({ scenes: [sceneA, sceneB] });
    // The array reorders mid-edit — Alpha Lap (still being renamed) moves to
    // index 1; a different scene (Bravo Lap) now sits at index 0.
    const reordered = makeAppState({ scenes: [sceneB, sceneA] });
    await renderWithProbe(initial, reordered);

    pick('Alpha Lap', 'Rename');
    // The reorder lands while the editor is open.
    fireEvent.click(screen.getByRole('button', { name: 'apply-external-state' }));
    await flush();

    const input = screen.getByRole('textbox', { name: 'Scene name' });
    fireEvent.change(input, { target: { value: 'Alpha Lap Renamed' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    await flush();

    // Renamed Alpha Lap (its real identity), never Bravo Lap (what index 0
    // now holds) — the pre-fix bug would have sent 'Bravo Lap' here.
    expect(apiMock.renameScene).toHaveBeenCalledTimes(1);
    expect(apiMock.renameScene).toHaveBeenCalledWith('Alpha Lap', 'Alpha Lap Renamed');
  });

  it('aborts instead of renaming the wrong scene once the target scene is gone', () => {
    // `resolveRenamedScene` is what `commitRename` consults at commit time;
    // unit-tested directly because the editor's row is keyed on the same
    // `name` and unmounts itself the instant the scene is deleted, so there's
    // no way to drive a UI commit against an already-vanished scene.
    expect(resolveRenamedScene([sceneB], 'Alpha Lap')).toBeUndefined();
    expect(resolveRenamedScene([sceneA, sceneB], 'Alpha Lap')).toBe(sceneA);
  });

  it('renames the edited scene when two scenes share a content_hash', async () => {
    // Regression: `content_hash` hashes only the timed events (deliberately
    // excluding the name), so two scenes with identical events share one hash.
    // Keying the rename identity on it made BOTH rows enter rename mode at
    // once and resolved to the first — renaming the wrong scene. `name` is
    // unique per scene, so only the edited row opens and it resolves correctly.
    const twinA = makeScene({ name: 'Twin One', content_hash: 'same-hash' });
    const twinB = makeScene({ name: 'Twin Two', content_hash: 'same-hash' });
    await renderWithProbe(makeAppState({ scenes: [twinA, twinB] }), makeAppState({ scenes: [twinA, twinB] }));

    // Open the rename on the SECOND twin.
    pick('Twin Two', 'Rename');

    // Exactly one editor is open (the pre-fix bug opened two at once).
    expect(screen.getAllByRole('textbox', { name: 'Scene name' })).toHaveLength(1);

    const input = screen.getByRole('textbox', { name: 'Scene name' });
    fireEvent.change(input, { target: { value: 'Twin Two Renamed' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    await flush();

    // Renamed Twin Two (the edited row), never Twin One (what a shared-hash
    // resolve would have picked).
    expect(apiMock.renameScene).toHaveBeenCalledTimes(1);
    expect(apiMock.renameScene).toHaveBeenCalledWith('Twin Two', 'Twin Two Renamed');
  });
});

describe('Scenes fair-comparison fine print', () => {
  it('starts collapsed, with the short version visible in the head', async () => {
    await renderScenes({ scenes: [makeScene()] });
    // jsdom doesn't apply globals.css, so the collapsed body is still in the
    // DOM — aria-expanded is the honest signal for the collapsed state.
    expect(screen.getByRole('button', { name: /Fair comparison/ })).toHaveAttribute(
      'aria-expanded',
      'false',
    );
    // The collapsed head still carries the short version, so the key rules are
    // scannable without opening anything.
    expect(
      screen.getByText(/same scene file · same checkpoint · same sensitivity & FOV/),
    ).toBeInTheDocument();
  });

  it('clicking the head expands it to the full checklist', async () => {
    await renderScenes({ scenes: [makeScene()] });
    const head = screen.getByRole('button', { name: /Fair comparison/ });
    fireEvent.click(head);
    expect(head).toHaveAttribute('aria-expanded', 'true');
    // The checklist content renders (CSS reveals it in the real app; presence,
    // not absence, is the signal under jsdom).
    expect(screen.getByText(/Both started from the same saved location\/checkpoint/)).toBeInTheDocument();
    expect(screen.getByText(/Mouse sensitivity and FOV match/)).toBeInTheDocument();
    expect(screen.getByText(/share the actual .vmacro.json/)).toBeInTheDocument();
  });
});

describe('Scenes freecam waypoint editor', () => {
  const freecamPending = {
    ...pendingScene,
    category: 'Freecam',
    cam_waypoint_count: 3,
    last_cam_waypoint_leg_ms: 3000,
    cam_waypoints: [
      { x: 0, y: 0, z: 0, yaw: 0, leg_ms: null, label: null },
      { x: 10, y: 0, z: 0, yaw: 45, leg_ms: null, label: null },
      { x: 20, y: 0, z: 0, yaw: 90, leg_ms: 3000, label: null },
    ],
  };

  it('lists one row per captured stop, with up/down disabled at the ends', async () => {
    await renderScenes({ pending: freecamPending });
    expect(screen.getByText('Stop 1')).toBeInTheDocument();
    expect(screen.getByText('Stop 2')).toBeInTheDocument();
    expect(screen.getByText('Stop 3')).toBeInTheDocument();

    const upButtons = screen.getAllByRole('button', { name: '↑' });
    const downButtons = screen.getAllByRole('button', { name: '↓' });
    expect(upButtons[0]).toBeDisabled();
    expect(downButtons[0]).not.toBeDisabled();
    expect(upButtons[2]).not.toBeDisabled();
    expect(downButtons[2]).toBeDisabled();
  });

  it('is absent when there are no captured stops yet', async () => {
    await renderScenes({ pending: { ...freecamPending, cam_waypoint_count: 0, cam_waypoints: [] } });
    expect(screen.queryByText('Stop 1')).toBeNull();
  });

  it('moves a stop up or down without a confirmation', async () => {
    // Moving a stop doesn't clear the pending scene, so the mocked resolve
    // has to echo that back — the default makeAppState() has pending: null,
    // which would make the whole freecam card (and its remaining buttons)
    // disappear after the first click.
    apiMock.moveCamWaypointUp.mockResolvedValue(makeAppState({ pending: freecamPending }));
    apiMock.moveCamWaypointDown.mockResolvedValue(makeAppState({ pending: freecamPending }));
    await renderScenes({ pending: freecamPending });
    const upButtons = screen.getAllByRole('button', { name: '↑' });
    fireEvent.click(upButtons[1]);
    await flush();
    expect(apiMock.moveCamWaypointUp).toHaveBeenCalledWith(1);
    expect(screen.queryByRole('dialog')).toBeNull();

    const downButtons = screen.getAllByRole('button', { name: '↓' });
    fireEvent.click(downButtons[0]);
    await flush();
    expect(apiMock.moveCamWaypointDown).toHaveBeenCalledWith(0);
  });

  it('confirms before removing a stop, and only removes on confirm', async () => {
    await renderScenes({ pending: freecamPending });
    const removeButtons = screen.getAllByRole('button', { name: 'Remove' });
    fireEvent.click(removeButtons[1]);
    expect(screen.getByText("Remove camera stop 2? There's no undo for this.")).toBeInTheDocument();
    expect(apiMock.removeCamWaypoint).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(apiMock.removeCamWaypoint).not.toHaveBeenCalled();

    fireEvent.click(removeButtons[1]);
    fireEvent.click(screen.getByRole('dialog').querySelector('button.danger')!);
    await flush();
    expect(apiMock.removeCamWaypoint).toHaveBeenCalledWith(1);
  });

  it('selecting several stops and removing them needs only one confirm dialog', async () => {
    await renderScenes({ pending: freecamPending });
    fireEvent.click(screen.getByLabelText('Select stop 1'));
    fireEvent.click(screen.getByLabelText('Select stop 3'));

    const removeSelected = screen.getByRole('button', { name: /Remove selected \(2\)/ });
    fireEvent.click(removeSelected);
    // One dialog for both, not one per stop.
    expect(screen.getAllByRole('dialog')).toHaveLength(1);
    expect(screen.getByText("Remove 2 camera stops? There's no undo for this.")).toBeInTheDocument();
    expect(apiMock.removeCamWaypoints).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole('dialog').querySelector('button.danger')!);
    await flush();
    expect(apiMock.removeCamWaypoints).toHaveBeenCalledWith([0, 2]);
  });

  it('shows a travel-time field for every leg (every stop after the first), not just the last', async () => {
    await renderScenes({ pending: freecamPending });
    const durationInputs = screen.getAllByLabelText('Travel time to reach this stop, in seconds');
    // Stops 2 and 3 each have their own leg; stop 1 has none of its own.
    expect(durationInputs).toHaveLength(2);
    expect(durationInputs[1]).toHaveValue(3);
  });

  it('is absent with one stop or fewer (the first stop has no leg of its own)', async () => {
    await renderScenes({
      pending: {
        ...freecamPending,
        cam_waypoint_count: 1,
        last_cam_waypoint_leg_ms: null,
        cam_waypoints: [{ x: 0, y: 0, z: 0, yaw: 0, leg_ms: null, label: null }],
      },
    });
    expect(screen.queryByLabelText('Travel time to reach this stop, in seconds')).toBeNull();
  });

  it("commits a leg's duration on blur, clamped to the backend's range", async () => {
    await renderScenes({ pending: freecamPending });
    const inputs = screen.getAllByLabelText('Travel time to reach this stop, in seconds');
    fireEvent.change(inputs[1], { target: { value: '5' } });
    fireEvent.blur(inputs[1]);
    await flush();
    expect(apiMock.setCamWaypointLeg).toHaveBeenCalledWith(2, 5000);
  });

  it('clamps an out-of-range typed duration to the backend-provided bounds', async () => {
    await renderScenes({ pending: freecamPending });
    const inputs = screen.getAllByLabelText('Travel time to reach this stop, in seconds');
    // makeAppState()'s fixture bounds are 500..30_000 ms (0.5s..30s).
    fireEvent.change(inputs[1], { target: { value: '999' } });
    fireEvent.blur(inputs[1]);
    await flush();
    expect(apiMock.setCamWaypointLeg).toHaveBeenCalledWith(2, 30_000);
  });

  it("edits a stop's label on blur, and round-trips an existing one", async () => {
    await renderScenes({
      pending: {
        ...freecamPending,
        cam_waypoints: [
          freecamPending.cam_waypoints[0],
          { ...freecamPending.cam_waypoints[1], label: 'Rooftop' },
          freecamPending.cam_waypoints[2],
        ],
      },
    });
    const labelInputs = screen.getAllByLabelText(/Label for stop/);
    expect(labelInputs[1]).toHaveValue('Rooftop');

    fireEvent.change(labelInputs[0], { target: { value: 'Street level' } });
    fireEvent.blur(labelInputs[0]);
    await flush();
    expect(apiMock.setCamWaypointLabel).toHaveBeenCalledWith(0, 'Street level');
  });

  it('jumps the camera to a stop', async () => {
    await renderScenes({
      pending: freecamPending,
      config: { ...makeAppState().config, vicehook_plugin_dir: 'C:/plugins/natives' },
    });
    const jumpButtons = screen.getAllByRole('button', { name: 'Jump' });
    fireEvent.click(jumpButtons[1]);
    await flush();
    expect(apiMock.jumpCamWaypointTo).toHaveBeenCalledWith(1);
  });

  it('reorders stops via drag-and-drop, alongside the move buttons', async () => {
    apiMock.reorderCamWaypoints.mockResolvedValue(makeAppState({ pending: freecamPending }));
    await renderScenes({ pending: freecamPending });
    // Drag-and-drop is driven from each row's own grip handle, not the row
    // itself — see pending-card.tsx's waypoint-row-grip.
    const grips = screen.getAllByLabelText(/Drag to reorder stop/);
    const dataTransfer = { effectAllowed: '', setData: () => {}, getData: () => '' };
    fireEvent.dragStart(grips[0], { dataTransfer });
    fireEvent.dragOver(grips[2], { dataTransfer });
    fireEvent.drop(grips[2], { dataTransfer });
    await flush();
    expect(apiMock.reorderCamWaypoints).toHaveBeenCalledWith([1, 2, 0]);
  });
});

describe('Scenes — virtualized scenes list', () => {
  it(
    'renders fewer scene rows than a long saved-scenes list, but keeps the true count in the subbar',
    async () => {
      const many = Array.from({ length: 200 }, (_, i) =>
        makeScene({ name: `Scene ${i}`, content_hash: `hash-${i}` }),
      );
      await renderScenes({ scenes: many });

      const rendered = screen.getAllByRole('button', { name: /^Benchmark/ }).length;
      expect(rendered).toBeGreaterThan(0);
      expect(rendered).toBeLessThan(200);
      expect(screen.getByText('200 saved')).toBeInTheDocument();
    },
    // Rendering/measuring 200 row-cards is slower than the usual few-scene
    // fixtures, and slower still under a loaded test-runner — give it real
    // headroom rather than the 5s default (mirrors History's equivalent test).
    20_000,
  );

  it('keeps row interactions (select/export/rename/delete) working once virtualized', async () => {
    const scenes = [
      makeScene({ name: 'Alpha Lap', content_hash: 'hash-a' }),
      makeScene({ name: 'Bravo Lap', content_hash: 'hash-b' }),
    ];
    // Echo the same scene list back on each command's resolve — the default
    // `makeAppState()` has `scenes: []`, which would wipe the list the row
    // interactions below are clicking through.
    apiMock.selectScene.mockResolvedValue(makeAppState({ scenes }));
    apiMock.exportSceneDialog.mockResolvedValue(makeAppState({ scenes }));
    apiMock.renameScene.mockResolvedValue(makeAppState({ scenes }));
    await renderScenes({ scenes });

    // Benchmark: one click picks it, starts it, and shows it running.
    apiMock.requestStartBenchmark.mockResolvedValue(makeAppState({ scenes }));
    fireEvent.click(screen.getByRole('button', { name: 'Benchmark Bravo Lap' }));
    await flush();
    expect(apiMock.selectScene).toHaveBeenCalledWith(1);
    expect(apiMock.requestStartBenchmark).toHaveBeenCalledTimes(1);
    expect(screen.getByTestId('tab')).toHaveTextContent('dashboard');

    // Export.
    pick('Alpha Lap', 'Share as a file…');
    await flush();
    expect(apiMock.exportSceneDialog).toHaveBeenCalledWith('Alpha Lap');

    // Rename.
    pick('Alpha Lap', 'Rename');
    const input = screen.getByRole('textbox', { name: 'Scene name' });
    fireEvent.change(input, { target: { value: 'Alpha Lap Renamed' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    await flush();
    expect(apiMock.renameScene).toHaveBeenCalledWith('Alpha Lap', 'Alpha Lap Renamed');

    // Delete (goes through the confirm dialog, same as unvirtualized).
    pick('Bravo Lap', 'Delete…');
    expect(screen.getByText('Delete scene "Bravo Lap"? This cannot be undone.')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('dialog').querySelector('button.danger')!);
    await flush();
    expect(apiMock.deleteScene).toHaveBeenCalledWith(1);
  });
});

describe('Scenes per-scene camera ease override', () => {
  const freecamDraft = {
    duration_s: 0,
    event_count: 0,
    category: 'Freecam',
    requires_mods: [],
    starting_checkpoint: '',
    scene_state: null,
    waypoint_count: 0,
    waypoints: [],
    cam_waypoint_count: 2,
    last_cam_waypoint_leg_ms: 3000,
    cam_waypoints: [],
  };

  it('is absent for an ordinary (non-freecam) pending scene', async () => {
    await renderScenes({
      pending: {
        duration_s: 10,
        event_count: 5,
        category: 'Driving',
        requires_mods: [],
        starting_checkpoint: '',
        scene_state: null,
        waypoint_count: 0,
        waypoints: [],
        cam_waypoint_count: 0,
        last_cam_waypoint_leg_ms: null,
        cam_waypoints: [],
      },
      recording_name: 'A Drive',
    });
    expect(screen.queryByText(/Camera ease/)).toBeNull();
  });

  it('left blank, passes null — the saved scene uses the app-wide default', async () => {
    await renderScenes({ pending: freecamDraft, recording_name: 'An Orbit' });
    fireEvent.click(screen.getByRole('button', { name: 'Save Scene' }));
    await flush();
    expect(apiMock.saveScene).toHaveBeenCalledWith('An Orbit', 'Freecam', '', [], null);
  });

  it('a typed value is parsed and passed through as this scene\'s own override', async () => {
    await renderScenes({ pending: freecamDraft, recording_name: 'An Orbit' });
    const input = screen.getByLabelText(/Camera ease/);
    fireEvent.change(input, { target: { value: '0.3' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save Scene' }));
    await flush();
    expect(apiMock.saveScene).toHaveBeenCalledWith('An Orbit', 'Freecam', '', [], 0.3);
  });
});
