/**
 * The "create a new scene" entry point: 3 equally-weighted mode cards (drive
 * recording, freecam flythrough, generated orbit) replacing the old
 * layout — one primary "Start Recording" button plus two lower-prominence
 * "ghost" buttons buried in a bordered sub-row beneath it. Picking a card
 * reveals only that mode's own steps + real action button; the other two
 * stay out of the way instead of competing for attention.
 *
 * This only covers the "nothing started yet" state. The moment a timed
 * recording is active, this renders the compact recording bar instead (same
 * as before); the moment a pending scene exists (recording stopped, or a
 * freecam/orbit scene started), `Scenes.tsx` swaps this whole card out for
 * `PendingCard` — unchanged from before, see that file's gating.
 *
 * Icons are small inline SVGs (no icon-font/CDN dependency), matching the
 * precedent already set by hud.tsx's graphics-pill icons rather than adding
 * a new font-icon library to an app that otherwise self-hosts every asset.
 */
import { useState, type CSSProperties, type ReactElement } from 'react';
import type { RecordingStatus, TemplateRow } from '../../lib/api';
import { fmtClock } from '../../lib/format';
import { Dropdown, type DDOption } from '../../components/Dropdown';
import { Pill } from '../../components/Pill';
import { SettingsLink } from '../../components/SettingsLink';
import { FOCUS_CARDS, FOCUS_ROWS } from '../../lib/focus';
import mapPicture from '../../../../src-tauri/hud-assets/map.jpg';

type Mode = 'drive' | 'freecam' | 'orbit';

function SteeringWheelIcon() {
  return (
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" aria-hidden="true">
      <circle cx="12" cy="12" r="8.5" />
      <circle cx="12" cy="12" r="2.2" fill="currentColor" stroke="none" />
      <path d="M12 5.5v4.3M6.3 15.7l3.7-2.1M17.7 15.7l-3.7-2.1" strokeLinecap="round" />
    </svg>
  );
}

function CameraIcon() {
  return (
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" aria-hidden="true">
      <path d="M4 8.5h2.6l1-1.8h8.8l1 1.8H20a1 1 0 0 1 1 1V18a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V9.5a1 1 0 0 1 1-1Z" />
      <circle cx="12" cy="13" r="3.4" />
    </svg>
  );
}

