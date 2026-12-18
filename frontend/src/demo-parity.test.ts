// @vitest-environment jsdom

/**
 * Parity guard for the demo fake backend (frontend/src/demo.ts) against the
 * real Rust backend: the runner options and settings registries it mirrors,
 * and the command guards its handlers implement.
 *
 * The snapshot (test-vectors/registry-snapshot.json) is generated from the Rust
 * side — every runner option (id + display_name, from runner::Runner::ALL) and
 * every settings registry row (key + label + about) for all three registries,
 * split per runner into the ini rows and the launch-only rows the backend
 * presents (settings_ini::ini_settings / launch_only_settings).
 *
 * REGENERATING THE SNAPSHOT: the snapshot is written by a temporary
 * #[cfg(test)] test in src-tauri/src/settings_ini.rs that serializes the same
 * shape with serde_json to this file's path. Add such a test (or restore the
 * one this snapshot was generated with), run `cargo test` in src-tauri, review
 * the diff, then delete the temporary test — the JSON fixture stays. The
 * generator is not a guard; this file is.
 *
 * demo.ts mirrors a curated subset of VODKA's registry (the demo shows a
 * representative slice, not all of the layer's rows, in its own order), so the
 * row assertions check that every demo row matches the snapshot's vodka row for
 * the same key exactly (label + about). The snapshot locks the full registries —
 * including larp-more-better and LARPCity — so drift in any mirrored row, or
 * removal of a mirrored key, fails this suite; brand-new backend rows and the
 * demo's own ordering do not (both are deliberate curation).
 *
 * jsdom: installDemo() installs the fake backend on `window`. No DOM is
 * rendered, but the node environment has no `window` for it to attach to.
 */
import { beforeAll, describe, expect, it } from 'vitest';

import { installDemo } from './demo';
import type { AppState } from './lib/api';

interface SnapshotRow {
  key: string;
  label: string;
  about: string;
}
interface SnapshotRegistry {
  ini: SnapshotRow[];
  launch_only: SnapshotRow[];
}
interface Snapshot {
  $comment: string;
  runner_options: { id: string; display_name: string }[];
  registries: Record<string, SnapshotRegistry>;
}

// Loaded through vite's eager glob rather than node:fs — tsconfig pins `types`
// to ["vite/client"], so @types/node isn't in the program (same reason as
// test-vectors/wire.test.ts).
const modules = import.meta.glob<{ default: Snapshot }>(
  './test-vectors/registry-snapshot.json',
  { eager: true },
);
const snapshot = Object.values(modules)[0].default;

type Invoke = (cmd: string, args?: Record<string, unknown>) => Promise<AppState>;

/** The demo's fake-backend invoke, installed by installDemo(). */
function invoke(): Invoke {
  const internals = (window as unknown as {
    __TAURI_INTERNALS__?: { invoke: Invoke };
  }).__TAURI_INTERNALS__;
  if (internals === undefined) {
    throw new Error('demo backend not installed — call installDemo() first');
  }
  return internals.invoke;
}

/** The demo's raw internals — invoke plus transformCallback, for wiring an
 * event listener by hand (the invoke() helper is typed to AppState returns). */
function demoInternals() {
  const i = (window as unknown as {
    __TAURI_INTERNALS__?: {
      invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
      transformCallback: (fn: (event: unknown) => void, once?: boolean) => number;
    };
  }).__TAURI_INTERNALS__;
  if (i === undefined) {
    throw new Error('demo backend not installed — call installDemo() first');
  }
  return i;
}

// installDemo is idempotent and pre-seeds an active run, so one install serves
// every test in the file; the module-level demo state is shared across them.
beforeAll(() => {
  installDemo();
});

