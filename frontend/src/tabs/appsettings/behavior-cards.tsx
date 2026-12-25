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
import { DragHandleIcon } from '../scenes/icons';
import { FOCUS_CARDS, FOCUS_PLUGIN_ROWS } from '../../lib/focus';
import { HotkeyRow, LabelRow, NumberRow } from './rows';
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
  // Every plugin can be there without the part that loads them.
  const keroseneWorks = keroseneStatus?.installed === true && keroseneStatus.dll_installed;
  const allInPlace =
    keroseneWorks &&
    pluginStatus !== null &&
    [pluginStatus.natives, pluginStatus.control].every(p => p.installed && p.verified !== false);
  const nothingToDo = allInPlace && presentMonStatus?.installed === true;
  const [details, setDetails] = useState(false);
  const showEach = details || !nothingToDo;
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
              data-install-all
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

      {nothingToDo && (
        <button type="button" className="settings-link" aria-expanded={details} onClick={() => setDetails(d => !d)}>
          {details ? 'Hide each one' : 'Show each one'}
        </button>
      )}

      {showEach && PLUGIN_ROWS.map(row => {
        const status = pluginStatus === null ? undefined : pluginStatus[row.id];
        const gameDirKnown = pluginStatus !== null && pluginStatus.game_dir !== null;
        // In place, but not the build this version works with: from before an
        // update, or damaged. The same download puts either right.
        const outdated = status?.installed === true && status.verified === false;
        return (
          <div className="kv as-row" key={row.id} data-focus-row={FOCUS_PLUGIN_ROWS[row.id]}>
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

      {showEach && <>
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
            ) : keroseneWorks ? (
              <Pill tone="good" className="status-chip">
                <CheckIcon />
                Installed
              </Pill>
            ) : keroseneStatus.mods_dir !== null ? (
              <Pill tone="warn">{keroseneStatus.installed ? 'Loader Missing' : 'Not Installed'}</Pill>
            ) : (
              <Pill tone="warn">Game Folder Not Found</Pill>
            )}
            {!keroseneWorks && keroseneStatus?.mods_dir !== null && (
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
          Spawns vehicles. By other people; VIceBench downloads it, checks that it's the real one
          and puts it with the game. Its loader is what makes the game load every plugin here.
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
          Times every single frame. By Intel; VIceBench downloads it, checks that it's the real one
          and keeps it next to itself.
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
      </>}
    </div>
  );
}

/** The run-defaults card: the knobs that change what a run DOES day to day —
 * duration, looping and the checkpoint gate. Split out
 * of the old frame-timing grab-bag so daily use stays a short card and the
 * tuning knobs live under "Frame timing and stutters". */
export function RunDefaultsCard(props: {
  draft: AppConfig;
  patch: (partial: Partial<AppConfig>) => void;
  buildLabel: string;
  onBuildLabel: (label: string) => void;
  driverLabel: string;
  onDriverLabel: (label: string) => void;
}): ReactElement {
  const { draft, patch } = props;
  return (
    <div className="card">
      <h3 className="with-icon">
        <SlidersIcon />
        Every benchmark
      </h3>
      <NumberRow
        label="Length"
        about="How long a benchmark takes. Also on the Dashboard."
        value={Math.min(60, Math.max(1, Math.round(draft.benchmark_duration_s / 60)))}
        min={1}
        max={60}
        step={1}
        suffix="min"
        onInput={v => patch({ benchmark_duration_s: v * 60 })}
      />
      <div className="kv as-row">
        <span className="key">Repeat short scenes</span>
        <span className="val">
          <input
            type="checkbox"
            aria-label="Repeat short scenes"
            checked={draft.loop_scene_to_fill_duration}
            onChange={e => patch({ loop_scene_to_fill_duration: e.target.checked })}
          />
        </span>
        <span className="about">
          From the start, until the time is up.
        </span>
      </div>
      <div className="kv as-row">
        <span className="key">Start without asking “In position?”</span>
        <span className="val">
          <input
            type="checkbox"
            aria-label="Start without asking “In position?”"
            checked={draft.auto_confirm_checkpoint}
            onChange={e => patch({ auto_confirm_checkpoint: e.target.checked })}
          />
        </span>
        <span className="about">
          Moves you to where the scene starts and begins by itself. Off: you say when you're ready.
        </span>
      </div>
      <NumberRow
        label="Camera smoothing"
        about="Lower glides more, higher keeps closer to the stops. A scene can have its own."
        value={draft.freecam_ease}
        min={0.02}
        max={0.6}
        step={0.02}
        suffix=""
        onInput={v => patch({ freecam_ease: v })}
      />
      <LabelRow
        label="Build"
        about="Kept with every run, to tell versions apart later."
        value={props.buildLabel}
        placeholder="e.g. 1.0.2.1"
        onCommit={props.onBuildLabel}
      />
      <LabelRow
        label="Driver"
        about="Kept with every run. Read from your graphics card; change it only if that’s wrong."
        value={props.driverLabel}
        placeholder="e.g. 581.29"
        onCommit={props.onDriverLabel}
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
  /** Where PresentMon is, when it's installed. */
  presentMonPath: string | null;
  adapterOptions: DDOption[];
}): ReactElement {
  const { draft, patch, frameSource, presentMonPath, adapterOptions } = props;
  // Purely presentational disclosure state — the draft lives in the tab, so
  // collapsing never loses an edit.
  const [open, setOpen] = useState(false);
  return (
    <Disclosure
      title="Frame timing and stutters"
      icon={<GaugeIcon />}
      collapsed={!open}
      onToggle={() => setOpen(v => !v)}
      variant="nested"
    >
      <p className="desc" style={{ margin: '4px 0 10px' }}>
        How frames are timed, what counts as a stutter, and how long to wait before measuring. The
        defaults suit most PCs.
      </p>
      <div className="kv as-row">
        <span className="key">Frame times from</span>
        <span className="val">
          <Dropdown
            value={frameSource}
            options={[
              { value: 'PresentMon', label: 'PresentMon (every frame)' },
              { value: 'WindowCaption', label: 'Window title (coarse)' },
            ]}
            ariaLabel="Frame times from"
            onChange={v => {
              patch(
                v === 'WindowCaption'
                  ? { window_title_only: true }
                  : { window_title_only: false, presentmon_exe: draft.presentmon_exe ?? presentMonPath },
              );
            }}
          />
        </span>
        <span className="about">
          {draft.window_title_only || draft.presentmon_exe !== null || presentMonPath !== null
            ? 'PresentMon times every frame. The window title gives an average about once a second.'
            : 'PresentMon times every frame. Install it under Companion plugins to use it; until then the window title is used.'}
        </span>
      </div>
      <NumberRow
        label="A stutter is"
        about="A frame that takes this many times as long as the ones around it."
        value={draft.hitch_multiplier}
        min={1.1}
        max={10}
        step={0.1}
        suffix="× as long"
        onInput={v => patch({ hitch_multiplier: v })}
      />
      <NumberRow
        label="But never below"
        about="A frame quicker than this is never called a stutter."
        value={draft.hitch_floor_ms}
        min={1}
        max={200}
        step={0.5}
        suffix="ms"
        onInput={v => patch({ hitch_floor_ms: v })}
      />
      <NumberRow
        label="Wait before replaying"
        about="After you press Start, before the scene begins."
        value={draft.pre_roll_s}
        min={0}
        max={30}
        step={0.5}
        suffix="s"
        onInput={v => patch({ pre_roll_s: v })}
      />
      <NumberRow
        label="Wait at the starting spot"
        about="After moving you to where the scene starts, so the world has loaded before anything is measured. 0 doesn't wait."
        value={draft.checkpoint_settle_s}
        min={0}
        max={60}
        step={0.5}
        suffix="s"
        onInput={v => patch({ checkpoint_settle_s: v })}
      />
      <NumberRow
        label="Wait after launching the game"
        about="When Start had to launch the game first, which then needs longer to load. 0 doesn't wait."
        value={draft.cold_launch_settle_s}
        min={0}
        max={60}
        step={0.5}
        suffix="s"
        onInput={v => patch({ cold_launch_settle_s: v })}
      />
      <NumberRow
        label="Shorten pauses to"
        about="When you do nothing for longer than this while recording. 0 keeps pauses as they are."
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
            ? 'Which graphics card’s memory use is shown and recorded. Auto-detect takes the one with the most.'
            : 'Which graphics card’s memory use is shown and recorded.'}
        </span>
      </div>
    </Disclosure>
  );
}

/** Every hotkey in one place, in the order they're met. */
const HOTKEYS = [
  { key: 'game_menu_hotkey', label: 'In-game menu', about: "Opens VIceBench's menu in the game. During a recording it stops the recording. F1 to F12 belong to the game's layers and Kerosene." },
  { key: 'recording_hotkey', label: 'Record a scene', about: 'Starts and stops a recording.' },
  { key: 'cam_waypoint_hotkey', label: 'Add a camera stop', about: 'While you build a camera flight: marks the spot where you are.' },
  { key: 'undo_cam_waypoint_hotkey', label: 'Undo the last stop', about: 'Takes away the camera stop you added last.' },
  { key: 'cam_waypoint_leg_increase_hotkey', label: 'Slower last leg', about: 'Gives the flight to the last stop more time.' },
  { key: 'cam_waypoint_leg_decrease_hotkey', label: 'Faster last leg', about: 'Gives the flight to the last stop less time.' },
  { key: 'hud_hotkey', label: 'Show the HUD', about: 'Shows or hides the overlay.' },
  { key: 'freecam_overlay_detail_hotkey', label: 'HUD Freecam details', about: "Switches the overlay's Freecam tile between one line and everything." },
] as const;

export function HotkeysCard(props: {
  draft: AppConfig;
  patch: (partial: Partial<AppConfig>) => void;
}): ReactElement {
  const { draft, patch } = props;
  const used = (key: (typeof HOTKEYS)[number]['key']) => (draft[key] ?? '').trim();
  return (
    <div className="card">
      <h3 className="with-icon">
        <SlidersIcon />
        Hotkeys
      </h3>
      <p className="desc mb-10">
        They work from inside the game. Click one, then press the key you want. They never end up in a
        recording.
      </p>
      {HOTKEYS.map(({ key, label, about }) => (
        <HotkeyRow
          key={key}
          label={label}
          about={about}
          value={used(key)}
          clash={
            used(key) === ''
              ? null
              : (HOTKEYS.find(other => other.key !== key && used(other.key) === used(key))?.label ?? null)
          }
          onInput={v => patch({ [key]: v })}
        />
      ))}
    </div>
  );
}

/** The HUD-overlay card: corner, opacity, scale, the stat-tile arrangement and
 * nothing else.  */
export function HudCard(props: {
  draft: AppConfig;
  patch: (partial: Partial<AppConfig>) => void;
  /** To another place in the arrangement. */
  moveTile: (from: number, to: number) => void;
  setTileVisible: (id: HudTileId, visible: boolean) => void;
}): ReactElement {
  const { draft, patch, moveTile, setTileVisible } = props;
  const [dragged, setDragged] = useState<number | null>(null);
  const [over, setOver] = useState<number | null>(null);
  return (
    <div className="card">
      <h3 className="with-icon">
        <MonitorIcon />
        HUD in the game
      </h3>
      <div className="kv as-row">
        <span className="key">Corner</span>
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
        <span className="about">Of the screen.</span>
      </div>
      <NumberRow
        label="Opacity"
        about="Lower shows more of the game through it."
        value={draft.hud.opacity}
        min={0.2}
        max={1}
        step={0.05}
        suffix="×"
        onInput={v => patch({ hud: { ...draft.hud, opacity: v } })}
      />
      <NumberRow
        label="Size"
        about="With its text."
        value={draft.hud.scale}
        min={0.5}
        max={2}
        step={0.1}
        suffix="×"
        onInput={v => patch({ hud: { ...draft.hud, scale: v } })}
      />
      <div className="kv as-row">
        <span className="key">Upscaler and frame generation</span>
        <span className="val">
          <input
            type="checkbox"
            aria-label="Show the graphics pills"
            checked={draft.hud.show_graphics}
            onChange={e => patch({ hud: { ...draft.hud, show_graphics: e.target.checked } })}
          />
        </span>
        <span className="about">
          What the game was started with, above the numbers.
        </span>
      </div>
      <p className="meta-fine hud-tiles-about">
        What it shows. Drag them into the order you want; FPS is always the big number on top.
      </p>
      <div className="hud-tiles">
      {draft.hud.tiles.map((tile, i) => {
        const meta = HUD_TILE_META[tile.id];
        return (
          <div
            className={over === i && dragged !== null && dragged !== i ? 'kv as-row hud-tile drop-here' : 'kv as-row hud-tile'}
            key={tile.id}
            title={meta.about}
            onDragOver={e => {
              if (dragged === null) return;
              e.preventDefault();
              setOver(i);
            }}
            onDrop={e => {
              e.preventDefault();
              if (dragged !== null) moveTile(dragged, i);
              setDragged(null);
              setOver(null);
            }}
          >
            <span className="key tile-key">
              <button
                type="button"
                className="tile-grip"
                draggable
                aria-label={`Move ${meta.label}: drag it, or use the up and down arrow keys`}
                title="Drag to move"
                onDragStart={e => {
                  e.dataTransfer.effectAllowed = 'move';
                  e.dataTransfer.setData('text/plain', tile.id);
                  const row = e.currentTarget.closest('.as-row');
                  if (row !== null) e.dataTransfer.setDragImage?.(row, 20, 20);
                  setDragged(i);
                }}
                onDragEnd={() => {
                  setDragged(null);
                  setOver(null);
                }}
                onKeyDown={e => {
                  const step = e.key === 'ArrowUp' ? -1 : e.key === 'ArrowDown' ? 1 : 0;
                  if (step === 0) return;
                  e.preventDefault();
                  moveTile(i, i + step);
                  // It keeps the focus at its new place.
                  const grip = e.currentTarget;
                  window.setTimeout(() => grip.focus(), 0);
                }}
              >
                <DragHandleIcon />
              </button>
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
              </span>
            </span>
          </div>
        );
      })}
      </div>
    </div>
  );
}