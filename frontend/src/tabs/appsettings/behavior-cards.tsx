/**
 * The App settings cards that describe HOW it runs and HOW it looks: the
 * companion-plugin / Kerosene install card, the frame-timing & run-defaults
 * card, and the HUD-overlay card. Split out of `AppSettings.tsx` so the tab file
 * owns the draft/save state and each card owns its own layout.
 *
 * Every card is pure presentational — it receives the data and the callbacks it
 * needs as props and renders the same markup the monolith produced, so the DOM
 * (and the `.kv` rows the tests query) is unchanged.
 */
import { useState, type ReactElement } from 'react';
import type {
  AppConfig,
  CompanionPluginStatus,
  FrameSourceKind,
  HudCorner,
  HudTileId,
  KeroseneStatus,
  PresentMonStatus,
} from '../../lib/api';
import { Dropdown, type DDOption } from '../../components/Dropdown';
import { Pill } from '../../components/Pill';
import { SettingsLink } from '../../components/SettingsLink';
import { FOCUS_CARDS, FOCUS_PLUGIN_ROWS } from '../../lib/focus';
import { NumberRow, TextRow } from './rows';
import { Disclosure } from '../../components/Disclosure';
import { HUD_TILE_META, PLUGIN_ROWS } from './meta';
import { CheckIcon, GaugeIcon, MonitorIcon, PlugIcon, SlidersIcon } from './icons';

/** The companion-plugins + Kerosene install card. Not part of the draft: the
 * statuses are local-only and the install commands fill the plugin-dir fields
 * into the draft on the backend (mirrored by the parent after a successful call). */
