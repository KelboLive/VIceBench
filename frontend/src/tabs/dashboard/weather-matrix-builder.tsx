/**
 * The weather × settings matrix builder: pick one scene, one setting that
 * applies live (`Now`/`Reset` — never `Start`), a set of that setting's
 * values, AND a set of weather conditions (the same list `run-card.tsx`'s
 * plain run-matrix picker uses — see `dashboard/meta.ts`), then run the scene
 * once per (weather, value) pair, `repetitions` times each. Each pass applies
 * its weather frozen through the checkpoint path and its setting value live,
 * the same two apply paths `run-card.tsx`'s matrix and `sweep-builder.tsx`'s
 * sweep each use on their own axis — this just crosses both.
 *
 * This is inherently a 2D pick (N weathers × M values), so the one thing this
 * builder has to get right is making the resulting run count impossible to
 * miss BEFORE it's queued — the count line is large and sits right above the
 * button, spelling out the factors (weather × values × repetitions) rather
 * than just the total, so a person can see which knob to turn down.
 */
import { useState, type ReactElement } from 'react';
import { Dropdown, type DDOption } from '../../components/Dropdown';
import { Disclosure } from '../../components/Disclosure';
import type { SettingRow } from '../../lib/api';

export function WeatherMatrixBuilder({
  sceneOptions,
  sceneName,
  onSceneChange,
  liveSettings,
  settingKey,
  onSettingKeyChange,
  values,
  onToggleValue,
  weatherOptions,
  weathers,
  onToggleWeather,
  repetitions,
  onRepetitionsChange,
  maxRepetitions,
  onStart,
  busy,
}: {
  sceneOptions: DDOption[];
  sceneName: string;
  onSceneChange: (value: string) => void;
  /** Every registry setting that applies live — filtered to `Now`/`Reset`,
   *  like `sweep-builder.tsx`'s own list. */
  liveSettings: SettingRow[];
  settingKey: string;
  onSettingKeyChange: (key: string) => void;
  /** The values checked so far, in check order. */
  values: string[];
  onToggleValue: (text: string) => void;
  weatherOptions: { id: string; label: string }[];
  weathers: string[];
  onToggleWeather: (id: string) => void;
  repetitions: number;
  onRepetitionsChange: (n: number) => void;
  maxRepetitions: number;
  onStart: () => void;
  busy: boolean;
}): ReactElement {
  const [open, setOpen] = useState(false);
  const setting = liveSettings.find(s => s.key === settingKey) ?? null;
  const runCount = weathers.length * values.length * repetitions;
  const ready = sceneName !== '' && setting !== null && values.length > 0 && weathers.length > 0;

  return (
    <Disclosure
      title="Weather \u00d7 Settings Matrix"
      subtitle={ready ? `${runCount} run${runCount === 1 ? '' : 's'} queued` : 'cross a setting\u2019s values with weather conditions'}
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
                ariaLabel="Scene to matrix"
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
                ariaLabel="Setting to matrix"
                onChange={onSettingKeyChange}
              />
            </label>
          </div>

          {setting === null ? (
            <p className="desc mt-12">
              Pick a scene and a setting above — only settings that apply without a relaunch
              are offered here, same as the Settings Sweep.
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
            <span className="meta-fine">Weather:</span>
            {weatherOptions.map(opt => (
              <label
                key={opt.id}
                className="row"
                style={{ gap: 5, cursor: 'pointer' }}
                title={`Weather id ${opt.id} — applied frozen before each pass.`}
              >
                <input
                  type="checkbox"
                  checked={weathers.includes(opt.id)}
                  disabled={busy}
                  onChange={() => onToggleWeather(opt.id)}
                />
                {opt.label}
              </label>
            ))}
            <label className="row" style={{ gap: 6 }}>
              <span className="meta-fine">Runs each:</span>
              <input
                type="number"
                min={1}
                max={maxRepetitions}
                value={repetitions}
                disabled={busy}
                onChange={e => {
                  const n = Number(e.target.value);
                  onRepetitionsChange(Number.isFinite(n) ? n : 1);
                }}
                style={{ width: 56 }}
              />
            </label>
          </div>

          {/* The one line this builder exists to make impossible to miss:
              how many runs this will actually queue, spelled out by factor
              (not just the total) so it's obvious which knob to turn down
              before committing — a 2D pick (weather × value) grows fast. */}
          <div className="row mt-12" style={{ alignItems: 'baseline', gap: 8 }}>
            <span style={{ fontSize: 20, fontWeight: 600 }}>
              {runCount} run{runCount === 1 ? '' : 's'}
            </span>
            <span className="meta-fine">
              {weathers.length} weather × {values.length} value{values.length === 1 ? '' : 's'} ×{' '}
              {repetitions} repetition{repetitions === 1 ? '' : 's'}
            </span>
          </div>

          <div className="row mt-12">
            <button type="button" className="btn primary" disabled={busy || !ready} onClick={onStart}>
              ▶ Start Matrix ({runCount} run{runCount === 1 ? '' : 's'})
            </button>
            <span className="meta-fine">
              Runs the scene once per (weather, value) pair, applying the weather frozen and the
              setting live before each pass — cancel anytime from the status strip above.
            </span>
          </div>
        </>
      )}
    </Disclosure>
  );
}