describe('demo registry parity — snapshot generated from the Rust registries', () => {
  it('the snapshot locks all three registries and every runner option', () => {
    expect(snapshot.runner_options.map((o) => o.id)).toEqual([
      'vodka',
      'larpmorebetter',
      'larpcity',
    ]);
    for (const name of ['vodka', 'larp_more_better', 'larp_city']) {
      const reg = snapshot.registries[name];
      expect(reg, `snapshot is missing the ${name} registry`).toBeDefined();
      expect(reg.ini.length, `${name} registry has no ini rows`).toBeGreaterThan(0);
    }
  });

  it('the demo runner options match the snapshot exactly (id + display_name, in order)', async () => {
    const state = await invoke()('get_state');
    expect(
      state.runner.options.map((o) => ({ id: o.id, display_name: o.display_name })),
    ).toEqual(snapshot.runner_options);
  });

  it('the demo settings registry mirrors the snapshot vodka registry (exact label + about per row)', async () => {
    const state = await invoke()('get_state');
    const demoRows = state.settings.registry.map((r) => ({
      key: r.key,
      label: r.label,
      about: r.about,
    }));
    const snapRows = snapshot.registries.vodka.ini;

    // Every demo row must exist in the snapshot with identical label + about.
    // The demo curates its own subset order (e.g. it places `reflex` before
    // `frame_generation`, the registry the other way round), so order is not
    // locked — only each mirrored row's content.
    const byKey = new Map(snapRows.map((r) => [r.key, r]));
    for (const row of demoRows) {
      const snap = byKey.get(row.key);
      expect(snap, `demo row "${row.key}" is missing from the snapshot vodka registry`).toBeDefined();
      // `?.` only for TS narrowing — the assertion above throws first if the
      // row is missing, so this line runs only for a present row.
      expect(
        { label: snap?.label, about: snap?.about },
        `demo row "${row.key}" drifted from the snapshot`,
      ).toEqual({ label: row.label, about: row.about });
    }
  });

  it('the demo launch-only rows match the snapshot vodka launch-only rows', async () => {
    const state = await invoke()('get_state');
    expect(
      state.settings.launch_only.map((r) => ({ label: r.label, about: r.about })),
    ).toEqual(
      snapshot.registries.vodka.launch_only.map((r) => ({ label: r.label, about: r.about })),
    );
  });
});

describe('demo handler guards — mirroring commands.rs semantics', () => {
  it('set_runner_pick is refused mid-run with the backend warning', async () => {
    const before = await invoke()('get_state');
    // installDemo pre-seeds an active run, so the guard is live.
    expect(before.run, 'expected an active run to guard against').not.toBeNull();

    // The backend refuses with an Err (not a warn + Ok), so the demo rejects
    // too — the frontend surfaces command-level errors as a toast.
    await expect(invoke()('set_runner_pick', { runner: 'larpcity' })).rejects.toThrow(
      'A benchmark or replay is running — change the runner once it finishes.',
    );
    // The pick and config are untouched by a refused change.
    const after = await invoke()('get_state');
    expect(after.runner.pick).toBe('vodka');
    expect(after.config.runner).toBe('vodka');
  });

  it('save_app_config is refused mid-run with the backend warning', async () => {
    // Same Err the backend returns: the frontend would otherwise mark an
    // unsaved draft as saved and drop the edits.
    await expect(invoke()('save_app_config', { config: {} })).rejects.toThrow(
      'A benchmark or replay is running — save app settings once it finishes.',
    );
  });

  it('set_setting_pending stages the raw token, and an empty token removes the key', async () => {
    let state = await invoke()('set_setting_pending', { key: 'hdr', token: 'off' });
    expect(state.settings.pending.hdr).toBe('off');

    // An empty token means "Default" — the key leaves the pending map.
    state = await invoke()('set_setting_pending', { key: 'hdr', token: '' });
    expect(state.settings.pending.hdr).toBeUndefined();
  });

  it('set_setting_pending refuses unknown keys and non-choice tokens', async () => {
    // The backend validates against the active runner's registry; the demo
    // mirrors that. A crafted key or value is refused (rejected promise)
    // instead of staged — save_settings could otherwise write it into the
    // game's settings.ini.
    // Snapshot pending first: demo state is shared across tests, so compare
    // before/after rather than assuming a specific starting map.
    const before = await invoke()('get_state');
    await expect(invoke()('set_setting_pending', { key: 'evil_key', token: 'x' })).rejects.toThrow(
      '"evil_key" isn\'t a setting this layer ships.',
    );
    await expect(invoke()('set_setting_pending', { key: 'hdr', token: 'banana' })).rejects.toThrow(
      '"banana" isn\'t one of hdr\'s choices.',
    );
    // Nothing was staged by the refused calls.
    const after = await invoke()('get_state');
    expect(after.settings.pending).toEqual(before.settings.pending);
  });

  it('clear_settings_pending drops every staged edit', async () => {
    await invoke()('set_setting_pending', { key: 'gamma', token: '20' });
    const state = await invoke()('clear_settings_pending');
    expect(state.settings.pending).toEqual({});
  });

  it('save_settings marks the pending rows into values, clears pending, and notifies', async () => {
    await invoke()('set_setting_pending', { key: 'hdr', token: 'off' });
    const state = await invoke()('save_settings');
    // The staged edit lands in values; pending empties.
    expect(state.settings.values.hdr).toBe('off');
    expect(state.settings.pending).toEqual({});
    // The notify names the layer in effect (CONFIG.runner = vodka → VODKA).
    expect(state.message?.text).toBe(
      'Saved. Changes marked “needs restart” apply next time VODKA launches.',
    );
    expect(state.message?.kind).toBe('Info');
  });

  it('Auto-detect (null pick) clears the manual pick once idle', async () => {
    // End the pre-seeded run so the mid-run guard lifts (the backend refuses
    // the change while a run is active).
    await invoke()('stop_benchmark');
    const state = await invoke()('set_runner_pick', { runner: null });

    // Mirrors the backend: config.runner becomes null (auto-detect).
    expect(state.config.runner).toBeNull();
    // KNOWN DIVERGENCE (demo.ts, not fixable here): the backend stores
    // pick = config.runner directly, so an auto-detect pick is null. The demo
    // maps null to 'vodka' for pick/auto (see its set_runner_pick handler).
    // This test locks what the demo actually does.
    expect(state.runner.pick).toBe('vodka');
    expect(state.runner.auto).toBe('vodka');
  });
});

