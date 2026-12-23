// @vitest-environment jsdom
/**
 * PendingCard — focused on the two interaction/visual fixes from this PR:
 * (1) only the camera-waypoint stop row's drag handle is `draggable`, never
 * the row itself, so clicking the label/duration/buttons can't accidentally
 * start a native drag; (2) the "Starting state" capture buttons still call
 * their own handlers once Capture All got the primary treatment and the four
 * per-field captures got wrapped in a visual cluster.
 */
import { describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';

import { PendingCard } from './pending-card';
import type { CamWaypointRow, PendingSummary } from '../../lib/api.generated';

function waypoint(overrides: Partial<CamWaypointRow> = {}): CamWaypointRow {
  return { x: 0, y: 0, z: 0, yaw: 0, leg_ms: null, label: null, ...overrides };
}

function makePending(overrides: Partial<PendingSummary> = {}): PendingSummary {
  return {
    duration_s: 12,
    event_count: 3,
    category: 'Freecam',
    requires_mods: [],
    starting_checkpoint: '',
    scene_state: null,
    waypoint_count: 0,
    cam_waypoint_count: 2,
    last_cam_waypoint_leg_ms: null,
    cam_waypoints: [waypoint(), waypoint({ leg_ms: 3000 })],
    waypoints: [],
    ...overrides,
  };
}

function baseProps(pendingOverrides: Partial<PendingSummary> = {}) {
  return {
    pending: makePending(pendingOverrides),
    busy: false,
    hasVicehook: true,
    hasKerosene: true,
    playing: false,
    sceneState: null,
    advancedOpen: false,
    onToggleAdvanced: vi.fn(),
    saveDrafts: {
      name: '',
      onName: vi.fn(),
      category: '',
      onCategory: vi.fn(),
      checkpoint: '',
      onCheckpoint: vi.fn(),
      requires: '',
      onRequires: vi.fn(),
      easeOverride: '',
      onEaseOverride: vi.fn(),
    },
    stateDrafts: {
      weather: '',
      onWeather: vi.fn(),
      frozen: false,
      onFrozen: vi.fn(),
      wanted: false,
      onWanted: vi.fn(),
      god: false,
      onGod: vi.fn(),
      vehicleName: '',
      onVehicleName: vi.fn(),
      weaponName: '',
      onWeaponName: vi.fn(),
      onCommit: vi.fn(),
      onResolveVehicle: vi.fn(),
      onResolveWeapon: vi.fn(),
    },
    onCaptureAll: vi.fn(),
    onCapturePosition: vi.fn(),
    onCaptureWeapon: vi.fn(),
    onCaptureWantedLevel: vi.fn(),
    onCaptureVehicle: vi.fn(),
    onClearState: vi.fn(),
    onSave: vi.fn(),
    onDiscard: vi.fn(),
    onPreview: vi.fn(),
    onStopPreview: vi.fn(),
    isFreecam: true,
    onAddCamWaypoint: vi.fn(),
    camWaypointHotkeys: [],
    undoCamWaypointHotkeys: [],
    onRemoveCamWaypoint: vi.fn(),
    onRemoveCamWaypoints: vi.fn(),
    onMoveCamWaypointUp: vi.fn(),
    onMoveCamWaypointDown: vi.fn(),
    onReorderCamWaypoints: vi.fn(),
    onSetCamWaypointLabel: vi.fn(),
    onJumpCamWaypointTo: vi.fn(),
    minLegMs: 500,
    maxLegMs: 15000,
    onSetCamWaypointLeg: vi.fn(),
    legIncreaseHotkeys: [],
    legDecreaseHotkeys: [],
    appDefaultEase: 0.1,
    onBrowseVehicles: vi.fn(),
    onBrowseWeapons: vi.fn(),
    onBrowseLocations: vi.fn(),
    pickedLocationLabel: null,
  };
}

describe('PendingCard camera-waypoint row drag handle', () => {
  it('only the grip handle is draggable — not the row, its label, or its buttons', () => {
    const props = baseProps();
    const { container } = render(<PendingCard {...props} />);

    const draggableEls = container.querySelectorAll('[draggable="true"]');
    expect(draggableEls).toHaveLength(2); // one grip per waypoint row
    draggableEls.forEach(el => {
      expect(el).toHaveClass('waypoint-row-grip');
    });

    // The row container itself must not be draggable.
    const stopLabel = screen.getAllByText(/^Stop \d$/)[0];
    const row = stopLabel.closest('.row');
    expect(row).not.toHaveAttribute('draggable');

    // Typing in the label field doesn't touch any draggable element.
    const labelField = screen.getByLabelText('Label for stop 1');
    fireEvent.change(labelField, { target: { value: 'Rooftop' } });
    expect(labelField).not.toHaveAttribute('draggable');
  });

  it('disables the drag handle while busy', () => {
    const props = { ...baseProps(), busy: true };
    const { container } = render(<PendingCard {...props} />);
    const draggableEls = container.querySelectorAll('.waypoint-row-grip');
    draggableEls.forEach(el => {
      expect(el).toHaveAttribute('draggable', 'false');
    });
  });

  it('↑/↓/Remove/Jump buttons still fire their own handlers, unaffected by the handle move', () => {
    const props = baseProps();
    render(<PendingCard {...props} />);

    fireEvent.click(screen.getAllByRole('button', { name: 'Jump' })[0]);
    expect(props.onJumpCamWaypointTo).toHaveBeenCalledWith(0);

    fireEvent.click(screen.getAllByRole('button', { name: '↓' })[0]);
    expect(props.onMoveCamWaypointDown).toHaveBeenCalledWith(0);

    fireEvent.click(screen.getAllByRole('button', { name: 'Remove' })[1]);
    expect(props.onRemoveCamWaypoint).toHaveBeenCalledWith(1);
  });
});

describe('PendingCard "Starting state" capture row', () => {
  it('Capture All, each individual capture, and Clear all still call their own handler', () => {
    const props = { ...baseProps(), sceneState: null };
    // Clear is only enabled once something is captured; give it a scene state.
    const propsWithState = {
      ...props,
      sceneState: {
        x: 1,
        y: 2,
        z: 3,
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
      },
    };
    render(<PendingCard {...propsWithState} />);

    fireEvent.click(screen.getByRole('button', { name: 'Capture All' }));
    expect(props.onCaptureAll).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole('button', { name: 'Capture Position' }));
    expect(props.onCapturePosition).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole('button', { name: 'Capture Weapon' }));
    expect(props.onCaptureWeapon).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole('button', { name: 'Capture Wanted Level' }));
    expect(props.onCaptureWantedLevel).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole('button', { name: 'Capture Vehicle' }));
    expect(props.onCaptureVehicle).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole('button', { name: 'Clear' }));
    expect(props.onClearState).toHaveBeenCalledTimes(1);
  });

  it('gives Capture All the primary button treatment', () => {
    const props = baseProps();
    render(<PendingCard {...props} />);
    expect(screen.getByRole('button', { name: 'Capture All' })).toHaveClass('primary');
  });

  it('groups the four individual captures plus Browse locations in one visual cluster, apart from Capture All and Clear', () => {
    const props = baseProps();
    const { container } = render(<PendingCard {...props} />);
    const cluster = container.querySelector('.capture-cluster');
    expect(cluster).not.toBeNull();
    expect(cluster?.querySelectorAll('button')).toHaveLength(5);
    expect(screen.getByRole('button', { name: 'Capture All' })).not.toBe(
      cluster?.querySelector('button'),
    );
  });
});
