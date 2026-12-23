/**
 * The "New session" create form body: a numbered step-by-step flow — pin a
 * scene, pick what varies, label each option as an editable chip (the chip's
 * flag both shows and sets the baseline, replacing a separate "Baseline"
 * dropdown), then runs-each — plus the Create button. Rendered inside a
 * `Disclosure` (collapsed by default — see `AbTest.tsx`) rather than owning
 * its own card chrome, so this component is just the body: no outer card
 * div, no heading. Split out of `AbTest.tsx`; the tab file owns the draft
 * state and the submit validation, the card owns its own layout, and every
 * action arrives as a callback prop.
 */
import type { ReactElement } from 'react';
import type { AbAxis } from '../../lib/api';
import { Dropdown, type DDOption } from '../../components/Dropdown';
import { AXIS_OPTIONS, AXIS_ABOUT, type ArmDraft } from './meta';
import { FlagIcon, PlusIcon, TrashIcon } from './icons';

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
  onCreate: () => void;
}): ReactElement {
  return (
    <>
      <p className="desc mt-0">
        Pins the selected scene (name + content hash + starting checkpoint) and the current
        settings, hardware, and driver. Runs started afterwards are tagged with the option you pick.
      </p>

      <div className="abx-steps">
        <div className="abx-step">
          <div className="abx-step-num">1</div>
          <div className="abx-step-body">
            <div className="title">Pick a scene to pin</div>
            <Dropdown
              value={sceneIndex === null ? '' : String(sceneIndex)}
              options={sceneOptions}
              disabled={busy}
              ariaLabel="Pinned scene"
              onChange={v => onSceneIndex(v === '' ? null : Number(v))}
            />
            <p className="desc mt-6 mb-0">
              The session replays exactly this recording — runs on any other scene are excluded
              from the verdict.
            </p>
          </div>
        </div>

        <div className="abx-step">
          <div className="abx-step-num">2</div>
          <div className="abx-step-body">
            <div className="title">What varies between runs</div>
            <Dropdown
              value={axis}
              options={AXIS_OPTIONS}
              disabled={busy}
              ariaLabel="Compare by"
              onChange={v => onAxis(v as AbAxis)}
            />
            <p className="desc mt-6 mb-0">{AXIS_ABOUT[axis]}</p>
            {axis === 'Settings' && (
              <div className="mt-10">
                <Dropdown
                  value={targetSetting}
                  options={settingOptions}
                  disabled={busy || registryEmpty}
                  ariaLabel="Setting that differs"
                  onChange={onTargetSetting}
                />
                <p className="desc mt-6 mb-0">
                  The one setting allowed to differ; everything else stays the same.
                </p>
              </div>
            )}
          </div>
        </div>

        <div className="abx-step">
          <div className="abx-step-num">3</div>
          <div className="abx-step-body">
            <div className="title">Label each option</div>
            <div className="abx-chip-row">
              {arms.map((arm, i) => {
                const isControl = arm.arm_id.trim() !== '' && arm.arm_id === controlArmId;
                return (
                  <div key={i} className={isControl ? 'abx-chip control' : 'abx-chip'}>
                    <button
                      type="button"
                      className="abx-chip-flag"
                      disabled={busy}
                      aria-pressed={isControl}
                      aria-label={`Set option ${i + 1} as the baseline`}
                      title={isControl ? 'Baseline — every other option is measured against this one' : 'Set as baseline'}
                      onClick={() => onControlArmId(arm.arm_id)}
                    >
                      <FlagIcon />
                    </button>
                    <input
                      type="text"
                      value={arm.arm_id}
                      placeholder="id"
                      aria-label={`Option ${i + 1} id`}
                      style={{ width: 64 }}
                      onChange={e => onUpdateArm(i, { arm_id: e.target.value })}
                    />
                    <input
                      type="text"
                      value={arm.label}
                      placeholder="label"
                      aria-label={`Option ${i + 1} label`}
                      style={{ width: 150 }}
                      onChange={e => onUpdateArm(i, { label: e.target.value })}
                    />
                    <button
                      type="button"
                      className="abx-chip-remove"
                      disabled={busy || arms.length <= 1}
                      aria-label={`Remove option ${i + 1}`}
                      onClick={() => onRemoveArm(i)}
                    >
                      <TrashIcon size={13} />
                    </button>
                  </div>
                );
              })}
              <button type="button" className="abx-add-chip" disabled={busy} onClick={onAddArm}>
                <PlusIcon size={13} />
                Add option
              </button>
            </div>
            <p className="desc mt-10 mb-0">
              Id + label per option — new options get their id filled in automatically (a, b, c…);
              rename them if you like. Ids follow the run-id rules (no path separators, no “..”).
              Click an option's flag to make it the baseline every other option is measured against.
            </p>
          </div>
        </div>

        <div className="abx-step">
          <div className="abx-step-num">4</div>
          <div className="abx-step-body">
            <div className="title">Runs per option</div>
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
            <p className="desc mt-6 mb-0">
              How many runs to take per option — the verdict notes options below it.
            </p>
          </div>
        </div>
      </div>

      <div className="row mt-10">
        <button type="button" className="btn teal" disabled={busy} onClick={onCreate}>
          Create session
        </button>
      </div>
    </>
  );
}
