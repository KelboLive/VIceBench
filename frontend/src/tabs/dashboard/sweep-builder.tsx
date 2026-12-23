/**
 * The settings-sweep builder: pick one scene, one setting that applies
 * live (`Now`/`Reset` — never `Start`, which needs a relaunch this suite
 * doesn't do), and a set of that setting's values to run the scene under,
 * back to back. Each pass applies its value live (the same path the Game
 * Settings UI uses for an immediate change) before it starts — mirrors
 * `queue-builder.tsx`'s shape (a collapsed-by-default `Disclosure`, hidden
 * whenever a run or suite is active) but builds a `queue_settings_sweep`
 * call instead of a `queue_custom_suite` one.
 */
import { useState, type ReactElement } from 'react';
import { Dropdown, type DDOption } from '../../components/Dropdown';
import { Disclosure } from '../../components/Disclosure';
import type { SettingRow } from '../../lib/api';

export function SweepBuilder({
  sceneOptions,
  sceneName,
  onSceneChange,
  /** Every registry setting that applies live — the frontend filters to
   *  `Now`/`Reset` so a `Start`-only setting is never offered as a sweep
   *  candidate. */
  liveSettings,
  settingKey,
  onSettingKeyChange,
  values,
  onToggleValue,
  onStart,
  busy,
}: {
  sceneOptions: DDOption[];
  sceneName: string;
  onSceneChange: (value: string) => void;
  liveSettings: SettingRow[];
  settingKey: string;
  onSettingKeyChange: (key: string) => void;
  /** The values checked so far, in check order. */
  values: string[];
  onToggleValue: (text: string) => void;
  onStart: () => void;
  busy: boolean;
}): ReactElement {
  const [open, setOpen] = useState(false);
  const setting = liveSettings.find(s => s.key === settingKey) ?? null;

  return (
    <Disclosure
      title="Settings Sweep"
      subtitle={
        values.length > 0
          ? `${values.length} value${values.length === 1 ? '' : 's'} queued`
          : 'auto-run a scene across a setting\u2019s values'
      }
      collapsed={!open}
      onToggle={() => setOpen(v => !v)}
      className="mt-12"
    >
      {open && (
        <>
          <div className="row" style={{ gap: 8 }}>
            <label className="field" style={{ flex: 1 }}>
              Scene
              <Dropdown
                value={sceneName}
                options={[{ value: '', label: 'Pick a scene…' }, ...sceneOptions]}
                ariaLabel="Scene to sweep"
                onChange={onSceneChange}
              />
            </label>
            <label className="field" style={{ flex: 1 }}>
              Setting
              <Dropdown
                value={settingKey}
                options={[
                  { value: '', label: 'Pick a setting…' },
                  ...liveSettings.map(s => ({ value: s.key, label: s.label })),
                ]}
                ariaLabel="Setting to sweep"
                onChange={key => {
                  onSettingKeyChange(key);
                }}
              />
            </label>
          </div>

          {setting === null ? (
            <p className="desc mt-12">
              Pick a scene and a setting above — only settings that apply without a relaunch
              (live or at the next frame reset) are offered here.
            </p>
          ) : (
            <div
              className="row mt-12"
              style={{
                gap: 10,
                flexWrap: 'wrap',
                padding: '6px 10px',
                border: '1px solid var(--glass-border)',
                borderRadius: 'var(--radius-sm)',
              }}
            >
              <span className="meta-fine">Values:</span>
              {setting.choices.map(choice => (
                <label key={choice.text} className="row" style={{ gap: 5, cursor: 'pointer' }}>
                  <input
                    type="checkbox"
                    checked={values.includes(choice.text)}
                    disabled={busy}
                    onChange={() => onToggleValue(choice.text)}
                  />
                  {choice.text}
                </label>
              ))}
            </div>
          )}

          <div className="row mt-12">
            <button
              type="button"
              className="btn primary"
              disabled={busy || sceneName === '' || setting === null || values.length === 0}
              onClick={onStart}
            >
              ▶ Start Sweep ({values.length} run{values.length === 1 ? '' : 's'})
            </button>
            <span className="meta-fine">
              Runs the scene once per checked value, applying it live before each pass — cancel
              anytime from the status strip above.
            </span>
          </div>
        </>
      )}
    </Disclosure>
  );
}
