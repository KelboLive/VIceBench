/**
 * The "New session" create card: the pinned-scene picker, the compare axis
 * (with its fairness blurb and the Settings-axis target picker), the options
 * editor (id + label rows with add/remove), the baseline picker and the
 * runs-each stepper, plus the Create button. Split out of `AbTest.tsx`; the
 * tab file owns the draft state and the submit validation, the card owns its
 * own layout, and every action arrives as a callback prop.
 */
import type { ReactElement } from 'react';
import type { AbAxis } from '../../lib/api';
import { Dropdown, type DDOption } from '../../components/Dropdown';
import { AXIS_OPTIONS, AXIS_ABOUT, type ArmDraft } from './meta';

export function CreateCard({
  sceneIndex,
  onSceneIndex,
  axis,
  onAxis,
  targetSetting,
  onTargetSetting,
  arms,
  onUpdateArm,
  onRemoveArm,
  onAddArm,
  controlArmId,
  onControlArmId,
  repetitions,
  onRepetitions,
  busy,
  /** The settings registry is empty — the target picker has nothing to offer. */
  registryEmpty,
  sceneOptions,
  settingOptions,
  controlOptions,
  onCreate,
}: {
  sceneIndex: number | null;
  onSceneIndex: (index: number | null) => void;
  axis: AbAxis;
  onAxis: (axis: AbAxis) => void;
  /** Settings-axis target: the one setting allowed to differ ('' = none). */
  targetSetting: string;
  onTargetSetting: (setting: string) => void;
  arms: ArmDraft[];
  onUpdateArm: (index: number, patch: Partial<ArmDraft>) => void;
  onRemoveArm: (index: number) => void;
  onAddArm: () => void;
  controlArmId: string;
  onControlArmId: (armId: string) => void;
  repetitions: number;
  onRepetitions: (n: number) => void;
  busy: boolean;
  registryEmpty: boolean;
  sceneOptions: DDOption[];
  settingOptions: DDOption[];
  controlOptions: DDOption[];
  onCreate: () => void;
}): ReactElement {
  return (
    <div className="card">
      <h3>New session</h3>
      <p className="desc mt-0">
        Pins the selected scene (name + content hash + starting checkpoint) and the current
        settings, hardware, and driver. Runs started afterwards are tagged with the option you pick.
      </p>

      <div className="kv">
        <span className="key">Scene</span>
        <span className="val">
          <Dropdown
            value={sceneIndex === null ? '' : String(sceneIndex)}
            options={sceneOptions}
            disabled={busy}
            ariaLabel="Pinned scene"
            onChange={v => onSceneIndex(v === '' ? null : Number(v))}
          />
        </span>
        <span className="about">The session replays exactly this recording — runs on any other scene are excluded from the verdict.</span>
      </div>

      <div className="kv">
        <span className="key">Compare by</span>
        <span className="val">
          <Dropdown
            value={axis}
            options={AXIS_OPTIONS}
            disabled={busy}
            ariaLabel="Compare by"
            onChange={v => onAxis(v as AbAxis)}
          />
        </span>
        <span className="about">{AXIS_ABOUT[axis]}</span>
      </div>

      {axis === 'Settings' && (
        <div className="kv">
          <span className="key">Setting that differs</span>
          <span className="val">
            <Dropdown
              value={targetSetting}
              options={settingOptions}
              disabled={busy || registryEmpty}
              ariaLabel="Setting that differs"
              onChange={onTargetSetting}
            />
          </span>
          <span className="about">The one setting allowed to differ; everything else stays the same.</span>
        </div>
      )}

      <div className="kv">
        <span className="key">Options</span>
        <span className="val" style={{ display: 'block' }}>
          {arms.map((arm, i) => (
            <div key={i} className="row" style={{ gap: 6, marginBottom: 6 }}>
              <input
                type="text"
                value={arm.arm_id}
                placeholder="id"
                aria-label={`Option ${i + 1} id`}
                style={{ maxWidth: 120 }}
                onChange={e => onUpdateArm(i, { arm_id: e.target.value })}
              />
              <input
                type="text"
                value={arm.label}
                placeholder="label"
                aria-label={`Option ${i + 1} label`}
                style={{ maxWidth: 200 }}
                onChange={e => onUpdateArm(i, { label: e.target.value })}
              />
              <button
                type="button"
                className="btn small ghost quiet danger-quiet"
                disabled={busy || arms.length <= 1}
                aria-label={`Remove option ${i + 1}`}
                onClick={() => onRemoveArm(i)}
              >
                ✕
              </button>
            </div>
          ))}
          <button
            type="button"
            className="btn small ghost"
            disabled={busy}
            onClick={onAddArm}
          >
            Add option
          </button>
        </span>
        <span className="about">
          Id + label per option — new options get their id filled in automatically (a, b, c…);
          rename them if you like. Ids follow the run-id rules (no path separators, no “..”).
        </span>
      </div>

      <div className="kv">
        <span className="key">Baseline</span>
        <span className="val">
          <Dropdown
            value={controlArmId}
            options={controlOptions}
            disabled={busy}
            ariaLabel="Baseline"
            onChange={onControlArmId}
          />
        </span>
        <span className="about">Every difference is measured against this option.</span>
      </div>

      <div className="kv">
        <span className="key">Runs each</span>
        <span className="val">
          <input
            type="number"
            min={1}
            max={20}
            value={repetitions}
            aria-label="Runs each option"
            style={{ maxWidth: 100 }}
            onChange={e => {
              const n = Number(e.target.value);
              if (Number.isFinite(n)) onRepetitions(Math.min(20, Math.max(1, Math.round(n))));
            }}
          />
        </span>
        <span className="about">How many runs to take per option — the verdict notes options below it.</span>
      </div>

      <div className="row mt-10">
        <button type="button" className="btn teal" disabled={busy} onClick={onCreate}>
          Create session
        </button>
      </div>
    </div>
  );
}