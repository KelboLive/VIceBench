/**
 * The "Record a new scene" card: the record hero, the staging blurb, the
 * captured-capabilities strip, the plugin position-overlay toggle, the
 * template picker + Start/Stop control, the selected template's checklist and
 * the global hotkey line. Split out of `Scenes.tsx` so the tab file owns the
 * recording state and the card owns its own layout; pure presentational, every
 * action arrives as a callback prop.
 */
import type { ReactElement } from 'react';
import type { RecordingStatus, TemplateRow } from '../../lib/api';
import { fmtClock } from '../../lib/format';
import { Dropdown, type DDOption } from '../../components/Dropdown';
import { Pill } from '../../components/Pill';

export function RecordCard(props: {
  recording: RecordingStatus;
  /** Kerosene addon dir is set — the staging blurb points at its menu. */
  hasKerosene: boolean;
  /** ViceBenchNatives plugin dir is set — shows the position-overlay toggle. */
  hasVicehook: boolean;
  /** Whether the in-game position overlay is on. */
  overlayOn: boolean;
  onToggleOverlay: (on: boolean) => void;
  /** The whole record row is hidden while a pending scene is edited (unless
   * still recording) — the pending editor replaces it. */
  showRecordRow: boolean;
  /** The template picker is hidden while recording AND while a pending scene
   * exists — the pending editor replaces it. */
  showTemplatePicker: boolean;
  templateValue: string;
  templateOptions: DDOption[];
  onSelectTemplate: (index: number | null) => void;
  /** The selected template, or null when none is selected. */
  tpl: TemplateRow | null;
  /** A pending scene exists — Start is hidden while its editor is open. */
  pendingExists: boolean;
  hotkeys: string[];
  /** ViceBenchNatives plugin dir is set — freecam needs the same camera
   * natives Capture Position already uses, so it shares that gate. */
  onStartFreecam: () => void;
  /** One-click built-in generator: an orbit around the player's current
   * position, with no manual waypoint-by-waypoint capture. */
  onGenerateOrbit: () => void;
  busy: boolean;
  onStart: () => void;
  onStop: () => void;
}): ReactElement {
  const { recording } = props;
  return (
    <div className="card">
      <div className="row">
        <h3 className="m-0">Record a new scene</h3>
        <span className="spacer" />
        {recording.active ? (
          <span className="rec-hero recording">
            <span className="dot" />
            Recording… {fmtClock(recording.elapsed_s)}, {recording.event_count} events
          </span>
        ) : (
          <span className="rec-hero">
            <span className="dot" />
            Ready to record
          </span>
        )}
      </div>
      <p className="desc mt-8">
        Stage the scene first —{' '}
        {props.hasKerosene
          ? "open Kerosene's menu (its hotkey, F7 or F6 depending on your build), spawn a vehicle, equip weapons, flip on god mode, then close the menu so none of that navigation is captured."
          : "spawn a vehicle, equip weapons, flip on god mode via your trainer's own menu, then close the menu so none of that navigation is captured."}
        {' '}Press <b style={{ color: 'var(--accent2)' }}>Start Recording</b>: every key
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
      {props.hasVicehook && (
        <label
          className="row"
          style={{ marginTop: 12, gap: 8, cursor: 'pointer' }}
          title="A small on-screen readout of your current coordinates, from ViceBenchNatives — handy while walking/driving to a scene's start spot."
        >
          <input
            type="checkbox"
            checked={props.overlayOn}
            onChange={e => {
              props.onToggleOverlay(e.target.checked);
            }}
          />
          Show position overlay in-game
        </label>
      )}
      {props.showRecordRow && (
        <div className="row mt-12">
          {props.showTemplatePicker && (
            <label className="field">
              Start from template:
              <Dropdown
                value={props.templateValue}
                options={props.templateOptions}
                ariaLabel="Start from template"
                onChange={v => {
                  const index = v === '' ? null : Number(v);
                  props.onSelectTemplate(index);
                }}
              />
            </label>
          )}
          <span className="spacer" />
          {recording.active ? (
            <button type="button" className="btn danger" disabled={props.busy} onClick={props.onStop}>
              ■ Stop & Save
            </button>
          ) : props.pendingExists ? null : (
            <button type="button" className="btn primary" disabled={props.busy} onClick={props.onStart}>
              ● Start Recording
            </button>
          )}
        </div>
      )}
      {/* Camera scenes are a different kind of creation — no timed input, just
          ordered camera stops — so they sit in their own bordered group below
          the timed recorder's row. Keeps the primary action unambiguous
          instead of three sibling buttons of equal weight. */}
      {props.showRecordRow && !recording.active && !props.pendingExists && (
        <div
          className="row mt-8"
          style={{
            gap: 8,
            padding: '8px 10px',
            border: '1px solid var(--glass-border)',
            borderRadius: 'var(--radius-sm)',
          }}
        >
          <span className="meta-fine">Camera scene — no timed input:</span>
          <button
            type="button"
            className="btn small ghost"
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
          <button
            type="button"
            className="btn small ghost"
            disabled={props.busy || !props.hasVicehook}
            title={
              props.hasVicehook
                ? 'One click: generates a 12-stop camera orbit around wherever you\'re standing right now — no manual waypoint capture needed. Edit the stops afterward like any freecam scene.'
                : 'Needs the ViceBenchNatives plugin dir — set it in App settings → Paths.'
            }
            onClick={props.onGenerateOrbit}
          >
            ↻ Generate Orbit Here
          </button>
        </div>
      )}
      {props.showTemplatePicker && props.tpl !== null && (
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
      {props.hotkeys.length > 0 && (
        <div className="hotkey-line">
          <span>Hotkey</span>
          {props.hotkeys.map((k, i) => (
            <span key={`${i}:${k}`} style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
              {i > 0 && <span>+</span>}
              <kbd>{k}</kbd>
            </span>
          ))}
          <span>start/stop from anywhere — no need to switch back to this window.</span>
        </div>
      )}
    </div>
  );
}