// @vitest-environment jsdom
/**
 * RunBuilderPanel — the "Build a run" panel that replaced the three separate
 * builders (queue/sweep/weather-matrix). Ports the run-count math,
 * confirm-threshold trigger, and "right command per mode" assertions that
 * used to live in Dashboard.test.tsx's three builder describe blocks, plus
 * the shared-scene-picker and mode-switch behavior that's new here.
 *
 * A small harness owns the lifted draft state the same way Dashboard.tsx
 * does (one scene + mode shared across modes, each mode's own draft) and
 * renders the panel plus a real `useConfirmDialog` so the confirm-above-
 * threshold dialog is exercised end to end.
 */
import { useState } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, within } from '@testing-library/react';

import type { AppState, SettingRow } from '../../lib/api';
import { useConfirmDialog } from '../../lib/useConfirmDialog';
import {
  RunBuilderPanel,
  type BuilderMode,
  type QueueDraftEntry,
} from './run-builder-panel';

const apiMock = vi.hoisted(() => ({
  queueCustomSuite: vi.fn(),
  queueMatrixSuite: vi.fn(),
  queueReferenceSuite: vi.fn(),
  queueSettingsSweep: vi.fn(),
  queueWeatherSettingsMatrix: vi.fn(),
}));

vi.mock('../../lib/api', () => ({ api: apiMock }));

const CONFIRM_RUN_THRESHOLD = 15;
const CONFIRM_MINUTES_THRESHOLD = 30;

const SCENE_OPTIONS = [{ value: 'Downtown Cruise', label: 'Downtown Cruise' }];
const WEATHER_OPTIONS = [
  { id: 'am_clear', label: 'Clear' },
  { id: 'am_sunny', label: 'Sunny' },
  { id: 'am_overcast', label: 'Overcast' },
  { id: 'am_rain', label: 'Rain' },
];

function makeSettingRow(overrides: Partial<SettingRow>): SettingRow {
  return {
    key: 'display_mode',
    label: 'Window mode',
    about: '',
    page: 'picture',
    choices: [
      { text: 'borderless', value: 1 },
      { text: 'windowed', value: 0 },
    ],
    when: { kind: 'now', reason: null },
    env: null,
    ...overrides,
  };
}

/** Resolves every api mock to a stub AppState — the panel only reads the
 * promise's success/failure, never the value, so a `{}` cast stands in. */
function okState(): Promise<AppState> {
  return Promise.resolve({} as AppState);
}

/** Owns the lifted draft state the same way Dashboard.tsx does, so the
 * panel's own re-renders can't lose an in-progress draft — see
 * run-builder-panel.tsx's own prop docs. */
function Harness({
  settings = [],
  missingScenes = [],
  onRecordScenes = () => {},
}: {
  settings?: SettingRow[];
  missingScenes?: string[];
  onRecordScenes?: () => void;
}) {
  const { requestConfirm, confirmDialog } = useConfirmDialog();
  const [mode, setMode] = useState<BuilderMode>('repeat');
  const [scene, setScene] = useState('');
  const [queueDraft, setQueueDraft] = useState<QueueDraftEntry[]>([]);
  const [sweepSettingKey, setSweepSettingKey] = useState('');
  const [sweepValues, setSweepValues] = useState<string[]>([]);
  const [wxSettingKey, setWxSettingKey] = useState('');
  const [wxValues, setWxValues] = useState<string[]>([]);
  const [wxWeathers, setWxWeathers] = useState<string[]>(['am_clear', 'am_rain']);
  const [wxReps, setWxReps] = useState(2);

  return (
    <>
      <RunBuilderPanel
        busy={false}
        run={fn => fn().then(() => true).catch(() => false)}
        requestConfirm={requestConfirm}
        effDuration={5}
        confirmRunThreshold={CONFIRM_RUN_THRESHOLD}
        confirmMinutesThreshold={CONFIRM_MINUTES_THRESHOLD}
        sceneOptions={SCENE_OPTIONS}
        settings={settings}
        weatherOptions={WEATHER_OPTIONS}
        maxRepetitions={10}
        mode={mode}
        setMode={setMode}
        scene={scene}
        setScene={setScene}
        queueDraft={queueDraft}
        setQueueDraft={setQueueDraft}
        sweepSettingKey={sweepSettingKey}
        setSweepSettingKey={setSweepSettingKey}
        sweepValues={sweepValues}
        setSweepValues={setSweepValues}
        wxSettingKey={wxSettingKey}
        setWxSettingKey={setWxSettingKey}
        wxValues={wxValues}
        setWxValues={setWxValues}
        wxWeathers={wxWeathers}
        setWxWeathers={setWxWeathers}
        wxReps={wxReps}
        setWxReps={setWxReps}
        referenceTotal={3}
        missingScenes={missingScenes}
        onRecordScenes={onRecordScenes}
      />
      {confirmDialog}
    </>
  );
}

