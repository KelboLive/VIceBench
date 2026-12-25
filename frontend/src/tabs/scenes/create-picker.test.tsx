// @vitest-environment jsdom
/**
 * CreatePicker — the "create a new scene" entry point. Minimal harness
 * like Dashboard.test.tsx: real store (StoreProvider, needed only because
 * `SettingsLink` reads `useStore().focusAppSettings`) with the api module and
 * telemetry stream stubbed. Focused purely on the picker's own behavior: that
 * clicking a card shows only that mode's own detail panel, and that each
 * mode's action button calls its callback prop with the right argument.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';

import { StoreProvider } from '../../state';
import { makeAppState } from '../../test-fixtures';
import { CreatePicker } from './create-picker';
import type { RecordingStatus, TemplateRow } from '../../lib/api';

const { apiMock, listenMock } = vi.hoisted(() => ({
  apiMock: { getState: vi.fn() },
  listenMock: vi.fn(),
}));

vi.mock('../../lib/api', () => ({ api: apiMock }));
vi.mock('@tauri-apps/api/event', () => ({ listen: listenMock }));

/** Flush the store's bootstrap fetch. */
async function flush() {
  await act(async () => {
    await Promise.resolve();
  });
}

const NOT_RECORDING: RecordingStatus = { active: false, elapsed_s: 0, event_count: 0 };

async function renderPicker(propOverrides?: {
  recording?: RecordingStatus;
  onStart?: () => void;
  onStop?: () => void;
  onStartFreecam?: () => void;
  onGenerateOrbit?: (legMs: number | null) => void;
}) {
  apiMock.getState.mockResolvedValue(makeAppState());
  listenMock.mockResolvedValue(() => {});

  const props = {
    recording: NOT_RECORDING,
    hasKerosene: true,
    hasVicehook: true,
    templateValue: '',
    templateOptions: [{ value: '', label: 'None' }],
    onSelectTemplate: vi.fn(),
    tpl: null as TemplateRow | null,
    hotkeys: ['F9'],
    camWaypointHotkeys: ['F10'],
    undoCamWaypointHotkeys: ['F11'],
    busy: false,
    onStart: vi.fn(),
    onStop: vi.fn(),
    onStartFreecam: vi.fn(),
    onPlan: vi.fn(),
    onGenerateOrbit: vi.fn(),
    menuKey: '\\',
    ...propOverrides,
  };

  render(
    <StoreProvider>
      <CreatePicker {...props} />
    </StoreProvider>,
  );
  await flush();
  return props;
}

describe('CreatePicker card selection', () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('starts with the map, and opens it for the kind of route asked for', async () => {
    const props = await renderPicker();
    expect(screen.queryByRole('button', { name: '● Start Recording' })).not.toBeInTheDocument();
    for (const [name, kind] of [['drive', 'Drive'], ['walk', 'Walk'], ['flight', 'Fly']]) {
      fireEvent.click(screen.getByRole('button', { name: `Plan a ${name}` }));
      expect(props.onPlan).toHaveBeenLastCalledWith(kind);
    }
  });

  it('the recording card shows only its own steps + button', async () => {
    await renderPicker();
    fireEvent.click(screen.getByRole('button', { name: /Record yourself/ }));
    expect(screen.getByText('Record yourself', { selector: 'h5' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: '● Start Recording' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Start a camera route' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: '↻ Generate Orbit Here' })).not.toBeInTheDocument();
  });

  it('switching to the freecam card shows only its steps + button', async () => {
    await renderPicker();
    fireEvent.click(screen.getByRole('button', { name: /Place camera stops/ }));
    expect(screen.getByText('Place camera stops', { selector: 'h5' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Start a camera route' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: '● Start Recording' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: '↻ Generate Orbit Here' })).not.toBeInTheDocument();
  });

  it('switching to the orbit card shows only its steps + button', async () => {
    await renderPicker();
    fireEvent.click(screen.getByRole('button', { name: /Orbit a spot/ }));
    expect(screen.getByText('Orbit a spot', { selector: 'h5' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: '↻ Generate Orbit Here' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: '● Start Recording' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Start a camera route' })).not.toBeInTheDocument();
  });

  it('switching cards sets aria-pressed on exactly the selected card', async () => {
    await renderPicker();
    const driveCard = screen.getByRole('button', { name: /Record yourself/ });
    const freecamCard = screen.getByRole('button', { name: /Place camera stops/ });
    expect(driveCard).toHaveAttribute('aria-pressed', 'false');
    fireEvent.click(driveCard);
    expect(driveCard).toHaveAttribute('aria-pressed', 'true');
    expect(freecamCard).toHaveAttribute('aria-pressed', 'false');
    fireEvent.click(freecamCard);
    expect(driveCard).toHaveAttribute('aria-pressed', 'false');
    expect(freecamCard).toHaveAttribute('aria-pressed', 'true');
  });
});

describe('CreatePicker action buttons', () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('drive card: Start Recording calls onStart', async () => {
    const props = await renderPicker();
    fireEvent.click(screen.getByRole('button', { name: /Record yourself/ }));
    fireEvent.click(screen.getByRole('button', { name: '● Start Recording' }));
    expect(props.onStart).toHaveBeenCalledTimes(1);
  });

  it('freecam card: Start a camera route calls onStartFreecam', async () => {
    const props = await renderPicker();
    fireEvent.click(screen.getByRole('button', { name: /Place camera stops/ }));
    fireEvent.click(screen.getByRole('button', { name: 'Start a camera route' }));
    expect(props.onStartFreecam).toHaveBeenCalledTimes(1);
  });

  it('orbit card: Generate Orbit Here calls onGenerateOrbit(null) when pacing is left blank', async () => {
    const props = await renderPicker();
    fireEvent.click(screen.getByRole('button', { name: /Orbit a spot/ }));
    fireEvent.click(screen.getByRole('button', { name: '↻ Generate Orbit Here' }));
    expect(props.onGenerateOrbit).toHaveBeenCalledWith(null);
  });

  it('orbit card: a pacing value in seconds is converted to milliseconds', async () => {
    const props = await renderPicker();
    fireEvent.click(screen.getByRole('button', { name: /Orbit a spot/ }));
    fireEvent.change(screen.getByTitle(/How long each step of the orbit takes to glide through/), {
      target: { value: '2.5' },
    });
    fireEvent.click(screen.getByRole('button', { name: '↻ Generate Orbit Here' }));
    expect(props.onGenerateOrbit).toHaveBeenCalledWith(2500);
  });

  it('shows the recording bar instead of the picker while a drive recording is active', async () => {
    await renderPicker({ recording: { active: true, elapsed_s: 12, event_count: 4 } });
    expect(screen.getByText(/Recording…/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: '● Start Recording' })).not.toBeInTheDocument();
  });
});