function OrbitIcon() {
  return (
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" aria-hidden="true">
      <path d="M20 12a8 8 0 1 1-2.9-6.2" strokeLinecap="round" />
      <path d="M20 4.5V9h-4.5" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}

function HotkeyLegend(props: { keys: string[]; tail: string }) {
  if (props.keys.length === 0) return null;
  return (
    <div className="hotkey-line">
      {props.keys.map((k, i) => (
        <span key={`${i}:${k}`} style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
          {i > 0 && <span>+</span>}
          <kbd>{k}</kbd>
        </span>
      ))}
      <span>{props.tail}</span>
    </div>
  );
}

export function CreatePicker(props: {
  recording: RecordingStatus;
  hasKerosene: boolean;
  hasVicehook: boolean;
  overlayOn: boolean;
  onToggleOverlay: (on: boolean) => void;
  templateValue: string;
  templateOptions: DDOption[];
  onSelectTemplate: (index: number | null) => void;
  tpl: TemplateRow | null;
  hotkeys: string[];
  camWaypointHotkeys: string[];
  undoCamWaypointHotkeys: string[];
  busy: boolean;
  onStart: () => void;
  onStop: () => void;
  onStartFreecam: () => void;
  onPlan: () => void;
  /** `legMs` is `null` for the default pacing (3000 ms/leg, the backend's own
   * fallback) or an explicit duration in milliseconds, clamped server-side to
   * the same 500–30,000 ms range as a hand-edited waypoint's duration. */
  onGenerateOrbit: (legMs: number | null) => void;
}): ReactElement {
  const [mode, setMode] = useState<Mode>('drive');
  // The orbit pacing draft, in whole seconds as the person types it — `''`
  // means "untouched", which generates with the backend's default pacing
  // (`null`). Kept as a string so a half-cleared field doesn't snap to 0.
  const [orbitPacingS, setOrbitPacingS] = useState('');
  const { recording } = props;

  // While a timed recording is actually running, the picker gives way to the
  // same compact "recording in progress" bar this card has always shown —
  // the 3 modes are a pre-recording choice, not something to show mid-capture.
  if (recording.active) {
    return (
      <div className="card">
        <div className="row">
          <h3 className="m-0">Record a new scene</h3>
          <span className="spacer" />
          <span className="rec-hero recording">
            <span className="dot" />
            Recording… {fmtClock(recording.elapsed_s)}, {recording.event_count} events
          </span>
        </div>
        <div className="row mt-12">
          <span className="spacer" />
          <button type="button" className="btn danger" disabled={props.busy} onClick={props.onStop}>
            ■ Stop & Save
          </button>
        </div>
      </div>
    );
  }

  return (
    <div className="card sc-wrap">
      <div className="sc-title">Create a new scene</div>
      <p className="sc-sub">
        Pick how you want to build it — you can always make another scene the other way later.
      </p>

      {props.hasVicehook && (
        <label
          className="row"
          style={{ marginBottom: 12, gap: 8, cursor: 'pointer' }}
          title="A small on-screen readout of your current coordinates, from ViceBenchNatives — handy while walking/driving to a scene's start spot, whichever mode you pick below."
        >
          <input
            type="checkbox"
            checked={props.overlayOn}
            onChange={e => props.onToggleOverlay(e.target.checked)}
          />
          Show position overlay in-game
        </label>
      )}

      <button
        type="button"
        className="sc-map"
        style={{ '--map': `url(${mapPicture})` } as CSSProperties}
        onClick={props.onPlan}
      >
        <span>
          <h4>Plan it on the map</h4>
          <p>
            Click a route and have the game drive it, walk it or fly the camera along it. Nothing to record, and the
            game doesn’t have to be open.
          </p>
        </span>
        <span className="btn primary">Open the map</span>
      </button>

      <div className="sc-choices">
        <button
          type="button"
          className={mode === 'drive' ? 'sc-choice sel' : 'sc-choice'}
          onClick={() => setMode('drive')}
          aria-pressed={mode === 'drive'}
        >
          <span className="sc-icon"><SteeringWheelIcon /></span>
          <h4>Drive or walk it</h4>
          <p>
            Play normally — driving, walking, fighting — and it replays your exact input every
            time you benchmark.
          </p>
          <span className="sc-best">Best for: real gameplay scenes</span>
        </button>
        <button
          type="button"
          className={mode === 'freecam' ? 'sc-choice sel' : 'sc-choice'}
          onClick={() => setMode('freecam')}
          aria-pressed={mode === 'freecam'}
        >
          <span className="sc-icon"><CameraIcon /></span>
          <h4>Walk the camera through it</h4>
          <p>No driving skill needed — fly or walk to a few spots and mark each one as a camera stop.</p>
          <span className="sc-best">Best for: scenic flythroughs</span>
        </button>
        <button
          type="button"
          className={mode === 'orbit' ? 'sc-choice sel' : 'sc-choice'}
          onClick={() => setMode('orbit')}
          aria-pressed={mode === 'orbit'}
        >
          <span className="sc-icon"><OrbitIcon /></span>
          <h4>Orbit a spot</h4>
          <p>Stand anywhere and get a camera orbit of that spot, instantly. Nothing to place by hand.</p>
          <span className="sc-best">Best for: fastest setup</span>
        </button>
      </div>

      {mode === 'drive' && (
        <div className="sc-detail">
          <h5><SteeringWheelIcon />Drive or walk it</h5>
          <p className="desc m-0">
            Stage the scene first —{' '}
            {props.hasKerosene
              ? "open Kerosene's menu (F4 under VODKA, larp-more-better and LARPCity), spawn a vehicle, equip weapons, flip on god mode, then close the menu so none of that navigation is captured."
              : "spawn a vehicle, equip weapons, flip on god mode via your trainer's own menu, then close the menu so none of that navigation is captured."}
            {' '}Press <b>Start Recording</b>: every key
            press, mouse move and click from that point on is captured with its timing and
            replayed exactly the same way on every benchmark run, so repeated runs compare
            like for like.
          </p>
          <div className="cap-strip">
            <span className="cap-chip">Key Presses</span>
            <span className="cap-chip">Mouse Movement</span>
            <span className="cap-chip">Click Timing</span>
            <span className="meta-fine">
              captured with millisecond timing · replayed identically on every run
            </span>
          </div>
          {!props.hasKerosene && (
            <p className="sc-no-kerosene">
              Don't have Kerosene yet? It's what gives you that in-game spawn/god-mode menu —{' '}
              <SettingsLink card={FOCUS_CARDS.paths} row={FOCUS_ROWS.kerosene}>
                install it from App settings
              </SettingsLink>{' '}
              in one click, or use your own trainer's menu instead.
            </p>
          )}
          <div className="row mt-12">
            <label className="field">
              Start from template:
              <Dropdown
                value={props.templateValue}
                options={props.templateOptions}
                ariaLabel="Start from template"
                onChange={v => props.onSelectTemplate(v === '' ? null : Number(v))}
              />
            </label>
            <span className="spacer" />
            <button type="button" className="btn primary" disabled={props.busy} onClick={props.onStart}>
              ● Start Recording
            </button>
          </div>
          {props.tpl !== null && (
            <div
              style={{
                marginTop: 12,
                padding: '10px 12px',
                borderRadius: 'var(--radius-sm)',
                border: '1px solid color-mix(in srgb, var(--accent) 35%, transparent)',
                background: 'color-mix(in srgb, var(--accent) 7%, transparent)',
              }}
            >
              <p className="desc m-0">{props.tpl.targets}</p>
              <ol className="desc" style={{ margin: '8px 0 0', paddingLeft: 20 }}>
                {props.tpl.checklist.map((step, i) => (
                  <li key={`${i}:${step}`}>{step}</li>
                ))}
              </ol>
              {props.tpl.requires.length > 0 && (
                <div className="row" style={{ marginTop: 8, gap: 6 }}>
                  {props.tpl.requires.map((r, i) => (
                    <Pill key={`${i}:${r}`} tone="warn">Requires {r}</Pill>
                  ))}
                </div>
              )}
              <div className="meta-fine mt-8">
                Do the setup above first, then Start recording (or press the hotkey) and perform it.
              </div>
            </div>
          )}
          <HotkeyLegend keys={props.hotkeys} tail="start/stop from anywhere — no need to switch back to this window." />
        </div>
      )}

      {mode === 'freecam' && (
        <div className="sc-detail">
          <h5><CameraIcon />Walk the camera through it</h5>
          <ol className="steps">
            <li>Press <b>Start Freecam Scene</b> — your camera detaches so you can fly or walk freely, no vehicle needed.</li>
            <li>
              Fly or walk to the first spot you want the camera to stop at, then{' '}
              {props.camWaypointHotkeys.length > 0 ? (
                <>press <kbd>{props.camWaypointHotkeys.join(' + ')}</kbd></>
              ) : (
                'press the add-waypoint hotkey (set one in App settings)'
              )}{' '}or click <b>+ Add camera waypoint</b> in the app to mark it.
            </li>
            <li>
              Move to the next spot and add another waypoint. <b>The order you add them in is the
              order the camera flies on playback</b> — so just go stop to stop in the order you
              want to show them. Once you have at least two stops, you can type an exact travel
              time for the last leg, or nudge it, right in the waypoint editor.
            </li>
            <li>Done adding stops? Name the scene and press <b>Save Scene</b> — the same Save button every scene uses.</li>
          </ol>
          {props.undoCamWaypointHotkeys.length > 0 && (
            <p className="meta-fine m-0">
              Marked one in the wrong spot? Press{' '}
              <kbd>{props.undoCamWaypointHotkeys.join(' + ')}</kbd> to undo just the last stop,
              right away — no need to alt-tab out. To fix an earlier stop instead, open the stop
              list below the button in the app and remove or reorder it there.
            </p>
          )}
          <div className="row mt-12">
            <span className="spacer" />
            <button
              type="button"
              className="btn primary"
              disabled={props.busy || !props.hasVicehook}
              title={
                props.hasVicehook
                  ? 'Fly or walk to a spot, then mark it as a camera stop — no timed input recorded, just an ordered list of places the camera glides between on playback.'
                  : 'Needs the ViceBenchNatives plugin dir — set it in App settings → Paths.'
              }
              onClick={props.onStartFreecam}
            >
              ◆ Start Freecam Scene
            </button>
          </div>
          {!props.hasVicehook && (
            <p className="meta-fine mt-8">
              Needs the ViceBenchNatives plugin dir —{' '}
              <SettingsLink card={FOCUS_CARDS.paths} row={FOCUS_ROWS.natives}>
                set it in App settings
              </SettingsLink>
              .
            </p>
          )}
          <HotkeyLegend
            keys={props.camWaypointHotkeys}
            tail={`adds a stop${props.undoCamWaypointHotkeys.length > 0 ? `, ${props.undoCamWaypointHotkeys.join('+')} undoes the last one` : ''} — both work from anywhere, both configurable in App settings.`}
          />
        </div>
      )}

      {mode === 'orbit' && (
        <div className="sc-detail">
          <h5><OrbitIcon />Orbit a spot</h5>
          <ol className="steps">
            <li>Stand or park wherever you want to show off.</li>
            <li>Press <b>Generate Orbit Here</b> — that's it, the camera circles your position and looks at it.</li>
            <li>
              Preview it, name it and save it. The stops can be changed first, like any camera
              route's. If the spot isn't right, generate it again from a better one.
            </li>
          </ol>
          <div className="row mt-12">
            <label className="field">
              Pacing
              <span style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                <input
                  type="number"
                  min={0.5}
                  max={30}
                  step={0.5}
                  placeholder="3.0"
                  value={orbitPacingS}
                  style={{ width: 70, minWidth: 0 }}
                  title="How long each step of the orbit takes to glide through, in seconds — leave blank for the default (3.0 s/stop). Clamped to 0.5–30 s."
                  onChange={e => setOrbitPacingS(e.target.value)}
                />
                <span className="muted">s / stop</span>
              </span>
            </label>
            <span className="spacer" />
            <button
              type="button"
              className="btn primary"
              disabled={props.busy || !props.hasVicehook}
              title={
                props.hasVicehook
                  ? "Builds a 12-stop camera orbit around where you're standing."
                  : 'Needs the ViceBenchNatives plugin dir — set it in App settings → Paths.'
              }
              onClick={() => {
                const raw = orbitPacingS.trim();
                const legMs = raw === '' ? null : Math.round(Number(raw) * 1000);
                props.onGenerateOrbit(legMs !== null && Number.isFinite(legMs) ? legMs : null);
              }}
            >
              ↻ Generate Orbit Here
            </button>
          </div>
          {!props.hasVicehook && (
            <p className="meta-fine mt-8">
              Needs the ViceBenchNatives plugin dir —{' '}
              <SettingsLink card={FOCUS_CARDS.paths} row={FOCUS_ROWS.natives}>
                set it in App settings
              </SettingsLink>
              .
            </p>
          )}
        </div>
      )}
    </div>
  );
}