export function PluginsCard(props: {
  pluginStatus: CompanionPluginStatus | null;
  /** The status fetch failed — render an error state + Retry instead of a
   * permanent "Checking…". */
  pluginStatusFailed: boolean;
  keroseneStatus: KeroseneStatus | null;
  keroseneStatusFailed: boolean;
  presentMonStatus: PresentMonStatus | null;
  presentMonStatusFailed: boolean;
  installing: 'natives' | 'control' | 'all' | null;
  installingKerosene: boolean;
  installingPresentMon: boolean;
  /** An install is waiting for the game to close. */
  setupWaiting: boolean;
  busy: boolean;
  onInstallPlugin: (plugin: 'natives' | 'control') => void;
  onInstallAll: () => void;
  onInstallKerosene: () => void;
  onInstallPresentMon: () => void;
  onRetryPluginStatus: () => void;
  onRetryKeroseneStatus: () => void;
  onRetryPresentMonStatus: () => void;
}): ReactElement {
  const {
    pluginStatus,
    pluginStatusFailed,
    keroseneStatus,
    keroseneStatusFailed,
    presentMonStatus,
    presentMonStatusFailed,
    installing,
    installingKerosene,
    installingPresentMon,
    busy,
  } = props;
  const allInPlace =
    keroseneStatus?.installed === true &&
    pluginStatus !== null &&
    [pluginStatus.natives, pluginStatus.control].every(p => p.installed && p.verified !== false);
  return (
    <div className="card" data-focus-card={FOCUS_CARDS.plugins}>
      <h3 className="with-icon">
        <PlugIcon />
        Companion plugins
      </h3>
      <p className="desc mb-12">
        What VIceBench uses inside the game: the menu, teleporting, driving and scenes. One click
        puts it all in the right folder.
      </p>

      <div className="kv as-row">
        <span className="key">Game folder</span>
        <span className="val">
          {pluginStatus === null ? (
            pluginStatusFailed ? (
              <span className="muted">Couldn't check</span>
            ) : (
              <span className="muted">…</span>
            )
          ) : pluginStatus.game_dir !== null ? (
            <span className="mono group-sub">{pluginStatus.game_dir}</span>
          ) : (
            <span className="muted">Not found</span>
          )}
        </span>
        <span className="about">
          {pluginStatus === null
            ? pluginStatusFailed
              ? 'The status check failed — retry below.'
              : 'Checking…'
            : pluginStatus.game_dir !== null
              ? pluginStatus.game_dir_source === 'running process'
                ? 'Found via the running game process.'
                : pluginStatus.game_dir_source === 'launcher config'
                  ? "Found via the layer's launcher config."
                  : "Found via the layer's install folder."
              : <>Still looking. Start the game and it’s found right away, or choose its folder in <SettingsLink card={FOCUS_CARDS.paths}>Paths</SettingsLink>.</>}
        </span>
      </div>

      {pluginStatusFailed && (
        <div className="kv as-row">
          <span className="key" />
          <span className="val">
            <button type="button" className="btn small" disabled={busy} onClick={props.onRetryPluginStatus}>
              Retry
            </button>
          </span>
          <span className="about">The plugin status check failed. Retry to re-run it.</span>
        </div>
      )}

      <div className="kv as-row">
        <span className="key">Set up the game</span>
        <span className="val">
          {props.setupWaiting ? (
            <Pill tone="warn">Waiting For The Game To Close</Pill>
          ) : allInPlace ? (
            <Pill tone="good" className="status-chip">
              <CheckIcon />
              All Set
            </Pill>
          ) : (
            <button
              type="button"
              className="btn"
              disabled={busy || installing !== null || pluginStatus?.game_dir === null}
              onClick={props.onInstallAll}
            >
              {installing === 'all' ? 'Installing…' : 'Install everything'}
            </button>
          )}
        </span>
        <span className="about">
          {props.setupWaiting
            ? 'The game is using some of these files. Close it, and the install finishes by itself.'
            : 'Installs Kerosene and both plugins, whichever are missing or out of date. What’s already in place stays.'}
        </span>
      </div>

      {PLUGIN_ROWS.map(row => {
        const status = pluginStatus === null ? undefined : pluginStatus[row.id];
        const gameDirKnown = pluginStatus !== null && pluginStatus.game_dir !== null;
        // In place, but not the build this version works with: from before an
        // update, or damaged. The same download puts either right.
        const outdated = status?.installed === true && status.verified === false;
        return (
          <div className="kv as-row" key={row.id}>
            <span className="key">{row.name}</span>
            <span className="val">
              <span className="row">
                {status === undefined ? (
                  pluginStatusFailed ? (
                    <Pill tone="bad">Check Failed</Pill>
                  ) : (
                    <Pill>Checking…</Pill>
                  )
                ) : outdated ? (
                  <Pill tone="warn">Needs Updating</Pill>
                ) : status.installed ? (
                  <Pill tone="good" className="status-chip">
                    <CheckIcon />
                    Installed
                  </Pill>
                ) : gameDirKnown ? (
                  <Pill tone="warn">Not Installed</Pill>
                ) : (
                  <Pill tone="warn">Game Folder Not Found</Pill>
                )}
                {(!status?.installed || outdated) && gameDirKnown && (
                  <button
                    type="button"
                    className="btn small"
                    disabled={busy || installing !== null}
                    onClick={() => props.onInstallPlugin(row.id)}
                  >
                    {installing === row.id ? 'Installing…' : outdated ? 'Update' : 'Download & Install'}
                  </button>
                )}
              </span>
            </span>
            <span className="about">
              {row.blurb}
              {outdated && (
                <span style={{ display: 'block', marginTop: 4 }}>
                  This one isn't the build this version of VIceBench works with. Close the game, update
                  it, then start the game again.
                </span>
              )}
              {status?.asi_path ? (
                <span className="meta-fine" style={{ display: 'block', marginTop: 4 }}>
                  {status.asi_path}
                </span>
              ) : null}
            </span>
          </div>
        );
      })}

      <div className="kv as-row" data-focus-row={FOCUS_PLUGIN_ROWS.kerosene}>
        <span className="key">Kerosene</span>
        <span className="val">
          <span className="row">
            {keroseneStatus === null ? (
              keroseneStatusFailed ? (
                <Pill tone="bad">Check Failed</Pill>
              ) : (
                <Pill>Checking…</Pill>
              )
            ) : keroseneStatus.installed ? (
              <Pill tone="good" className="status-chip">
                <CheckIcon />
                Installed
              </Pill>
            ) : keroseneStatus.mods_dir !== null ? (
              <Pill tone="warn">Not Installed</Pill>
            ) : (
              <Pill tone="warn">Game Folder Not Found</Pill>
            )}
            {!keroseneStatus?.installed && keroseneStatus?.mods_dir !== null && (
              <button
                type="button"
                className="btn small"
                disabled={busy || installing !== null || installingKerosene}
                onClick={props.onInstallKerosene}
              >
                {installingKerosene ? 'Installing…' : 'Download & Install'}
              </button>
            )}
          </span>
        </span>
        <span className="about">
          The third-party mod loader vehicle spawning rides on (F4 menu). VIceBench
          downloads the pinned release, verifies its SHA-256, and installs it beside
          the game — no browsing, no manual copying.
          {keroseneStatus?.asi_path ? (
            <span className="meta-fine" style={{ display: 'block', marginTop: 4 }}>
              {keroseneStatus.asi_path}
            </span>
          ) : null}
          {keroseneStatusFailed && (
            <button
              type="button"
              className="btn small"
              style={{ display: 'block', marginTop: 6 }}
              disabled={busy}
              onClick={props.onRetryKeroseneStatus}
            >
              Retry
            </button>
          )}
        </span>
      </div>

      <div className="kv as-row" data-focus-row={FOCUS_PLUGIN_ROWS.presentmon}>
        <span className="key">PresentMon</span>
        <span className="val">
          <span className="row">
            {presentMonStatus === null ? (
              presentMonStatusFailed ? (
                <Pill tone="bad">Check Failed</Pill>
              ) : (
                <Pill>Checking…</Pill>
              )
            ) : presentMonStatus.installed ? (
              <Pill tone="good" className="status-chip">
                <CheckIcon />
                Installed
              </Pill>
            ) : (
              <Pill tone="warn">Not Installed</Pill>
            )}
            {!presentMonStatus?.installed && (
              <button
                type="button"
                className="btn small"
                disabled={busy || installing !== null || installingPresentMon}
                onClick={props.onInstallPresentMon}
              >
                {installingPresentMon ? 'Installing…' : 'Download & Install'}
              </button>
            )}
          </span>
        </span>
        <span className="about">
          High-resolution per-present frame timing. VIceBench downloads Intel's
          pinned PresentMon release, verifies its SHA-256, and installs it beside
          itself — no browsing, no manual copying.
          {presentMonStatus?.exe_path ? (
            <span className="meta-fine" style={{ display: 'block', marginTop: 4 }}>
              {presentMonStatus.exe_path}
            </span>
          ) : null}
          {presentMonStatusFailed && (
            <button
              type="button"
              className="btn small"
              style={{ display: 'block', marginTop: 6 }}
              disabled={busy}
              onClick={props.onRetryPresentMonStatus}
            >
              Retry
            </button>
          )}
        </span>
      </div>
    </div>
  );
}

