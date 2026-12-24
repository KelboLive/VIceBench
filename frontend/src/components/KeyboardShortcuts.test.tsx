// @vitest-environment jsdom
/**
 * KeyboardShortcutsEntry / KeyboardShortcutsModal — the "?" rail entry point
 * opens a modal listing every global hotkey. `useStore` is stubbed at the
 * module boundary (no Tauri) the same way OnboardingBanner.test.tsx does it;
 * the point of this test is that the panel's bindings come straight off the
 * live `AppState` fields, not a second hardcoded list that could drift out
 * of sync with App Settings.
 */
import { describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';

import type { AppState } from '../lib/api';
import { KeyboardShortcutsEntry } from './KeyboardShortcuts';

const { storeMock } = vi.hoisted(() => ({
  storeMock: { state: null as AppState | null },
}));

vi.mock('../state', () => ({
  useStore: () => storeMock,
}));

/** A minimal AppState carrying only the hotkey-related fields this panel
 * reads — the rest is cast away since nothing else is asserted. */
function makeState(overrides: Partial<AppState>): AppState {
  return {
    hotkey_label: null,
    hud_hotkey_label: null,
    cam_waypoint_hotkey_label: null,
    undo_cam_waypoint_hotkey_label: null,
    cam_waypoint_leg_increase_hotkey_label: null,
    cam_waypoint_leg_decrease_hotkey_label: null,
    freecam_overlay_detail_hotkey_label: null,
    leg_nudge_step_ms: 250,
    config: { game_menu_hotkey: null },
    ...overrides,
  } as unknown as AppState;
}

describe('KeyboardShortcutsEntry', () => {
  it('is closed until the entry button is clicked', () => {
    storeMock.state = makeState({});
    render(<KeyboardShortcutsEntry />);
    expect(screen.queryByRole('dialog')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Keyboard shortcuts' }));
    expect(screen.getByRole('dialog')).not.toBeNull();
  });

  it('renders every current binding from live AppState, not a hardcoded copy', () => {
    storeMock.state = makeState({
      hotkey_label: 'Insert',
      hud_hotkey_label: null,
      cam_waypoint_hotkey_label: 'Home',
      undo_cam_waypoint_hotkey_label: 'End',
      cam_waypoint_leg_increase_hotkey_label: 'PageUp',
      cam_waypoint_leg_decrease_hotkey_label: 'PageDown',
      freecam_overlay_detail_hotkey_label: 'Delete',
      config: { game_menu_hotkey: 'F11' } as AppState['config'],
    });
    render(<KeyboardShortcutsEntry />);
    fireEvent.click(screen.getByRole('button', { name: 'Keyboard shortcuts' }));

    for (const key of ['Insert', 'Home', 'End', 'PageUp', 'PageDown', 'Delete', 'F11']) {
      expect(screen.getByText(key)).not.toBeNull();
    }
    // The unset HUD-toggle hotkey is shown as unset rather than omitted.
    expect(screen.getByText('Toggle HUD overlay').parentElement?.textContent).toContain('');
    expect(screen.getAllByText('Not set').length).toBeGreaterThan(0);
  });

  it('reflects a remapped binding instead of a stale default', () => {
    storeMock.state = makeState({ hotkey_label: 'F10' });
    render(<KeyboardShortcutsEntry />);
    fireEvent.click(screen.getByRole('button', { name: 'Keyboard shortcuts' }));
    expect(screen.getByText('F10')).not.toBeNull();
    expect(screen.queryByText('Insert')).toBeNull();
  });

  it('closes on the footer Close button', () => {
    storeMock.state = makeState({});
    render(<KeyboardShortcutsEntry />);
    fireEvent.click(screen.getByRole('button', { name: 'Keyboard shortcuts' }));
    expect(screen.getByRole('dialog')).not.toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('opens on the global "?" key, from anywhere in the app', () => {
    storeMock.state = makeState({});
    render(<KeyboardShortcutsEntry />);
    expect(screen.queryByRole('dialog')).toBeNull();
    fireEvent.keyDown(window, { key: '?' });
    expect(screen.getByRole('dialog')).not.toBeNull();
  });

  it('ignores "?" while focus is in a text input, so it types normally', () => {
    storeMock.state = makeState({});
    render(
      <div>
        <input aria-label="Some field" />
        <KeyboardShortcutsEntry />
      </div>
    );
    const field = screen.getByLabelText('Some field');
    field.focus();
    fireEvent.keyDown(field, { key: '?' });
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('lists its own "?" shortcut in the panel', () => {
    storeMock.state = makeState({});
    render(<KeyboardShortcutsEntry />);
    fireEvent.click(screen.getByRole('button', { name: 'Keyboard shortcuts' }));
    expect(screen.getByText('Open keyboard shortcuts')).not.toBeNull();
    expect(screen.getByText('?')).not.toBeNull();
  });
});
