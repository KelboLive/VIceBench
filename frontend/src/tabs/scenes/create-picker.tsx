/**
 * The "create a new scene" entry point. A route planned on the map is the way
 * most scenes are made, so it comes first and biggest. Making one by hand
 * (recording yourself, placing camera stops, an orbit) is the other way:
 * picking one of the three shows its own steps and its button.
 *
 * While a recording runs this is the compact recording bar instead, and once
 * there's a pending scene `Scenes.tsx` shows `PendingCard` in its place.
 */
import { useState, type CSSProperties, type ReactElement } from 'react';
import type { RecordingStatus, TemplateRow } from '../../lib/api';
import { fmtClock } from '../../lib/format';
import { Dropdown, type DDOption } from '../../components/Dropdown';
import { PluginLink } from '../../components/PluginLink';
import { pluginNamed } from '../../lib/plugins';
import { Pill } from '../../components/Pill';
import type { Kind } from './planner/geo';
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
  templateValue: string;
  templateOptions: DDOption[];
  onSelectTemplate: (index: number | null) => void;
  tpl: TemplateRow | null;
  hotkeys: string[];
  /** What opens VIceBench's menu in the game. */
  menuKey: string | null;
  camWaypointHotkeys: string[];
  undoCamWaypointHotkeys: string[];
  busy: boolean;
  onStart: () => void;
  onStop: () => void;
  onStartFreecam: () => void;
  /** Opens the map, for this kind of route. */
  onPlan: (kind: Kind) => void;
  /** `legMs` is `null` for the default pacing (3000 ms/leg, the backend's own
   * fallback) or an explicit duration in milliseconds, clamped server-side to
   * the same 500–30,000 ms range as a hand-edited waypoint's duration. */
  onGenerateOrbit: (legMs: number | null) => void;
}): ReactElement {
  const [mode, setMode] = useState<Mode | null>(null);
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
      <section className="sc-map" style={{ '--map': `url(${mapPicture})` } as CSSProperties}>
        <h3>Plan a route on the map</h3>
        <p>
          Click where it goes, and the game does the rest: it drives the streets, walks them, or flies the camera like
          a drone. The game doesn’t have to be open.
        </p>
        <div className="sc-kinds">
          <button type="button" className="btn primary" onClick={() => props.onPlan('Drive')}>
            Plan a drive
          </button>
          <button type="button" className="btn" onClick={() => props.onPlan('Fly')}>
            Plan a flight
          </button>
          <button type="button" className="btn" onClick={() => props.onPlan('Walk')}>
            Plan a walk
          </button>
        </div>
        {props.hasVicehook && props.menuKey !== null && (
          <small>
            In the game: press <kbd>{props.menuKey}</kbd>, then Record, Plan a route.
          </small>
        )}
      </section>

      <div className="sc-title">Or make your own by hand</div>
      <div className="sc-choices">
        <button
          type="button"
          className={mode === 'drive' ? 'sc-choice sel' : 'sc-choice'}
          onClick={() => setMode('drive')}
          aria-pressed={mode === 'drive'}
        >
          <span className="sc-icon"><SteeringWheelIcon /></span>
          <h4>Record yourself</h4>
          <p>Drive, walk or fight. Every benchmark replays exactly what you did.</p>
        </button>
        <button
          type="button"
          className={mode === 'freecam' ? 'sc-choice sel' : 'sc-choice'}
          onClick={() => setMode('freecam')}
          aria-pressed={mode === 'freecam'}
        >
          <span className="sc-icon"><CameraIcon /></span>
          <h4>Place camera stops</h4>
          <p>Fly the camera through the game yourself and add a stop at every view you want.</p>
        </button>
        <button
          type="button"
          className={mode === 'orbit' ? 'sc-choice sel' : 'sc-choice'}
          onClick={() => setMode('orbit')}
          aria-pressed={mode === 'orbit'}
        >
          <span className="sc-icon"><OrbitIcon /></span>
          <h4>Orbit a spot</h4>
          <p>Stand anywhere and the camera circles that spot.</p>
        </button>
      </div>

      {mode === 'drive' && (
        <div className="sc-detail">
          <h5><SteeringWheelIcon />Record yourself</h5>
          <ol className="steps">
            <li>
              {props.hasVicehook && props.menuKey !== null ? (
                <>In the game, press <kbd>{props.menuKey}</kbd> and set your car, weapons and weather under Setup.</>
              ) : (
                <>In the game, get into place with the car and weapons you want.</>
              )}
            </li>
            <li>
              Press{' '}
              {props.hotkeys.length > 0 ? <kbd>{props.hotkeys.join(' + ')}</kbd> : <b>Start Recording</b>} and play.
            </li>
            <li>
              Press {props.hotkeys.length > 0 ? <>it again</> : <b>Stop</b>} when you're done, and give the scene a
              name. Every benchmark replays it key for key.
            </li>
          </ol>
          {!props.hasVicehook ? (
            <p className="meta-fine mt-8">
              Setting up from a menu in the game needs the VIceBench plugin.{' '}
              <PluginLink plugin="plugin-natives">Install it</PluginLink>
            </p>
          ) : (
            !props.hasKerosene && (
              <p className="meta-fine mt-8">
                Spawning a car needs Kerosene. <PluginLink plugin="plugin-kerosene">Install it</PluginLink>
              </p>
            )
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
                  {props.tpl.requires.map((r, i) => {
                    const plugin = pluginNamed(r);
                    const have = plugin === 'plugin-kerosene' && props.hasKerosene;
                    return plugin === null || have ? (
                      <Pill key={`${i}:${r}`}>Uses {r}</Pill>
                    ) : (
                      <PluginLink key={`${i}:${r}`} plugin={plugin} pill>
                        Requires {r} · Install
                      </PluginLink>
                    );
                  })}
                </div>
              )}
              <div className="meta-fine mt-8">
                Do the setup above first, then Start recording (or press the hotkey) and perform it.
              </div>
            </div>
          )}
        </div>
      )}

      {mode === 'freecam' && (
        <div className="sc-detail">
          <h5><CameraIcon />Place camera stops</h5>
          <ol className="steps">
            <li>
              Press <b>Start a camera route</b>. In the game the camera leaves you: <kbd>W</kbd> <kbd>A</kbd> <kbd>S</kbd>{' '}
              <kbd>D</kbd> fly it and the mouse looks around.
            </li>
            <li>
              Fly to the first view you want, then{' '}
              {props.camWaypointHotkeys.length > 0 ? (
                <>press <kbd>{props.camWaypointHotkeys.join(' + ')}</kbd></>
              ) : (
                'press the add-waypoint hotkey (set one in App settings)'
              )}{' '}or click <b>+ Add camera waypoint</b> in the app to mark it.
            </li>
            <li>
              Do the same at the next one. <b>The camera flies them in the order you add them.</b> How long it takes
              between two can be changed any time.
            </li>
            <li>Preview it, then name it and save.</li>
          </ol>
          {props.undoCamWaypointHotkeys.length > 0 && (
            <p className="meta-fine m-0">
              One in the wrong place? <kbd>{props.undoCamWaypointHotkeys.join(' + ')}</kbd> takes the last one back,
              without leaving the game. Earlier ones can be moved or removed in the list of stops here.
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
                  ? 'Then fly to each view in the game and add a stop there.'
                  : 'Needs the VIceBench plugin.'
              }
              onClick={props.onStartFreecam}
            >
              Start a camera route
            </button>
          </div>
          {!props.hasVicehook && (
            <p className="meta-fine mt-8">
              Needs the VIceBench plugin. <PluginLink plugin="plugin-natives">Install it</PluginLink>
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
                  : 'Needs the VIceBench plugin.'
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
              Needs the VIceBench plugin. <PluginLink plugin="plugin-natives">Install it</PluginLink>
            </p>
          )}
        </div>
      )}
    </div>
  );
}