/** The run-defaults card: the knobs that change what a run DOES day to day —
 * duration, looping, the checkpoint gate and the recording hotkey. Split out
 * of the old frame-timing grab-bag so daily use stays a short card and the
 * tuning knobs live under "Frame timing & hitches". */
export function RunDefaultsCard(props: {
  draft: AppConfig;
  patch: (partial: Partial<AppConfig>) => void;
}): ReactElement {
  const { draft, patch } = props;
  return (
    <div className="card">
      <h3 className="with-icon">
        <SlidersIcon />
        Run defaults
      </h3>
      <p className="desc mb-10">
        How every run behaves by default. The Dashboard can override the
        duration per run; the rest applies to all runs.
      </p>
      <NumberRow
        label="Benchmark duration"
        about="How long a run lasts by default (also editable per run on the Dashboard)."
        value={Math.min(60, Math.max(1, Math.round(draft.benchmark_duration_s / 60)))}
        min={1}
        max={60}
        step={1}
        suffix="min"
        onInput={v => patch({ benchmark_duration_s: v * 60 })}
      />
      <div className="kv as-row">
        <span className="key">Loop the scene to fill the duration</span>
        <span className="val">
          <input
            type="checkbox"
            aria-label="Loop the scene to fill the duration"
            checked={draft.loop_scene_to_fill_duration}
            onChange={e => patch({ loop_scene_to_fill_duration: e.target.checked })}
          />
        </span>
        <span className="about">
          If the recorded scene is shorter than the duration, repeat it from the start until the duration is reached.
        </span>
      </div>
      <div className="kv as-row">
        <span className="key">Auto-confirm checkpoint</span>
        <span className="val">
          <input
            type="checkbox"
            aria-label="Auto-confirm checkpoint"
            checked={draft.auto_confirm_checkpoint}
            onChange={e => patch({ auto_confirm_checkpoint: e.target.checked })}
          />
        </span>
        <span className="about">
          When on, a scene's starting state is applied and the run starts on its own after the
          settle wait in Frame timing — no “in position?” confirm. When off, you confirm each scene
          yourself before it starts.
        </span>
      </div>
      <div className="kv as-row">
        <span className="key">Auto-apply additive registry updates</span>
        <span className="val">
          <input
            type="checkbox"
            aria-label="Auto-apply additive registry updates"
            checked={draft.auto_apply_additive}
            onChange={e => patch({ auto_apply_additive: e.target.checked })}
          />
        </span>
        <span className="about">
          When on, the background freshness check applies a built-in layer's upstream registry
          automatically when the update is purely additive — only brand-new settings, nothing
          removed, changed, or renamed. Anything else (a removal, a changed value, a rename) still
          waits for your review under Game settings, and runtime-registered layers are never
          auto-applied. When off, every update waits for review.
        </span>
      </div>
      <TextRow
        label="Recording hotkey"
        about="Starts or stops a Scenes recording from anywhere, without switching focus. Clear the box to disable it."
        value={draft.recording_hotkey ?? ''}
        placeholder="e.g. Slash"
        onInput={v => patch({ recording_hotkey: v })}
      />
    </div>
  );
}