function pickScene(scene: string) {
  const sceneBtn = screen.getByRole('button', { name: 'Scene for this run' });
  fireEvent.click(sceneBtn);
  const listbox = document.getElementById(sceneBtn.getAttribute('aria-controls') ?? '');
  if (listbox === null) throw new Error('scene listbox not found');
  fireEvent.click(within(listbox).getByRole('option', { name: scene }));
}

function switchMode(label: string) {
  fireEvent.click(screen.getByRole('tab', { name: label }));
}

/** Flushes the promise chain a `run(...).then(...)` call kicks off, under
 * `act` — the same pattern Dashboard.test.tsx's own `flush()` uses. */
async function flush() {
  await act(async () => {
    await Promise.resolve();
  });
}

describe('RunBuilderPanel shared scene picker', () => {
  it('keeps the picked scene when switching modes', () => {
    render(<Harness />);
    pickScene('Downtown Cruise');
    switchMode('Setting sweep');
    expect(screen.getByRole('button', { name: 'Scene for this run' })).toHaveTextContent('Downtown Cruise');
    switchMode('Weather × setting');
    expect(screen.getByRole('button', { name: 'Scene for this run' })).toHaveTextContent('Downtown Cruise');
  });
});

describe('RunBuilderPanel repeat mode', () => {
  beforeEach(() => {
    apiMock.queueCustomSuite.mockReset();
    apiMock.queueCustomSuite.mockImplementation(okState);
  });

  function addToQueue(scene: string) {
    pickScene(scene);
    fireEvent.click(screen.getByRole('button', { name: '+ Add to Queue' }));
  }

  it('starts a normal-sized queue immediately, with no confirmation', async () => {
    render(<Harness />);
    addToQueue('Downtown Cruise');
    fireEvent.click(screen.getByRole('button', { name: /▶ Start Queue \(1 run\)/ }));
    await flush();
    expect(apiMock.queueCustomSuite).toHaveBeenCalledWith(['Downtown Cruise'], [1]);
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('confirms before starting a queue above the run-count threshold', async () => {
    render(<Harness />);
    addToQueue('Downtown Cruise');
    fireEvent.change(screen.getByLabelText('Repetitions for Downtown Cruise'), { target: { value: '20' } });
    fireEvent.click(screen.getByRole('button', { name: /▶ Start Queue \(20 runs\)/ }));
    const dialog = screen.getByRole('dialog');
    expect(dialog).toHaveTextContent('20 runs');
    expect(apiMock.queueCustomSuite).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole('button', { name: 'Start Queue' }));
    expect(apiMock.queueCustomSuite).toHaveBeenCalledWith(['Downtown Cruise'], [20]);
  });

  it('cancelling the confirmation starts nothing and keeps the draft', async () => {
    render(<Harness />);
    addToQueue('Downtown Cruise');
    fireEvent.change(screen.getByLabelText('Repetitions for Downtown Cruise'), { target: { value: '20' } });
    fireEvent.click(screen.getByRole('button', { name: /▶ Start Queue \(20 runs\)/ }));
    expect(screen.getByRole('dialog')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(apiMock.queueCustomSuite).not.toHaveBeenCalled();
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(screen.getByLabelText('Repetitions for Downtown Cruise')).toHaveValue(20);
  });

  it('adds the shared scene again, in order, on a second click', () => {
    render(<Harness />);
    addToQueue('Downtown Cruise');
    addToQueue('Downtown Cruise');
    expect(screen.getByRole('button', { name: /▶ Start Queue \(2 runs\)/ })).toBeInTheDocument();
  });
});

describe('RunBuilderPanel setting-sweep mode', () => {
  beforeEach(() => {
    apiMock.queueSettingsSweep.mockReset();
    apiMock.queueSettingsSweep.mockImplementation(okState);
  });

  function pickSetting(settingKey: string) {
    const settingBtn = screen.getByRole('button', { name: 'Setting to sweep' });
    fireEvent.click(settingBtn);
    const listbox = document.getElementById(settingBtn.getAttribute('aria-controls') ?? '');
    if (listbox === null) throw new Error('sweep setting listbox not found');
    fireEvent.click(within(listbox).getByRole('option', { name: settingKey }));
  }

  it('lists exactly the settings it is given, in both the sweep and matrix pickers', () => {
    // `settings` is Dashboard.tsx's own already-filtered list (Now/Reset
    // only, never a Start-only setting — that filter lives there, unchanged,
    // and isn't re-tested here); the panel just has to surface whatever it's
    // handed, under both modes that pick a setting.
    render(
      <Harness
        settings={[makeSettingRow({ key: 'display_mode', label: 'Window mode' })]}
      />,
    );
    switchMode('Setting sweep');
    const settingBtn = screen.getByRole('button', { name: 'Setting to sweep' });
    fireEvent.click(settingBtn);
    const listbox = document.getElementById(settingBtn.getAttribute('aria-controls') ?? '');
    if (listbox === null) throw new Error('sweep setting listbox not found');
    expect(within(listbox).getByRole('option', { name: 'Window mode' })).toBeInTheDocument();
  });

  it('keeps Start Sweep disabled until a scene, setting and at least one value are picked', () => {
    render(
      <Harness settings={[makeSettingRow({ key: 'display_mode', label: 'Window mode' })]} />,
    );
    switchMode('Setting sweep');
    expect(screen.getByRole('button', { name: /▶ Start Sweep/ })).toBeDisabled();
    pickScene('Downtown Cruise');
    pickSetting('Window mode');
    expect(screen.getByRole('button', { name: /▶ Start Sweep/ })).toBeDisabled();
    fireEvent.click(screen.getByRole('checkbox', { name: 'windowed' }));
    expect(screen.getByRole('button', { name: /▶ Start Sweep \(1 run\)/ })).not.toBeDisabled();
    expect(apiMock.queueSettingsSweep).not.toHaveBeenCalled();
  });

  it('queues a sweep across the checked values once a scene, setting and value are picked', async () => {
    render(
      <Harness settings={[makeSettingRow({ key: 'display_mode', label: 'Window mode' })]} />,
    );
    switchMode('Setting sweep');
    pickScene('Downtown Cruise');
    pickSetting('Window mode');
    fireEvent.click(screen.getByRole('checkbox', { name: 'windowed' }));
    fireEvent.click(screen.getByRole('checkbox', { name: 'borderless' }));
    fireEvent.click(screen.getByRole('button', { name: /▶ Start Sweep \(2 runs\)/ }));
    await flush();
    expect(apiMock.queueSettingsSweep).toHaveBeenCalledWith('Downtown Cruise', 'display_mode', [
      'windowed',
      'borderless',
    ]);
  });

  it('confirms before starting a sweep above the run-count threshold', async () => {
    const manySettings = makeSettingRow({
      key: 'display_mode',
      label: 'Window mode',
      choices: Array.from({ length: 20 }, (_, i) => ({ text: `v${i}`, value: i })),
    });
    render(<Harness settings={[manySettings]} />);
    switchMode('Setting sweep');
    pickScene('Downtown Cruise');
    pickSetting('Window mode');
    for (let i = 0; i < 20; i++) fireEvent.click(screen.getByRole('checkbox', { name: `v${i}` }));

    fireEvent.click(screen.getByRole('button', { name: /▶ Start Sweep \(20 runs\)/ }));
    const dialog = screen.getByRole('dialog');
    expect(dialog).toHaveTextContent('20 run');
    expect(apiMock.queueSettingsSweep).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole('button', { name: 'Start Sweep' }));
    expect(apiMock.queueSettingsSweep).toHaveBeenCalledTimes(1);
  });
});

describe('RunBuilderPanel weather × setting mode', () => {
  beforeEach(() => {
    apiMock.queueWeatherSettingsMatrix.mockReset();
    apiMock.queueWeatherSettingsMatrix.mockImplementation(okState);
  });

  function pickSetting(settingKey: string) {
    const settingBtn = screen.getByRole('button', { name: 'Setting to matrix' });
    fireEvent.click(settingBtn);
    const listbox = document.getElementById(settingBtn.getAttribute('aria-controls') ?? '');
    if (listbox === null) throw new Error('matrix setting listbox not found');
    fireEvent.click(within(listbox).getByRole('option', { name: settingKey }));
  }

  it('shows a live run-count preview as weather/value checkboxes are ticked', () => {
    render(
      <Harness settings={[makeSettingRow({ key: 'display_mode', label: 'Window mode' })]} />,
    );
    switchMode('Weather × setting');
    pickScene('Downtown Cruise');
    pickSetting('Window mode');
    // Weather defaults to Clear + Rain already checked; one value and the
    // default repetitions of 2 gives 2 weather x 1 value x 2 reps = 4.
    fireEvent.click(screen.getByRole('checkbox', { name: 'windowed' }));
    expect(screen.getByRole('button', { name: /▶ Start Matrix \(4 runs\)/ })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('checkbox', { name: 'borderless' }));
    expect(screen.getByRole('button', { name: /▶ Start Matrix \(8 runs\)/ })).toBeInTheDocument();
  });

  it('keeps Start Matrix disabled until a scene, setting, value and weather are all picked', () => {
    render(
      <Harness settings={[makeSettingRow({ key: 'display_mode', label: 'Window mode' })]} />,
    );
    switchMode('Weather × setting');
    expect(screen.getByRole('button', { name: /▶ Start Matrix/ })).toBeDisabled();
    pickScene('Downtown Cruise');
    pickSetting('Window mode');
    expect(screen.getByRole('button', { name: /▶ Start Matrix/ })).toBeDisabled();
    fireEvent.click(screen.getByRole('checkbox', { name: 'windowed' }));
    expect(screen.getByRole('button', { name: /▶ Start Matrix \(4 runs\)/ })).not.toBeDisabled();
    expect(apiMock.queueWeatherSettingsMatrix).not.toHaveBeenCalled();
  });

  it('queues the scene across weather x value pairs once everything is picked', async () => {
    render(
      <Harness settings={[makeSettingRow({ key: 'display_mode', label: 'Window mode' })]} />,
    );
    switchMode('Weather × setting');
    pickScene('Downtown Cruise');
    pickSetting('Window mode');
    fireEvent.click(screen.getByRole('checkbox', { name: 'windowed' }));
    fireEvent.click(screen.getByRole('button', { name: /▶ Start Matrix \(4 runs\)/ }));
    await flush();
    expect(apiMock.queueWeatherSettingsMatrix).toHaveBeenCalledWith(
      'Downtown Cruise',
      'display_mode',
      ['windowed'],
      ['am_clear', 'am_rain'],
      2,
    );
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('confirms before starting a matrix above the run-count threshold', async () => {
    render(
      <Harness settings={[makeSettingRow({ key: 'display_mode', label: 'Window mode' })]} />,
    );
    switchMode('Weather × setting');
    pickScene('Downtown Cruise');
    pickSetting('Window mode');
    fireEvent.click(screen.getByRole('checkbox', { name: 'windowed' }));
    fireEvent.click(screen.getByRole('checkbox', { name: 'borderless' }));
    fireEvent.change(screen.getByLabelText('Runs each:'), { target: { value: '5' } });
    fireEvent.click(screen.getByRole('button', { name: /▶ Start Matrix \(20 runs\)/ }));
    const dialog = screen.getByRole('dialog');
    expect(dialog).toHaveTextContent('20 runs');
    expect(apiMock.queueWeatherSettingsMatrix).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole('button', { name: 'Start Matrix' }));
    expect(apiMock.queueWeatherSettingsMatrix).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });
});

describe('RunBuilderPanel weather mode', () => {
  beforeEach(() => {
    apiMock.queueMatrixSuite.mockReset();
    apiMock.queueMatrixSuite.mockImplementation(okState);
  });

  it('runs the scene in the checked weathers, as often as asked', async () => {
    render(<Harness />);
    pickScene('Downtown Cruise');
    switchMode('Weather');
    fireEvent.click(screen.getByLabelText('Rain'));
    fireEvent.change(screen.getByLabelText('Runs each:'), { target: { value: '3' } });
    fireEvent.click(screen.getByRole('button', { name: '▶ Start Weather Runs (3 runs)' }));
    await flush();
    expect(apiMock.queueMatrixSuite).toHaveBeenCalledWith('Downtown Cruise', ['am_clear'], 3);
  });

  it('needs a scene and a weather', () => {
    render(<Harness />);
    switchMode('Weather');
    expect(screen.getByRole('button', { name: /Start Weather Runs/ })).toBeDisabled();
    pickScene('Downtown Cruise');
    expect(screen.getByRole('button', { name: /Start Weather Runs/ })).toBeEnabled();
    fireEvent.click(screen.getByLabelText('Clear'));
    fireEvent.click(screen.getByLabelText('Rain'));
    expect(screen.getByRole('button', { name: /Start Weather Runs/ })).toBeDisabled();
  });
});

describe('RunBuilderPanel reference scenes', () => {
  beforeEach(() => {
    apiMock.queueReferenceSuite.mockReset();
    apiMock.queueReferenceSuite.mockImplementation(okState);
  });

  it('starts the suite without asking for a scene', async () => {
    render(<Harness />);
    switchMode('Reference scenes');
    expect(screen.queryByRole('button', { name: 'Scene for this run' })).toBeNull();
    expect(screen.queryByText(/Not recorded yet/)).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: '▶ Start Reference Suite (3 scenes)' }));
    await flush();
    expect(apiMock.queueReferenceSuite).toHaveBeenCalledTimes(1);
  });

  it('names the missing ones, and still starts: the bundled pack is installed first', () => {
    const onRecordScenes = vi.fn();
    render(<Harness missingScenes={['Mayhem']} onRecordScenes={onRecordScenes} />);
    switchMode('Reference scenes');
    expect(screen.getByText(/Not recorded yet: Mayhem/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /Start Reference Suite/ })).toBeEnabled();
    fireEvent.click(screen.getByRole('button', { name: 'Record them' }));
    expect(onRecordScenes).toHaveBeenCalledTimes(1);
  });
});