describe('demo HUD hotkey parity — the configured key drives hud-toggle and the label', () => {
  /** Register a hud-toggle listener the way the real frontend does:
   * transformCallback hands back a callback id, plugin:event|listen binds it
   * and returns the event id needed to unlisten later. */
  async function listenForHudToggle(): Promise<{ received: unknown[]; eventId: number }> {
    const i = demoInternals();
    const received: unknown[] = [];
    const cbId = i.transformCallback((event: unknown) => {
      received.push(event);
    });
    // plugin:event|listen returns the event id (a number).
    const eventId = (await i.invoke('plugin:event|listen', {
      event: 'hud-toggle',
      handler: cbId,
    })) as number;
    return { received, eventId };
  }

  it('pressing the configured hotkey emits hud-toggle; other keys do not', async () => {
    // save_app_config is refused mid-run; make sure nothing is running.
    await invoke()('stop_benchmark');

    const { received, eventId } = await listenForHudToggle();
    const i = demoInternals();

    // Configure the hotkey through the same command the UI uses; the label
    // reflects the configured key (backend: resolved key's name, demo: as-is).
    const saved = await invoke()('save_app_config', { config: { hud_hotkey: 'F9' } });
    expect(saved.hud_hotkey_label).toBe('F9');

    // The configured key fires the event the real backend surfaces.
    window.dispatchEvent(new KeyboardEvent('keydown', { code: 'F9' }));
    expect(received).toHaveLength(1);
    const ev = received[0] as { event: string; payload: unknown } | undefined;
    expect(ev?.event).toBe('hud-toggle');
    expect(ev?.payload).toBeNull();

    // A different key does not.
    window.dispatchEvent(new KeyboardEvent('keydown', { code: 'F10' }));
    expect(received).toHaveLength(1);

    // Clean up: unlisten and reset the hotkey (demo state is shared).
    await i.invoke('plugin:event|unlisten', { event: 'hud-toggle', eventId });
    await invoke()('save_app_config', { config: { hud_hotkey: null } });
    const after = await invoke()('get_state');
    expect(after.hud_hotkey_label).toBeNull();
  });

  it('a blank hotkey stays disabled: no label, no event', async () => {
    await invoke()('stop_benchmark');

    const { received, eventId } = await listenForHudToggle();
    const i = demoInternals();

    // A whitespace-only hotkey is treated as unset — no label, no trigger.
    const saved = await invoke()('save_app_config', { config: { hud_hotkey: '   ' } });
    expect(saved.hud_hotkey_label).toBeNull();

    window.dispatchEvent(new KeyboardEvent('keydown', { code: 'F9' }));
    expect(received).toHaveLength(0);

    await i.invoke('plugin:event|unlisten', { event: 'hud-toggle', eventId });
    await invoke()('save_app_config', { config: { hud_hotkey: null } });
  });
});