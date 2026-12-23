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
 * REGENERATING THE SNAPSHOT: the snapshot is written by the #[ignore] test
 * `write_registry_snapshot_fixture` in src-tauri/src/settings_ini.rs, which
 * serializes the same shape with serde_json to this file's path. Run it
 * deliberately — `cd src-tauri && cargo test write_registry_snapshot_fixture
 * -- --ignored` — review the diff, and commit it. Every `cargo test` is
 * guarded by `registry_snapshot_matches_the_committed_fixture` (same module),
 * which fails on any drift between the live registries and the committed
 * file. The weekly .github/workflows/vendor-sync.yml sync job also regenerates
 * the snapshot automatically after `tools/sync-vendor.mjs --apply`, so its PR
 * carries both the vendored registries and the snapshot derived from them.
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
import { openUrl } from '@tauri-apps/plugin-opener';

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

/**
 * Leave a benchmark run active — the precondition for the mid-run guards.
 * `stop_benchmark` makes any prior state idle (idempotent: a no-op while
 * already idle), then the checkpointed Start path the UI drives: request arms
 * the gate (every demo scene declares a starting checkpoint), confirm starts
 * the run. Returns the state with the run live.
 */
async function ensureRunActive(): Promise<AppState> {
  await invoke()('stop_benchmark');
  await invoke()('select_scene', { index: 0 });
  await invoke()('request_start_benchmark');
  return invoke()('confirm_checkpoint');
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

  it('save_settings marks the pending rows into values, leaves pending equal to values, and notifies', async () => {
    await invoke()('set_setting_pending', { key: 'hdr', token: 'off' });
    const state = await invoke()('save_settings');
    // The staged edit lands in values. Pending is left as-is, so it still
    // equals values and the tab is not dirty — mirroring the backend, which
    // assigns settings_values = pending and leaves settings_pending untouched
    // (settings.rs). The demo used to reset pending to {}, which read as a
    // spurious dirty state on the next load.
    expect(state.settings.values.hdr).toBe('off');
    expect(state.settings.pending).toEqual(state.settings.values);
    // The notify names the layer in effect (CONFIG.runner = vodka → VODKA).
    expect(state.message?.text).toBe(
      'Saved. Changes marked “needs restart” apply next time VODKA launches.',
    );
    expect(state.message?.kind).toBe('Info');
  });

  it('save_settings applies the pending map wholesale — a key removed to Default drops out of values', async () => {
    // The backend writes the pending map wholesale (settings_values = pending,
    // settings.rs) and settings_ini::save removes the ini line for a managed key
    // absent from the map (settings_ini.rs:277-289). So a key removed from
    // pending (empty token = Default) is dropped from values on save — a merge
    // would leave the stale value behind. The demo used to merge, which hid this.
    // Stage a known key and save it, then remove it and save again.
    await invoke()('set_setting_pending', { key: 'gamma', token: '20' });
    let state = await invoke()('save_settings');
    expect(state.settings.values.gamma).toBe('20');

    // Empty token = Default: the key leaves pending, and the next save drops it
    // from values.
    await invoke()('set_setting_pending', { key: 'gamma', token: '' });
    state = await invoke()('save_settings');
    expect(state.settings.values.gamma).toBeUndefined();
  });

  it('registry_update_status starts inactive with nothing checked', async () => {
    // The demo starts with no applied override and no pending check — the
    // status card reads "Vendored registry" until a check + apply happens.
    const status = await demoInternals().invoke('registry_update_status');
    expect(status).toMatchObject({ active: false, source_url: null, fetched_at: null, check_pending: false });
  });

  it('apply_registry_update refuses without a prior check, same as the backend Err', async () => {
    // Backend: apply never re-fetches — it applies the cached check, so with
    // nothing checked it returns Err("Run \"Check for updates\" first…").
    // The demo throws the same text (rejected promise).
    await invoke()('stop_benchmark');
    await expect(invoke()('apply_registry_update')).rejects.toThrow(
      'Run "Check for updates" first — nothing has been reviewed for this runner yet.',
    );
  });

  it('check_registry_update caches the diff; apply activates the override and notifies', async () => {
    await invoke()('stop_benchmark');
    // The demo's check returns a canned diff (one added, one changed, one
    // removed) and caches it as the pending check.
    const check = await demoInternals().invoke('check_registry_update');
    expect(check).toMatchObject({
      source_url: 'https://raw.githubusercontent.com/skuza-oss/vodka/main/crates/larp-game/src/settings.rs',
      setting_count: 26,
    });
    expect((check as { diff: { added: unknown[]; changed: unknown[]; removed: unknown[] } }).diff.added).toHaveLength(1);
    expect((check as { diff: { changed: unknown[] } }).diff.changed).toHaveLength(1);
    expect((check as { diff: { removed: unknown[] } }).diff.removed).toHaveLength(1);

    // The status now reports a pending check.
    const pending = await demoInternals().invoke('registry_update_status');
    expect(pending).toMatchObject({ active: false, check_pending: true });

    // Apply: the override goes active, the pending check is consumed, and the
    // notify names the layer (CONFIG.runner = vodka → VODKA).
    const applied = await invoke()('apply_registry_update');
    expect(applied.message?.text).toBe(
      "Applied VODKA's updated registry — the editor now follows upstream.",
    );
    expect(applied.message?.kind).toBe('Info');

    const after = await demoInternals().invoke('registry_update_status');
    expect(after).toMatchObject({ active: true, check_pending: false });
    expect((after as { source_url: string | null }).source_url).toBe(
      'https://raw.githubusercontent.com/skuza-oss/vodka/main/crates/larp-game/src/settings.rs',
    );

    // Clean up: demo state is shared across tests.
    await invoke()('set_runner_pick', { runner: null });
    await invoke()('set_runner_pick', { runner: 'vodka' });
  });

  it('apply_registry_update is refused mid-run with the backend Err', async () => {
    // Backend: apply refuses while a benchmark or replay is running (the
    // registry swap would change the editor under a live run). Same Err text.
    await ensureRunActive();
    await expect(invoke()('apply_registry_update')).rejects.toThrow(
      'A benchmark or replay is running — apply the registry update once it finishes.',
    );
    await invoke()('stop_benchmark');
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

describe('demo handler guards — scenes & recording (commands.rs parity)', () => {
  it('save_scene refuses an empty name with the backend Err', async () => {
    // Backend: save_scene trims the name and returns
    // Err("Name it before saving.") before touching the pending macro. The
    // demo throws the same text (rejected promise); neither side records.
    // buildState hands back the live SCENES array, so capture the count
    // before the calls — a refused save must not add a scene.
    const beforeCount = (await invoke()('get_state')).scenes.length;
    await expect(invoke()('save_scene', { name: '' })).rejects.toThrow(
      'Name it before saving.',
    );
    await expect(invoke()('save_scene', { name: '   ' })).rejects.toThrow(
      'Name it before saving.',
    );
    const after = await invoke()('get_state');
    expect(after.scenes.length).toBe(beforeCount);
    expect(after.pending).toBeNull();
  });

  it('save_scene with no pending scene is a silent no-op', async () => {
    // Backend: with no pending macro the command returns early — no notify,
    // no scene added. The demo mirrors that: a named save just resolves.
    const before = await invoke()('get_state');
    expect(before.pending, 'expected no pending scene').toBeNull();
    const beforeCount = before.scenes.length;
    const state = await invoke()('save_scene', { name: 'Ghost Scene' });
    expect(state.scenes.length).toBe(beforeCount);
    expect(state.pending).toBeNull();
  });

  it('save_scene carries the bundled drafts into the saved scene', async () => {
    // Backend: save_scene REPLACES the pending's category/checkpoint/requires
    // with the args' drafts in one call (the blur-commit setters are gone), so
    // the saved scene holds exactly what the card showed. The demo mirrors
    // that: overwrite the pending's metadata from the args before unshifting.
    // buildState hands back the LIVE SCENES array, so capture the count as a
    // number before the save — the array's length mutates under `before`.
    const beforeCount = (await invoke()('get_state')).scenes.length;
    // Seed a pending scene to save through (the demo needs one to save).
    await invoke()('start_recording');
    await invoke()('stop_recording', { name: 'Draft Scene' });
    const pendingBefore = (await invoke()('get_state')).pending;
    expect(pendingBefore, 'expected a pending scene').not.toBeNull();
    const state = await invoke()('save_scene', {
      name: 'Draft Scene',
      category: 'Driving',
      checkpoint: 'Highway bookmark',
      requires: ['Kerosene'],
    });
    expect(state.scenes.length).toBe(beforeCount + 1);
    const saved = state.scenes[0];
    expect(saved.name).toBe('Draft Scene');
    expect(saved.category).toBe('Driving');
    expect(saved.starting_checkpoint).toBe('Highway bookmark');
    expect(saved.requires_mods).toEqual(['Kerosene']);
    expect(state.pending).toBeNull();
    // Backend: `save_scene` unconditionally best-effort captures the
    // creator's settings.ini picture at save time when a runner is in effect
    // (commands/scenes.rs). The demo always has a runner in effect
    // (RUNNER_INFO.auto), so every demo save carries one too.
    expect(saved.creator_settings).not.toBeNull();
    expect(saved.creator_settings?.runner).toBe('vodka');
    expect(saved.creator_settings?.values).toEqual((await invoke()('get_state')).settings.values);

    // Restore the seeded list — the saved scene was unshifted onto the front,
    // which would shift every later test's scene indices (the checkpoint tests
    // below pick scene 1 and expect the seed's captured-state layout).
    await invoke()('delete_scene', { index: 0 });
  });

  it('delete_scene ignores an out-of-range index', async () => {
    // Backend: `if index >= a.scenes.len() { return; }` — the demo guards the
    // same range, so a stale snapshot's index deletes nothing.
    const beforeCount = (await invoke()('get_state')).scenes.length;
    const state = await invoke()('delete_scene', { index: beforeCount + 5 });
    expect(state.scenes.length).toBe(beforeCount);
  });

  it('save_scene refuses a name that collides with an existing scene, same as the backend Err', async () => {
    // Backend (`scene_name_collision`, commands/scenes.rs): a name whose
    // sanitized file stem matches a DIFFERENT scene's file is refused (the
    // pending is kept so the user can rename and retry), while a same-name
    // re-save is allowed. The demo mirrors that as a collision on the
    // sanitized display name. "Downtown Drive" sanitizes to "Downtown_Drive",
    // so "Downtown_Drive" collides with it.
    const before = await invoke()('get_state');
    const [first] = before.scenes;
    expect(first, 'expected at least one seeded scene').toBeDefined();
    // Seed a pending scene to save through (the demo needs one to save).
    await invoke()('start_recording');
    await invoke()('stop_recording', { name: 'Draft Scene' });
    const beforeCount = (await invoke()('get_state')).scenes.length;
    await expect(
      invoke()('save_scene', { name: 'Downtown_Drive' }),
    ).rejects.toThrow(
      `A scene named "${first.name}" already exists — "Downtown_Drive" would replace it. Pick a different name.`,
    );
    const after = await invoke()('get_state');
    // No scene added, and the pending is KEPT (the user can rename and retry).
    expect(after.scenes.length).toBe(beforeCount);
    expect(after.pending).not.toBeNull();
  });

  it('save_scene allows a same-name re-save over its own scene', async () => {
    // Backend: the collision guard exempts a same-name re-save (the scene is
    // replacing itself, not a different one). The demo mirrors that: saving
    // "Downtown Drive" again does not collide with the existing "Downtown Drive".
    const before = await invoke()('get_state');
    const [first] = before.scenes;
    expect(first, 'expected at least one seeded scene').toBeDefined();
    await invoke()('start_recording');
    await invoke()('stop_recording', { name: 'Draft Scene' });
    const beforeCount = (await invoke()('get_state')).scenes.length;
    const state = await invoke()('save_scene', { name: first.name });
    // Resolves (no throw) and adds the scene — the same-name re-save is allowed.
    expect(state.scenes.length).toBe(beforeCount + 1);
    expect(state.scenes[0].name).toBe(first.name);
    // Restore the seeded list so later tests' indices stay stable.
    await invoke()('delete_scene', { index: 0 });
  });

  it('rename_scene refuses a name that already exists, same as the backend Err', async () => {
    // Backend (rename_scene_inner, scenes.rs): the destination file existing
    // is an Err("A scene named {new_name} already exists."), not a silent
    // overwrite — two scenes must never end up sharing a display name.
    const before = await invoke()('get_state');
    const [first, second] = before.scenes;
    expect(first, 'expected at least two seeded scenes').toBeDefined();
    expect(second, 'expected at least two seeded scenes').toBeDefined();
    await expect(
      invoke()('rename_scene', { oldName: second.name, newName: first.name }),
    ).rejects.toThrow(`A scene named ${first.name} already exists.`);
    const after = await invoke()('get_state');
    expect(after.scenes.map((s) => s.name)).toEqual(before.scenes.map((s) => s.name));
  });

  it('rename_scene refuses a no-op rename to its own current name, same as the backend Err', async () => {
    // Backend: the destination-file-exists check runs before the rename and
    // carries no exemption for the scene's own name — "renaming" a scene to
    // the name it already has collides with its own file on disk and errors
    // exactly like renaming it to a DIFFERENT scene's name would.
    const before = await invoke()('get_state');
    const [first] = before.scenes;
    expect(first, 'expected at least one seeded scene').toBeDefined();
    await expect(
      invoke()('rename_scene', { oldName: first.name, newName: first.name }),
    ).rejects.toThrow(`A scene named ${first.name} already exists.`);
    const after = await invoke()('get_state');
    expect(after.scenes.map((s) => s.name)).toEqual(before.scenes.map((s) => s.name));
  });

  it('rename_scene refuses a stale/unknown old name, same as the backend Err', async () => {
    // Backend: the old name not matching any scene (deleted elsewhere) is
    // Err("That scene is no longer in your scenes folder."), not a no-op.
    const before = await invoke()('get_state');
    await expect(
      invoke()('rename_scene', { oldName: 'Scene That Does Not Exist', newName: 'Whatever' }),
    ).rejects.toThrow('That scene is no longer in your scenes folder.');
    const after = await invoke()('get_state');
    expect(after.scenes.map((s) => s.name)).toEqual(before.scenes.map((s) => s.name));
  });

  it('start_recording refuses a second recording; stop_recording warns when nothing was captured', async () => {
    // Backend: start_recording warns (not Err) when a recording is already in
    // progress; stop_recording warns when the buffer is empty. Both texts
    // match exactly. The demo backdates the start (see start_recording) so an
    // immediate stop yields events; to exercise the empty-buffer warn the test
    // resets the recorded start to now, making the counter zero.
    const started = await invoke()('start_recording');
    expect(started.recording.active).toBe(true);

    const second = await invoke()('start_recording');
    expect(second.message?.text).toBe('A recording is already in progress — stop it first.');
    expect(second.message?.kind).toBe('Warn');
    expect(second.recording.active).toBe(true);

    // Reset the start to now so the one-event-per-second counter reads zero.
    const { demo } = await import('./demo/state');
    demo.recordingStartedAt = Date.now();

    const stopped = await invoke()('stop_recording');
    expect(stopped.message?.text).toBe(
      'No input was captured — make sure the game (or any window) had focus while recording.',
    );
    expect(stopped.message?.kind).toBe('Warn');
    expect(stopped.recording.active).toBe(false);
    expect(stopped.pending).toBeNull();
  });
});

describe('demo handler guards — run history (commands.rs parity)', () => {
  it('get_run_detail refuses an unknown/stale id with the backend Err', async () => {
    // Backend (get_run_detail_inner, runs.rs): a run not found by id is
    // Err("That run is no longer in History."), never a substitute run and
    // never the wrong (AppState) shape.
    await expect(invoke()('get_run_detail', { id: 'no-such-run' })).rejects.toThrow(
      'That run is no longer in History.',
    );
  });

  it('get_run_detail returns the matching run, not an unrelated one', async () => {
    const before = await invoke()('get_state');
    const target = before.history[before.history.length - 1];
    expect(target, 'expected at least one seeded run').toBeDefined();
    const demoInvoke = demoInternals().invoke;
    const detail = (await demoInvoke('get_run_detail', { id: target.id })) as { record: { id: string } };
    expect(detail.record.id).toBe(target.id);
  });

  it('delete_run notifies an error for an unknown id instead of a silent no-op', async () => {
    // Backend: `run_store.delete` fails to remove a folder that doesn't
    // exist, which the command surfaces via `a.notify(..., Error)` — not
    // nothing. History must also be unchanged.
    const before = await invoke()('get_state');
    const state = await invoke()('delete_run', { id: 'no-such-run' });
    expect(state.history.length).toBe(before.history.length);
    expect(state.message?.kind).toBe('Error');
  });
});

describe('demo handler guards — benchmark control (commands.rs parity)', () => {
  it('request_start_benchmark is refused mid-run with the backend warning', async () => {
    const state = await ensureRunActive();
    expect(state.run, 'expected an active run to guard against').not.toBeNull();

    // Backend: Plan::Busy — warn + Ok (not Err), and the gate stays disarmed.
    const refused = await invoke()('request_start_benchmark');
    expect(refused.message?.text).toBe(
      'A benchmark or replay is already running — let it finish first.',
    );
    expect(refused.message?.kind).toBe('Warn');
    expect(refused.checkpoint_pending).toBe(false);
    expect(refused.run).not.toBeNull();
  });

  it('request_start_benchmark warns when no scene is selected', async () => {
    // Backend: App::start_benchmark notifies "Pick a scene first…" when
    // selected_scene is None (or out of range) — warn + Ok, no run starts.
    await invoke()('stop_benchmark');
    await invoke()('select_scene', { index: null });
    const state = await invoke()('request_start_benchmark');
    expect(state.message?.text).toBe(
      "Pick a scene first (Scenes tab) — it's the scripted drive the benchmark replays.",
    );
    expect(state.message?.kind).toBe('Warn');
    expect(state.checkpoint_pending).toBe(false);
    expect(state.run).toBeNull();
  });

  it('confirm_checkpoint with a stale gate is a no-op', async () => {
    // Backend: `if !a.checkpoint_confirm_pending { return; }` — a stale or
    // double click must not start a benchmark on its own. The demo mirrors
    // that: cancel disarms the gate, and the confirm resolves without
    // starting anything.
    await invoke()('stop_benchmark');
    await invoke()('cancel_checkpoint');
    const state = await invoke()('confirm_checkpoint');
    expect(state.checkpoint_pending).toBe(false);
    expect(state.run).toBeNull();
  });

  it('confirm_checkpoint with an armed gate starts the run', async () => {
    // The checkpointed Start path: scene 1 carries no captured state, so the
    // gate is manual (no auto-apply, no settle window). Confirm starts the
    // run — the backend's `checkpoint_confirm_pending` arm.
    await invoke()('stop_benchmark');
    const before = await invoke()('get_state');
    const sceneName = before.scenes[1].name;
    await invoke()('select_scene', { index: 1 });

    const armed = await invoke()('request_start_benchmark');
    expect(armed.checkpoint_pending).toBe(true);
    expect(armed.auto_apply).toBeNull();
    expect(armed.checkpoint_settle_remaining_s).toBeNull();

    const started = await invoke()('confirm_checkpoint');
    expect(started.checkpoint_pending).toBe(false);
    expect(started.run?.scene_name).toBe(sceneName);
    expect(started.message?.text).toBe('Benchmark started.');
    expect(started.message?.kind).toBe('Info');

    // Leave the demo idle for the next test.
    await invoke()('stop_benchmark');
  });

  it('queue_reference_suite is refused mid-run with the backend Err', async () => {
    // Backend: queue_reference_suite returns Err mid-run — the gate is at
    // QUEUE time, because the suite's advance path bypasses the Start gate.
    // The demo throws the same text.
    await ensureRunActive();
    await expect(invoke()('queue_reference_suite')).rejects.toThrow(
      'A benchmark or replay is already running — let it finish first.',
    );
    const after = await invoke()('get_state');
    expect(after.suite.active).toBe(false);
  });

  it('queue_reference_suite queues the demo stand-in suite when idle', async () => {
    // KNOWN DIVERGENCE (deliberate curation, documented in demo.ts): the real
    // backend matches template names exactly and would refuse this demo's
    // templates; the demo queues the three scenes that stand in for them so
    // the suite is explorable end to end. The queue shape is demo-specific —
    // what's pinned here is the suite state the UI reads (active/remaining/
    // total) and that the first hop arms the checkpoint gate.
    await invoke()('stop_benchmark');
    const queued = await invoke()('queue_reference_suite');
    expect(queued.suite.active).toBe(true);
    expect(queued.suite.remaining).toBe(2);
    expect(queued.suite.total).toBe(3);
    // The first queued scene declares a checkpoint, so the hop arms the gate
    // instead of starting blind.
    expect(queued.checkpoint_pending).toBe(true);
    expect(queued.selected_scene).toBe(0);

    // Cancel leaves nothing armed.
    const cancelled = await invoke()('cancel_suite');
    expect(cancelled.suite.active).toBe(false);
    expect(cancelled.suite.remaining).toBe(0);
    expect(cancelled.checkpoint_pending).toBe(false);
  });

  it('queue_custom_suite queues an ordered (scene, repetitions) list and advances through it', async () => {
    await invoke()('stop_benchmark');
    const first = await invoke()('get_state');
    const sceneA = first.scenes[0].name;
    const sceneB = first.scenes[1].name;
    const queued = await invoke()('queue_custom_suite', {
      sceneNames: [sceneA, sceneB],
      repetitions: [2, 1],
    });
    expect(queued.suite.active).toBe(true);
    expect(queued.suite.total).toBe(3);
    expect(queued.suite.remaining).toBe(2);
    expect(queued.suite.suite_kind_label).toBe('Run queue');

    const cancelled = await invoke()('cancel_suite');
    expect(cancelled.suite.active).toBe(false);
    expect(cancelled.suite.suite_kind_label).toBe(null);
    expect(cancelled.checkpoint_pending).toBe(false);
  });

  it('queue_custom_suite rejects mismatched scene/repetition arrays and an empty queue', async () => {
    await invoke()('stop_benchmark');
    await expect(
      invoke()('queue_custom_suite', { sceneNames: ['A', 'B'], repetitions: [1] }),
    ).rejects.toThrow('Each queued scene needs exactly one repetition count.');
    await expect(invoke()('queue_custom_suite', { sceneNames: [], repetitions: [] })).rejects.toThrow(
      'The run queue is empty',
    );
  });

  it('set_benchmark_duration clamps both bounds and rejects non-finite values', async () => {
    // Backend: `seconds.clamp(1.0, 86400.0)` when finite, 120.0 otherwise —
    // `seconds.max(1.0)` alone would let infinity through, and a huge value
    // would overflow Duration::from_secs_f64. The demo mirrors both arms.
    // (Real IPC serializes args as JSON, so Infinity can't cross the wire in
    // the real app; the test passes it raw to pin the non-finite fallback the
    // backend code also carries.)
    await invoke()('stop_benchmark');
    expect(
      (await invoke()('set_benchmark_duration', { seconds: 0 })).config.benchmark_duration_s,
    ).toBe(1);
    expect(
      (await invoke()('set_benchmark_duration', { seconds: -5 })).config.benchmark_duration_s,
    ).toBe(1);
    expect(
      (await invoke()('set_benchmark_duration', { seconds: 999999 })).config.benchmark_duration_s,
    ).toBe(86400);
    expect(
      (await invoke()('set_benchmark_duration', { seconds: 45 })).config.benchmark_duration_s,
    ).toBe(45);
    expect(
      (await invoke()('set_benchmark_duration', { seconds: Infinity })).config.benchmark_duration_s,
    ).toBe(120);
    // Restore the default so the pump's natural-end target stays sane.
    expect(
      (await invoke()('set_benchmark_duration', { seconds: 120 })).config.benchmark_duration_s,
    ).toBe(120);
  });
});

describe('demo handler guards — A/B sessions (commands.rs parity)', () => {
  /** Create a two-arm Build-axis session on scene 0; returns its state. */
  async function createSession(): Promise<AppState> {
    return invoke()('create_ab_test', {
      sceneIndex: 0,
      axis: 'Build',
      arms: [
        { arm_id: 'baseline', label: 'Baseline' },
        { arm_id: 'tuned', label: 'Tuned' },
      ],
      controlArmId: 'baseline',
      repetitions: 2,
    });
  }

  it('create_ab_test refuses invalid input with the backend Errs', async () => {
    // Every refusal is an Err (rejected promise) — the backend validates at
    // the command boundary, and the demo mirrors each check.
    // buildState hands back the live ab_tests array, so capture the count
    // before the calls — a refused create must not add a session.
    const beforeCount = (await invoke()('get_state')).ab_tests.length;
    await expect(
      invoke()('create_ab_test', {
        sceneIndex: 99,
        axis: 'Build',
        arms: [{ arm_id: 'a', label: 'A' }],
        controlArmId: 'a',
        repetitions: 1,
      }),
    ).rejects.toThrow('Pick a scene to pin first — the session replays exactly this recording.');
    await expect(
      invoke()('create_ab_test', {
        sceneIndex: 0,
        axis: 'Build',
        arms: [],
        controlArmId: 'a',
        repetitions: 1,
      }),
    ).rejects.toThrow('An A/B session needs at least one option.');
    await expect(
      invoke()('create_ab_test', {
        sceneIndex: 0,
        axis: 'Build',
        arms: [{ arm_id: '  ', label: 'A' }],
        controlArmId: 'a',
        repetitions: 1,
      }),
    ).rejects.toThrow('Every option needs an id.');
    // KNOWN DIVERGENCE (message text): the backend formats validate_run_id's
    // per-case message (`Option id "a..b": run id may not be '.' or contain
    // '..'`); the demo collapses every rule into one summary. Same rejection,
    // different wording — the demo's text is pinned here.
    await expect(
      invoke()('create_ab_test', {
        sceneIndex: 0,
        axis: 'Build',
        arms: [{ arm_id: 'a..b', label: 'A' }],
        controlArmId: 'a',
        repetitions: 1,
      }),
    ).rejects.toThrow(
      'Option id "a..b": may not be \'.\' or contain \'..\', path separators, control characters, or a drive prefix.',
    );
    await expect(
      invoke()('create_ab_test', {
        sceneIndex: 0,
        axis: 'Build',
        arms: [
          { arm_id: 'a', label: 'A' },
          { arm_id: 'a', label: 'B' },
        ],
        controlArmId: 'a',
        repetitions: 1,
      }),
    ).rejects.toThrow('Option id "a" is used twice.');
    await expect(
      invoke()('create_ab_test', {
        sceneIndex: 0,
        axis: 'Build',
        arms: [{ arm_id: 'a', label: 'A' }],
        controlArmId: 'ghost',
        repetitions: 1,
      }),
    ).rejects.toThrow('The baseline must be one of the options.');
    // Nothing was created by the refused calls.
    const after = await invoke()('get_state');
    expect(after.ab_tests.length).toBe(beforeCount);
    expect(after.active_ab).toBeNull();
  });

  it('create_ab_test pins the scene, clamps repetitions, and auto-tags the control arm', async () => {
    const before = await invoke()('get_state');
    // Capture the count before creating: buildState hands back the live
    // ab_tests array, so `before.ab_tests` mutates with the demo state.
    const beforeCount = before.ab_tests.length;
    const scene = before.scenes[0];
    const state = await invoke()('create_ab_test', {
      sceneIndex: 0,
      axis: 'Build',
      arms: [
        { arm_id: 'baseline', label: '' }, // empty label falls back to the id
        { arm_id: 'tuned', label: 'Tuned' },
      ],
      controlArmId: 'baseline',
      repetitions: 99, // clamped to the backend's 1..20 range
      targetSetting: 'hdr', // ignored: only the Settings axis carries one
    });
    const test = state.ab_tests[0];
    expect(test.scene_name).toBe(scene.name);
    expect(test.scene_macro_hash).toBe(scene.content_hash);
    expect(test.arms).toEqual([
      { arm_id: 'baseline', label: 'baseline' },
      { arm_id: 'tuned', label: 'Tuned' },
    ]);
    expect(test.control_arm_id).toBe('baseline');
    expect(test.repetitions).toBe(20);
    expect(test.target_setting).toBeNull();
    expect(test.driver_version).toBe(before.driver_label);
    // Auto-tag: the next runs carry the control arm (backend parity).
    expect(state.active_ab).toEqual({ test_id: test.id, arm_id: 'baseline' });
    expect(state.message?.text).toBe(
      `A/B session created — pinned to "${scene.name}". Runs from now on are tagged with the baseline.`,
    );
    expect(state.message?.kind).toBe('Info');

    // Clean up: demo state is shared across tests.
    await invoke()('clear_active_ab');
    const deleted = await invoke()('delete_ab_test', { id: test.id });
    expect(deleted.ab_tests.length).toBe(beforeCount);
    expect(deleted.active_ab).toBeNull();
  });

  it('set_active_ab refuses unknown sessions and arms — demo rejects, backend notifies', async () => {
    // KNOWN DIVERGENCE (promise semantics): the backend's set_active_ab
    // notifies the error (MessageKind::Error) and returns Ok — the message
    // slot surfaces it as a toast. The demo throws instead, so the promise
    // rejects. The frontend's run() helper toasts either path, so the
    // user-visible text is the same; only the delivery channel differs.
    const created = await createSession();
    const id = created.ab_tests[0].id;
    await expect(
      invoke()('set_active_ab', { testId: 'no-such-session', armId: 'baseline' }),
    ).rejects.toThrow("A/B session no-such-session doesn't exist.");
    await expect(invoke()('set_active_ab', { testId: id, armId: 'ghost' })).rejects.toThrow(
      'Option "ghost" isn\'t part of that session.',
    );

    // Happy path: tag runs with a session arm (backend parity — same notify).
    const tagged = await invoke()('set_active_ab', { testId: id, armId: 'tuned' });
    expect(tagged.active_ab).toEqual({ test_id: id, arm_id: 'tuned' });
    expect(tagged.message?.text).toBe('Runs from now on are tagged with this A/B session.');
    expect(tagged.message?.kind).toBe('Info');

    const cleared = await invoke()('clear_active_ab');
    expect(cleared.active_ab).toBeNull();
    expect(cleared.message?.text).toBe("A/B tag cleared — runs won't be attributed.");

    // Clean up.
    await invoke()('delete_ab_test', { id });
  });

  it('ab_verdict refuses an unknown session with the backend Err', async () => {
    // Backend: ab_store.load(...).ok_or_else — an Err with the same text.
    // The demo throws the identical message (rejected promise).
    await expect(invoke()('ab_verdict', { testId: 'no-such-session' })).rejects.toThrow(
      "A/B session no-such-session doesn't exist.",
    );
  });

  it('run_ab_session queues the session\'s repetitions as a tracked suite', async () => {
    // Backend: run_ab_session_inner gates at QUEUE time (busy/replay,
    // checkpoint in flight, no active tag, missing session, suite active),
    // then queues the session's repetitions of its pinned scene back to back.
    // The demo mirrors each gate with the same Err text.
    await invoke()('stop_benchmark');

    // No active tag: the runs need an arm to be tagged with.
    await expect(invoke()('run_ab_session')).rejects.toThrow(
      'Pick an option first (A/B tab) — the runs are tagged with the arm you select.',
    );

    // Busy gate: a run in flight means the suite's first scene would start on
    // top of it. Same Err text as the backend.
    await ensureRunActive();
    await expect(invoke()('run_ab_session')).rejects.toThrow(
      'A benchmark or replay is already running — let it finish first.',
    );
    await invoke()('stop_benchmark');

    // Checkpoint gate: a scene still being set up must finish before a suite is
    // queued on top of it. KNOWN DIVERGENCE: the backend's gate fires during
    // the in-flight plugin round-trip (checkpoint_apply_in_flight /
    // pending_checkpoint_apply), which the demo can't represent (apply resolves
    // instantly) — the demo's pending gate stands in for it. Same Err text.
    await invoke()('select_scene', { index: 0 });
    await invoke()('request_start_benchmark'); // arms the pending gate
    await expect(invoke()('run_ab_session')).rejects.toThrow(
      'A checkpoint scene is still being set up — give it a moment, then try again.',
    );
    await invoke()('cancel_checkpoint'); // disarm

    // Happy path: create a session (auto-tags its control arm), queue its
    // repetitions. KNOWN DIVERGENCE (queue contents): the demo queues index-0
    // stand-ins for the pinned scene (documented in demo.ts) — what's pinned
    // here is the suite state the UI reads (active/remaining/total) and that
    // the first hop arms the checkpoint gate.
    const created = await createSession();
    const id = created.ab_tests[0].id;
    const queued = await invoke()('run_ab_session');
    expect(queued.suite.active).toBe(true);
    expect(queued.suite.total).toBe(2); // createSession's repetitions
    expect(queued.suite.remaining).toBe(1);
    // Scene 0 declares a checkpoint, so the first hop arms the gate instead
    // of starting blind.
    expect(queued.checkpoint_pending).toBe(true);
    expect(queued.selected_scene).toBe(0);

    // KNOWN DIVERGENCE (suite-active gate): unreachable via IPC in the demo —
    // every demo scene declares a checkpoint, so the suite's first hop always
    // arms the gate, and cancel_checkpoint mid-suite cancels the whole suite
    // (backend parity). The backend test covers that gate directly.

    // Cancel leaves nothing armed (and clears the A/B bookkeeping the
    // completion branch reads — not on the wire).
    const cancelled = await invoke()('cancel_suite');
    expect(cancelled.suite.active).toBe(false);
    expect(cancelled.suite.remaining).toBe(0);
    expect(cancelled.checkpoint_pending).toBe(false);

    // Clean up.
    await invoke()('clear_active_ab');
    await invoke()('delete_ab_test', { id });
  });
});

describe('demo handler guards — regression watch (commands.rs parity)', () => {
  /** The seeded history's newest run (scene 0, 1 h ago). */
  async function newestRunId(): Promise<string> {
    const state = await invoke()('get_state');
    return state.history[0].id;
  }

  it('set_baseline refuses an unknown run with the backend Err', async () => {
    // Backend: `guard.history.iter().find(...)` — a missing run is an Err
    // with the same text. The demo throws the identical message.
    await expect(invoke()('set_baseline', { runId: 'no-such-run', note: null })).rejects.toThrow(
      "Run no-such-run doesn't exist — pick a saved run to pin.",
    );
    const after = await invoke()('get_state');
    expect(after.watches.length).toBe(0);
  });

  it('set_baseline stamps the scene from the record, trims the note, and notifies', async () => {
    const runId = await newestRunId();
    const state = await invoke()('set_baseline', { runId, note: '  after driver 566.36  ' });
    const watch = state.watches[0];
    expect(watch.baseline_run_id).toBe(runId);
    expect(watch.scene_name).toBe('Downtown Drive');
    expect(watch.scene_macro_hash).toBe('9f2c7ab1d3e54068a1c9de7f0b2a4c6d');
    expect(watch.note).toBe('after driver 566.36');
    expect(state.message?.text).toBe(
      `Baseline pinned — "${watch.scene_name}" is now watched against run ${runId}.`,
    );
    expect(state.message?.kind).toBe('Info');
    // The drift verdict rides the snapshot: the seeded history holds two more
    // runs of the same scene, so the verdict has data but not enough for a
    // call yet (the 3-run floor).
    const drift = state.drift.find((d) => d.watch_id === watch.id);
    expect(drift?.call).toBe('InsufficientData');
    expect(drift?.baseline_avg_fps).toBeGreaterThan(0);
    expect(drift?.comparison_run_count).toBe(2);

    // Clean up: demo state is shared across tests.
    const deleted = await invoke()('delete_baseline', { id: watch.id });
    expect(deleted.watches.length).toBe(0);
  });

  it('set_baseline replaces an existing watch for the same scene (one watch per scene)', async () => {
    const runId = await newestRunId();
    await invoke()('set_baseline', { runId, note: 'first pin' });
    // Re-pin the same scene: the old watch is replaced, not stacked. KNOWN
    // DIVERGENCE (id): the id is a timestamp + slug (same shape as a run id),
    // so two pins of the same scene within the same second collide — the
    // backend's `make_watch_id` has the identical property. What's pinned here
    // is the replacement itself: one watch, the new note.
    const second = await invoke()('set_baseline', { runId, note: 'second pin' });
    expect(second.watches.length).toBe(1);
    expect(second.watches[0].note).toBe('second pin');
    expect(second.watches[0].baseline_run_id).toBe(runId);

    // Clean up.
    await invoke()('delete_baseline', { id: second.watches[0].id });
  });

  it('delete_baseline removes the watch and leaves runs untouched', async () => {
    const runId = await newestRunId();
    const pinned = await invoke()('set_baseline', { runId, note: null });
    const watchId = pinned.watches[0].id;
    const deleted = await invoke()('delete_baseline', { id: watchId });
    expect(deleted.watches.length).toBe(0);
    expect(deleted.drift.length).toBe(0);
    // Runs stay untouched — only the watch (and its verdict) goes away.
    expect(deleted.history.length).toBe(pinned.history.length);
    expect(deleted.message?.text).toBe(`Deleted watch ${watchId}.`);
    expect(deleted.message?.kind).toBe('Info');
  });
});

describe('demo unmatched commands — inert passthroughs are explicit, unknown commands throw', () => {
  it('plugin:opener|open_url resolves to AppState and changes nothing', async () => {
    // DonateLink.tsx (the donate button) fires openUrl(...) fire-and-forget.
    // The plugin-opener package invokes 'plugin:opener|open_url' through the
    // same __TAURI_INTERNALS__ the demo installs, and handleInvoke's explicit
    // passthrough case answers with the current AppState — resolving (never
    // rejecting) and mutating nothing. Pinned so the demo can't grow a
    // throwing stub for it and break the button in demo mode.
    const before = await invoke()('get_state');
    const result = await invoke()('plugin:opener|open_url', {
      url: 'https://buymeacoffee.com/kelbolive',
      with: undefined,
    });
    // The reply is an AppState snapshot, not undefined/null.
    expect(result).toMatchObject({ attached: true, frame_source: 'PresentMon' });

    // The real plugin path end to end: openUrl resolves to void.
    await expect(openUrl('https://buymeacoffee.com/kelbolive')).resolves.toBeUndefined();

    // Nothing about the demo state changed. buildState hands back live
    // references (SCENES, CONFIG, demo.abTests), so compare counts and
    // primitives — a whole-snapshot toEqual would compare a reference to
    // itself and pass even if the command had mutated state.
    const after = await invoke()('get_state');
    expect(after.selected_scene).toBe(before.selected_scene);
    expect(after.scenes.length).toBe(before.scenes.length);
    expect(after.ab_tests.length).toBe(before.ab_tests.length);
    expect(after.config.benchmark_duration_s).toBe(before.config.benchmark_duration_s);
  });

  it('install_companion_plugin is an explicit inert no-op returning AppState', async () => {
    // install_companion_plugin is a real backend command the demo doesn't
    // implement (noted at its plugin_status handler) — handled by an explicit
    // case: an inert mutation that answers with the snapshot.
    const result = await invoke()('install_companion_plugin');
    expect(result).toMatchObject({ attached: true, frame_source: 'PresentMon' });
  });

  it('install_all_companion_plugins is an explicit inert no-op returning AppState', async () => {
    // The bundle of the two per-plugin installs — equally unmirrored in the
    // demo (no plugin folders to write into). Explicit inert case, like its
    // single, so the "Install both" button resolves cleanly in demo mode.
    const result = await invoke()('install_all_companion_plugins');
    expect(result).toMatchObject({ attached: true, frame_source: 'PresentMon' });
  });

  it('kerosene_status mirrors the demo KeroseneStatus shape', async () => {
    // kerosene_status is a status query (not a mutation), so the demo mirrors
    // it with demo data — the complete-setup state (mod menu loaded, vehicle
    // spawning works) — instead of an inert passthrough. Pinned so the demo
    // can't drop the case and make the App-settings Kerosene card throw.
    const result = await invoke()('kerosene_status');
    expect(result).toMatchObject({
      installed: true,
      dll_installed: true,
      asi_path: 'C:\\Games\\OpenWorld\\mods\\Kerosene.asi',
    });
  });

  it('install_kerosene is an explicit inert no-op returning AppState', async () => {
    // The Kerosene mod-menu install — unmirrored in the demo (no layer folder
    // to write into; kerosene_status above already shows it installed).
    // Explicit inert case, like the companion-plugin installs, so the
    // "Install Kerosene" button resolves cleanly in demo mode.
    const result = await invoke()('install_kerosene');
    expect(result).toMatchObject({ attached: true, frame_source: 'PresentMon' });
  });

  it('presentmon_status mirrors the demo PresentMonStatus shape', async () => {
    // presentmon_status is a status query (not a mutation), so the demo
    // mirrors it with demo data — PresentMon already installed — instead of
    // an inert passthrough. Pinned so the demo can't drop the case and make
    // the App-settings PresentMon row throw.
    const result = await invoke()('presentmon_status');
    expect(result).toMatchObject({
      installed: true,
      exe_path: 'C:\\Program Files\\PresentMon\\PresentMon.exe',
    });
  });

  it('install_presentmon is an explicit inert no-op returning AppState', async () => {
    // The PresentMon install — unmirrored in the demo (no folder to write
    // into; presentmon_status above already shows it installed). Explicit
    // inert case, like the Kerosene install, so the "Install PresentMon"
    // button resolves cleanly in demo mode.
    const result = await invoke()('install_presentmon');
    expect(result).toMatchObject({ attached: true, frame_source: 'PresentMon' });
  });

  it('report_frontend_error resolves to null in demo (no backend to log to)', async () => {
    // The generated API wrapper reports every rejected command here,
    // fire-and-forget. The demo has no backend, so the case resolves with the
    // command's unit return (null) instead of throwing — the report must never
    // reject in demo, or every failed command would double-toast.
    const result = await invoke()('report_frontend_error', { command: 'x', message: 'y' });
    expect(result).toBeNull();
  });

  it('the ten commands the demo cannot simulate are inert passthroughs, not throws', async () => {
    // refresh_hardware re-probes hardware (the demo's list is static demo
    // data), install_reference_pack and install_route_pack write scene/route
    // files (the demo has no scenes dir), the six dialogs need a native file
    // picker a browser can't open, and cancel_relaunch escapes a relaunch the
    // demo never simulates (creator_relaunch is always null, so its banner
    // never shows). Each is an explicit inert case answering with the
    // snapshot, so the buttons resolve cleanly in demo mode instead of
    // throwing. Pinned so the demo can't drop them back to the throwing
    // default and break the buttons.
    const before = await invoke()('get_state');
    for (const cmd of [
      'refresh_hardware',
      'install_reference_pack',
      'install_route_pack',
      'import_run_dialog',
      'import_runs_folder_dialog',
      'export_all_csv_dialog',
      'export_error_log_dialog',
      'export_report_png_dialog',
      'export_report_html_dialog',
      'export_text_file_dialog',
      'cancel_relaunch',
    ]) {
      const result = await invoke()(cmd);
      expect(result).toMatchObject({ attached: true, frame_source: 'PresentMon' });
    }
    // Nothing mutated: buildState hands back live references (SCENES, CONFIG),
    // so compare counts and primitives — a whole-snapshot toEqual would
    // compare a reference to itself and pass even if a command had mutated.
    const after = await invoke()('get_state');
    expect(after.scenes.length).toBe(before.scenes.length);
    expect(after.config.benchmark_duration_s).toBe(before.config.benchmark_duration_s);
  });

  it('capture_scene_state mirrors the three single captures in one call', async () => {
    // Backend: capture_scene_state bundles position/weapon/vehicle; with both
    // plugin dirs unset the demo has no dirs either, so every part lands with
    // the singles' fixed demo values. The bundle must produce the same scene
    // state the three single captures would have produced.
    await invoke()('start_recording');
    await invoke()('stop_recording', { name: 'Capture Bundle Scene' });
    const state = await invoke()('capture_scene_state');
    expect(state.pending, 'expected a pending scene').not.toBeNull();
    expect(state.pending?.scene_state).toMatchObject({
      x: 1234.5,
      y: -2345.6,
      z: 12.3,
      heading: 1.57,
      weapon_hash: 2712847316,
      vehicle_model_key: '10887769197653048297',
      vehicle_name: null,
    });

    // Discard the pending so the next tests start from a clean slate.
    await invoke()('discard_pending');
  });

  it('an unmirrored command throws instead of silently succeeding', async () => {
    // The default branch rejects with a descriptive error, so a command the
    // demo doesn't mirror surfaces loudly (error toast) instead of looking
    // like success.
    await expect(invoke()('some_command_the_demo_does_not_mirror')).rejects.toThrow(
      "demo: unmirrored command 'some_command_the_demo_does_not_mirror'",
    );
  });
});