/** The frame-timing & hitches card: the measurement knobs (frame source, hitch
 * thresholds, pre-roll, settle, idle trim, VRAM adapter). Collapsed by default
 * — these are tuning values set once, and the Dashboard metabar already shows
 * which frame source is in effect. */
export function FrameTimingCard(props: {
  draft: AppConfig;
  patch: (partial: Partial<AppConfig>) => void;
  frameSource: FrameSourceKind;
  adapterOptions: DDOption[];
}): ReactElement {
  const { draft, patch, frameSource, adapterOptions } = props;
  // Purely presentational disclosure state — the draft lives in the tab, so
  // collapsing never loses an edit.
  const [open, setOpen] = useState(false);
  return (
    <Disclosure
      title="Frame timing & hitches"
      icon={<GaugeIcon />}
      collapsed={!open}
      onToggle={() => setOpen(v => !v)}
      variant="nested"
    >
      <p className="desc" style={{ margin: '4px 0 10px' }}>
        Measurement tuning — set once, rarely revisited. The Dashboard's
        hardware metabar shows which frame source is in effect.
      </p>
      <div className="kv as-row">
        <span className="key">Frame source</span>
        <span className="val">
          <Dropdown
            value={frameSource}
            options={[
              { value: 'PresentMon', label: 'PresentMon (per-present)' },
              { value: 'WindowCaption', label: 'Window caption (coarse)' },
            ]}
            ariaLabel="Frame source"
            onChange={v => {
              if (v === 'WindowCaption') patch({ presentmon_exe: null });
            }}
          />
        </span>
        <span className="about">
          How frame times are captured. PresentMon needs its executable set in Paths (Advanced); without it, the window caption is used.
        </span>
      </div>
      <NumberRow
        label="Hitch multiplier"
        about="A frame this many times the rolling median frame time counts as a hitch."
        value={draft.hitch_multiplier}
        min={1.1}
        max={10}
        step={0.1}
        suffix="× Median"
        onInput={v => patch({ hitch_multiplier: v })}
      />
      <NumberRow
        label="Hitch floor"
        about="A frame is never called a hitch if it's faster than this, however it compares to recent frames."
        value={draft.hitch_floor_ms}
        min={1}
        max={200}
        step={0.5}
        suffix="ms"
        onInput={v => patch({ hitch_floor_ms: v })}
      />
      <NumberRow
        label="Pre-roll"
        about="Pause after Start benchmark, before the recorded scene begins replaying — time to let the game load."
        value={draft.pre_roll_s}
        min={0}
        max={30}
        step={0.5}
        suffix="s"
        onInput={v => patch({ pre_roll_s: v })}
      />
      <NumberRow
        label="Checkpoint settle"
        about="After a checkpoint's starting state is applied automatically, wait this long before the measured run starts on its own — lets the world stream in around the teleport so it isn't scored. 0 starts right away."
        value={draft.checkpoint_settle_s}
        min={0}
        max={60}
        step={0.5}
        suffix="s"
        onInput={v => patch({ checkpoint_settle_s: v })}
      />
      <NumberRow
        label="Cold-launch settle"
        about="When Start launches the game itself (nothing was running), wait this long after it's detected before the measured run starts — a cold boot's shader/asset/engine init needs more settling than a checkpoint teleport does. 0 starts right away."
        value={draft.cold_launch_settle_s}
        min={0}
        max={60}
        step={0.5}
        suffix="s"
        onInput={v => patch({ cold_launch_settle_s: v })}
      />
      <NumberRow
        label="Mid-recording idle trim"
        about="Collapses any single input-idle gap longer than this during a recording. 0 disables it."
        value={draft.mid_recording_idle_trim_s}
        min={0}
        max={30}
        step={0.5}
        suffix="s"
        onInput={v => patch({ mid_recording_idle_trim_s: v })}
      />
      <div className="kv as-row">
        <span className="key">GPU for VRAM readings</span>
        <span className="val">
          <Dropdown
            value={draft.auto_detect_vram_adapter ? '' : String(draft.vram_adapter_index)}
            options={adapterOptions}
            ariaLabel="GPU for VRAM readings"
            onChange={v =>
              patch(
                v === ''
                  ? { auto_detect_vram_adapter: true, vram_adapter_index: 0 }
                  : { vram_adapter_index: Number(v), auto_detect_vram_adapter: false },
              )
            }
          />
        </span>
        <span className="about">
          {draft.auto_detect_vram_adapter
            ? 'Which graphics adapter’s memory use is shown and recorded. Auto-picks the adapter with the most VRAM at the next launch — choosing one here turns that off.'
            : 'Which graphics adapter’s memory use is shown and recorded. Auto-pick is off — this adapter stays pinned across restarts. Pick "Auto-detect" to turn it back on.'}
        </span>
      </div>
    </Disclosure>
  );
}

