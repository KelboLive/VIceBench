/**
 * Setting up a comparison, a step at a time: the scene, the setting (when it's
 * one that's compared), what to call each side, and how many runs. What is being
 * compared was asked before this opened. Split out of `AbTest.tsx`; the tab file
 * owns the draft and its checks, and every action arrives as a callback prop.
 */
import type { ReactElement } from 'react';
import type { AbAxis } from '../../lib/api';
import { Dropdown, type DDOption } from '../../components/Dropdown';
import type { ArmDraft } from './meta';
import { FlagIcon, PlusIcon, TrashIcon } from './icons';

export function CreateCard({
  sceneIndex,
  onSceneIndex,
  axis,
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
      <div className="abx-steps">
        <div className="abx-step">
          <div className="abx-step-num">1</div>
          <div className="abx-step-body">
            <div className="title">Which scene?</div>
            <Dropdown
              value={sceneIndex === null ? '' : String(sceneIndex)}
              options={sceneOptions}
              disabled={busy}
              ariaLabel="Scene to compare in"
              onChange={v => onSceneIndex(v === '' ? null : Number(v))}
            />
            <p className="desc mt-6 mb-0">
              Every run plays this one, so the only difference is yours.
            </p>
          </div>
        </div>

        {axis === 'Settings' && (
          <div className="abx-step">
            <div className="abx-step-num">2</div>
            <div className="abx-step-body">
              <div className="title">Which setting?</div>
              <Dropdown
                value={targetSetting}
                options={settingOptions}
                disabled={busy || registryEmpty}
                ariaLabel="Setting that differs"
                onChange={onTargetSetting}
              />
              <p className="desc mt-6 mb-0">
                {registryEmpty
                  ? 'VIceBench doesn’t know this layer’s settings, so you change it yourself between runs.'
                  : 'Change it in Game settings between the two. Anything else that changes is pointed out.'}
              </p>
            </div>
          </div>
        )}

        <div className="abx-step">
          <div className="abx-step-num">{axis === 'Settings' ? 3 : 2}</div>
          <div className="abx-step-body">
            <div className="title">What do you call each side?</div>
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
                      value={arm.label}
                      placeholder="name"
                      aria-label={`Option ${i + 1} name`}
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
              The one with the flag is what the others are measured against.
            </p>
          </div>
        </div>

        <div className="abx-step">
          <div className="abx-step-num">{axis === 'Settings' ? 4 : 3}</div>
          <div className="abx-step-body">
            <div className="title">How many runs of each?</div>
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
              At least 3. No two runs are exactly alike, and that’s how it tells luck from a real
              difference.
            </p>
          </div>
        </div>
      </div>

      <div className="row mt-10">
        <button type="button" className="btn teal" disabled={busy} onClick={onCreate}>
          Start comparing
        </button>
      </div>
    </>
  );
}