/** The HUD-overlay card: corner, opacity, scale, the stat-tile arrangement and
 * the toggle hotkey. All draft-side; nothing is sent until "Save App Settings". */
export function HudCard(props: {
  draft: AppConfig;
  patch: (partial: Partial<AppConfig>) => void;
  moveTile: (index: number, delta: number) => void;
  setTileVisible: (id: HudTileId, visible: boolean) => void;
}): ReactElement {
  const { draft, patch, moveTile, setTileVisible } = props;
  return (
    <div className="card">
      <h3 className="with-icon">
        <MonitorIcon />
        HUD overlay
      </h3>
      <p className="desc mb-12">
        The always-on-top overlay's appearance. Changes apply live when the overlay is open, and
        stick for the next time it opens.
      </p>
      <div className="kv as-row">
        <span className="key">Screen corner</span>
        <span className="val">
          <Dropdown
            value={draft.hud.corner}
            options={[
              { value: 'TopLeft', label: 'Top-left' },
              { value: 'TopRight', label: 'Top-right' },
              { value: 'BottomLeft', label: 'Bottom-left' },
              { value: 'BottomRight', label: 'Bottom-right' },
            ]}
            ariaLabel="Screen corner"
            onChange={v => patch({ hud: { ...draft.hud, corner: v as HudCorner } })}
          />
        </span>
        <span className="about">Where the overlay sits, keeping a small margin from the edge.</span>
      </div>
      <NumberRow
        label="Opacity"
        about="How see-through the overlay is — the game shows through it."
        value={draft.hud.opacity}
        min={0.2}
        max={1}
        step={0.05}
        suffix="×"
        onInput={v => patch({ hud: { ...draft.hud, opacity: v } })}
      />
      <NumberRow
        label="Scale"
        about="How large the overlay is, including its text."
        value={draft.hud.scale}
        min={0.5}
        max={2}
        step={0.1}
        suffix="×"
        onInput={v => patch({ hud: { ...draft.hud, scale: v } })}
      />
      <div className="kv as-row">
        <span className="key">Graphics pills</span>
        <span className="val">
          <input
            type="checkbox"
            aria-label="Show the graphics pills"
            checked={draft.hud.show_graphics}
            onChange={e => patch({ hud: { ...draft.hud, show_graphics: e.target.checked } })}
          />
        </span>
        <span className="about">
          Show the two pills above the tiles — the upscaler and its mode, and frame generation and its
          generator — reflecting what the game is configured to launch with.
        </span>
      </div>
      <p className="meta-fine" style={{ margin: '10px 0 6px' }}>
        Stat tiles — shown in this order, top to bottom. FPS is the headline above the graph,
        not a grid row.
      </p>
      {draft.hud.tiles.map((tile, i) => {
        const meta = HUD_TILE_META[tile.id];
        return (
          <div className="kv as-row" key={tile.id}>
            <span className="key">
              <Pill tone={tile.visible ? 'good' : 'default'}>{tile.visible ? 'Shown' : 'Hidden'}</Pill>
              {meta.label}
            </span>
            <span className="val">
              <span className="row">
                <input
                  type="checkbox"
                  aria-label={`Show the ${meta.label} tile`}
                  checked={tile.visible}
                  onChange={e => setTileVisible(tile.id, e.target.checked)}
                />
                <button
                  type="button"
                  className="btn small ghost"
                  disabled={i === 0}
                  aria-label={`Move ${meta.label} up`}
                  onClick={() => moveTile(i, -1)}
                >
                  ↑
                </button>
                <button
                  type="button"
                  className="btn small ghost"
                  disabled={i === draft.hud.tiles.length - 1}
                  aria-label={`Move ${meta.label} down`}
                  onClick={() => moveTile(i, 1)}
                >
                  ↓
                </button>
              </span>
            </span>
            <span className="about">{meta.about}</span>
          </div>
        );
      })}
      <TextRow
        label="HUD toggle hotkey"
        about="Shows or hides the overlay from anywhere, without switching focus. The press is swallowed — never recorded into a scene. Clear the box to disable it."
        value={draft.hud_hotkey ?? ''}
        placeholder="e.g. F9"
        onInput={v => patch({ hud_hotkey: v })}
      />
      <TextRow
        label="In-game menu key"
        about="Opens VIceBench's own menu inside the game: record, build camera routes, travel and set up a scene without leaving it. Pressed during a recording, it stops the recording. The function keys are all used by the game's layers and by Kerosene (F11 is its Noclip), so pick another. Clear the box for no menu."
        value={draft.game_menu_hotkey ?? ''}
        placeholder="e.g. BackSlash"
        onInput={v => patch({ game_menu_hotkey: v })}
      />
      <TextRow
        label="Camera waypoint hotkey"
        about="While a freecam flythrough is being authored (Scenes tab), adds a camera waypoint at your current spot without switching focus — so you can walk or drive to each stop and tap one key, instead of alt-tabbing back to click a button every time. The press is swallowed — never recorded into a scene. Clear the box to disable it."
        value={draft.cam_waypoint_hotkey ?? ''}
        placeholder="e.g. Dot"
        onInput={v => patch({ cam_waypoint_hotkey: v })}
      />
      <TextRow
        label="Undo waypoint hotkey"
        about="Removes the most recently added camera waypoint without switching focus — for correcting a stop captured in the wrong spot without opening the app. Always targets the last stop added; to remove or reorder a specific stop instead, use the list in the pending scene's card. The press is swallowed — never recorded into a scene. Clear the box to disable it."
        value={draft.undo_cam_waypoint_hotkey ?? ''}
        placeholder="e.g. End"
        onInput={v => patch({ undo_cam_waypoint_hotkey: v })}
      />
      <TextRow
        label="Lengthen last leg hotkey"
        about="While authoring a freecam flythrough, nudges the last stop's own travel time longer without switching focus — the in-game counterpart to the duration field in the pending scene's card. The press is swallowed — never recorded into a scene. Clear the box to disable it."
        value={draft.cam_waypoint_leg_increase_hotkey ?? ''}
        placeholder="e.g. PageUp"
        onInput={v => patch({ cam_waypoint_leg_increase_hotkey: v })}
      />
      <TextRow
        label="Shorten last leg hotkey"
        about="The decrease counterpart to the hotkey above — nudges the last stop's own travel time shorter. The press is swallowed — never recorded into a scene. Clear the box to disable it."
        value={draft.cam_waypoint_leg_decrease_hotkey ?? ''}
        placeholder="e.g. PageDown"
        onInput={v => patch({ cam_waypoint_leg_decrease_hotkey: v })}
      />
      <TextRow
        label="Freecam overlay detail hotkey"
        about="Expands or collapses the HUD overlay's Freecam tile between a compact one-line status and a fuller view (ease value, full hotkey legend). A display toggle only — it doesn't change anything about how the flythrough is authored. Clear the box to disable it."
        value={draft.freecam_overlay_detail_hotkey ?? ''}
        placeholder="e.g. Delete"
        onInput={v => patch({ freecam_overlay_detail_hotkey: v })}
      />
      <NumberRow
        label="Freecam ease"
        about="How quickly the camera eases toward each waypoint: lower is smoother but laggier, higher is snappier and closer to stepping between stops. This is the app-wide default — a scene can set its own override when it's saved, which takes precedence over this."
        value={draft.freecam_ease}
        min={0.02}
        max={0.6}
        step={0.02}
        suffix="×"
        onInput={v => patch({ freecam_ease: v })}
      />
    </div>
  );
}