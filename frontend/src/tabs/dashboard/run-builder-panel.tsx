/**
 * The "Build a run" panel: everything that runs unattended, in one place. One
 * scene picker shared by four modes — Repeat (a scene N times, or several
 * back to back), Weather (one scene in different weather), Setting sweep (once
 * per value of a setting) and Weather × setting — plus the reference scenes,
 * which bring their own.
 *
 * Collapsed inside Dashboard.tsx's "Automation" disclosure, so this component
 * owns only what's visible once that's open. The confirm-above-threshold
 * dialog (`QUEUE_CONFIRM_RUN_THRESHOLD` / `QUEUE_CONFIRM_MINUTES_THRESHOLD`)
 * is shared by every mode.
 */
import type { Dispatch, ReactElement, ReactNode, SetStateAction } from 'react';
import { api, type AppState, type SettingRow } from '../../lib/api';
import { Dropdown, type DDOption } from '../../components/Dropdown';

export interface QueueDraftEntry {
  sceneName: string;
  repetitions: number;
}

export type BuilderMode = 'repeat' | 'weather' | 'sweep' | 'weather-setting' | 'reference';

const MAX_QUEUE_REPETITIONS = 50;

const MODE_TABS: { id: BuilderMode; label: string }[] = [
  { id: 'repeat', label: 'Repeat' },
  { id: 'weather', label: 'Weather' },
  { id: 'sweep', label: 'Setting sweep' },
  { id: 'weather-setting', label: 'Weather \u00d7 setting' },
  { id: 'reference', label: 'Reference scenes' },
];

/** Formats an estimated-minutes figure as the confirm dialog's "about Xh Ym"
 * clause — shared by every mode's confirm message. */
function fmtEstimate(totalRuns: number, effDuration: number): string {
  const estimatedMinutes = totalRuns * effDuration;
  const hours = Math.floor(estimatedMinutes / 60);
  const minutes = estimatedMinutes % 60;
  return hours > 0 ? `${hours}h ${minutes}m` : `${minutes}m`;
}

export function RunBuilderPanel({
  busy,
  run,
  requestConfirm,
  effDuration,
  confirmRunThreshold,
  confirmMinutesThreshold,
  sceneOptions,
  settings,
  weatherOptions,
  maxRepetitions,
  mode,
  setMode,
  scene,
  setScene,
  queueDraft,
  setQueueDraft,
  sweepSettingKey,
  setSweepSettingKey,
  sweepValues,
  setSweepValues,
  wxSettingKey,
  setWxSettingKey,
  wxValues,
  setWxValues,
  wxWeathers,
  setWxWeathers,
  wxReps,
  setWxReps,
  referenceTotal,
  missingScenes,
  onRecordScenes,
  pluginHint = null,
}: {
  busy: boolean;
  run: (fn: () => Promise<AppState>, override?: string) => Promise<boolean>;
  requestConfirm: (message: string, onConfirm: () => void, confirmLabel?: string) => void;
  /** Minutes per run — every queued run shares the current duration setting. */
  effDuration: number;
  confirmRunThreshold: number;
  confirmMinutesThreshold: number;
  /** Every recorded scene — the same list Scenes/History show. */
  sceneOptions: DDOption[];
  /** Every setting in the layer's file. Each value gets its own launch. */
  settings: SettingRow[];
  /** Weather conditions the weather mode can vary. */
  weatherOptions: { id: string; label: string }[];
  maxRepetitions: number;
  mode: BuilderMode;
  setMode: (m: BuilderMode) => void;
  /** The one scene picked, shared by every mode. */
  scene: string;
  setScene: (s: string) => void;
  queueDraft: QueueDraftEntry[];
  setQueueDraft: Dispatch<SetStateAction<QueueDraftEntry[]>>;
  sweepSettingKey: string;
  setSweepSettingKey: (key: string) => void;
  sweepValues: string[];
  setSweepValues: Dispatch<SetStateAction<string[]>>;
  wxSettingKey: string;
  setWxSettingKey: (key: string) => void;
  wxValues: string[];
  setWxValues: Dispatch<SetStateAction<string[]>>;
  wxWeathers: string[];
  setWxWeathers: Dispatch<SetStateAction<string[]>>;
  wxReps: number;
  setWxReps: (n: number) => void;
  /** How many scenes the reference suite runs. */
  referenceTotal: number;
  /** Reference scenes not saved yet: starting installs the bundled pack first. */
  missingScenes: string[];
  onRecordScenes: () => void;
  /** Shown with the modes that need the plugin, when it's missing. */
  pluginHint?: ReactNode;
}): ReactElement {
  const sweepSetting = settings.find(s => s.key === sweepSettingKey) ?? null;
  const wxSetting = settings.find(s => s.key === wxSettingKey) ?? null;

  // ── Repeat (run-queue) ────────────────────────────────────────────────
  const totalQueueRuns = queueDraft.reduce((sum, e) => sum + e.repetitions, 0);
  const onAddToQueue = () => {
    if (scene === '') return;
    setQueueDraft(d => [...d, { sceneName: scene, repetitions: 1 }]);
  };
  const onRemoveFromQueue = (index: number) => {
    setQueueDraft(d => d.filter((_, i) => i !== index));
  };
  const onMoveQueueEntryUp = (index: number) => {
    if (index <= 0) return;
    setQueueDraft(d => {
      const next = [...d];
      [next[index - 1], next[index]] = [next[index], next[index - 1]];
      return next;
    });
  };
  const onMoveQueueEntryDown = (index: number) => {
    setQueueDraft(d => {
      if (index >= d.length - 1) return d;
      const next = [...d];
      [next[index], next[index + 1]] = [next[index + 1], next[index]];
      return next;
    });
  };
  const onQueueRepsChange = (index: number, n: number) => {
    const clamped = Math.min(MAX_QUEUE_REPETITIONS, Math.max(1, Math.round(n)));
    setQueueDraft(d => d.map((e, i) => (i === index ? { ...e, repetitions: clamped } : e)));
  };
  const onStartQueue = () => {
    if (queueDraft.length === 0) return;
    const startQueue = () => {
      void run(() =>
        api.queueCustomSuite(
          queueDraft.map(e => e.sceneName),
          queueDraft.map(e => e.repetitions),
        ),
      ).then(ok => {
        if (ok) setQueueDraft([]);
      });
    };
    if (
      totalQueueRuns <= confirmRunThreshold &&
      totalQueueRuns * effDuration <= confirmMinutesThreshold
    ) {
      startQueue();
      return;
    }
    requestConfirm(
      `This will queue ${totalQueueRuns} run${totalQueueRuns === 1 ? '' : 's'} across ${queueDraft.length} scene${
        queueDraft.length === 1 ? '' : 's'
      } — about ${fmtEstimate(totalQueueRuns, effDuration)} unattended at ${effDuration} min/run. Start it?`,
      startQueue,
      'Start Queue',
    );
  };

  // ── Setting sweep ───────────────────────────────────────────────────────
  const onToggleSweepValue = (text: string) => {
    setSweepValues(v => (v.includes(text) ? v.filter(t => t !== text) : [...v, text]));
  };
  const onSweepSettingKeyChange = (key: string) => {
    setSweepSettingKey(key);
    setSweepValues([]);
  };
  const onStartSweep = () => {
    if (scene === '' || sweepSettingKey === '' || sweepValues.length === 0) return;
    const startSweep = () => {
      void run(() => api.queueSettingsSweep(scene, sweepSettingKey, sweepValues)).then(ok => {
        if (ok) setSweepValues([]);
      });
    };
    const totalRuns = sweepValues.length;
    if (totalRuns <= confirmRunThreshold && totalRuns * effDuration <= confirmMinutesThreshold) {
      startSweep();
      return;
    }
    requestConfirm(
      `This will queue ${totalRuns} run${totalRuns === 1 ? '' : 's'} — about ${fmtEstimate(totalRuns, effDuration)} at ${effDuration} min/run, plus the time the game takes to start for each. Start it?`,
      startSweep,
      'Start Sweep',
    );
  };

  // ── Weather × setting ────────────────────────────────────────────────────
  const onToggleWxValue = (text: string) => {
    setWxValues(v => (v.includes(text) ? v.filter(t => t !== text) : [...v, text]));
  };
  const onWxSettingKeyChange = (key: string) => {
    setWxSettingKey(key);
    setWxValues([]);
  };
  const onToggleWxWeather = (id: string) => {
    setWxWeathers(ws => (ws.includes(id) ? ws.filter(w => w !== id) : [...ws, id]));
  };
  const onWxRepsChange = (n: number) => {
    setWxReps(Math.min(maxRepetitions, Math.max(1, Math.round(n))));
  };
  const wxRunCount = wxWeathers.length * wxValues.length * wxReps;
  const wxReady = scene !== '' && wxSetting !== null && wxValues.length > 0 && wxWeathers.length > 0;
  const onStartWx = () => {
    if (!wxReady) return;
    const startWx = () => {
      void run(() => api.queueWeatherSettingsMatrix(scene, wxSettingKey, wxValues, wxWeathers, wxReps)).then(
        ok => {
          if (ok) setWxValues([]);
        },
      );
    };
    if (wxRunCount <= confirmRunThreshold && wxRunCount * effDuration <= confirmMinutesThreshold) {
      startWx();
      return;
    }
    requestConfirm(
      `This will queue ${wxRunCount} runs (${wxWeathers.length} weather × ${wxValues.length} value${
        wxValues.length === 1 ? '' : 's'
      } × ${wxReps} repetition${wxReps === 1 ? '' : 's'}) — about ${fmtEstimate(wxRunCount, effDuration)} at ${effDuration} min/run, plus the time the game takes to start for each value. Start it?`,
      startWx,
      'Start Matrix',
    );
  };

  // ── Weather, and the reference scenes ────────────────────────────────────
  const startOrAsk = (runs: number, start: () => void, label: string) => {
    if (runs <= confirmRunThreshold && runs * effDuration <= confirmMinutesThreshold) return start();
    requestConfirm(
      `This will queue ${runs} runs — about ${fmtEstimate(runs, effDuration)} unattended at ${effDuration} min/run. Start it?`,
      start,
      label,
    );
  };
  const weatherRuns = wxWeathers.length * wxReps;
  const weatherReady = scene !== '' && wxWeathers.length > 0;
  const onStartWeather = () => {
    if (!weatherReady) return;
    startOrAsk(weatherRuns, () => void run(() => api.queueMatrixSuite(scene, wxWeathers, wxReps)), 'Start');
  };
  const onStartReference = () =>
    startOrAsk(referenceTotal, () => void run(() => api.queueReferenceSuite()), 'Start');

  // ── Live preview + Start button, per active mode ────────────────────────
  let preview: string;
  let startLabel: string;
  let startDisabled: boolean;
  let onStart: () => void;
  if (mode === 'repeat') {
    preview = `\u2192 ${totalQueueRuns} run${totalQueueRuns === 1 ? '' : 's'}`;
    startLabel = `\u25b6 Start Queue (${totalQueueRuns} run${totalQueueRuns === 1 ? '' : 's'})`;
    startDisabled = busy || queueDraft.length === 0;
    onStart = onStartQueue;
  } else if (mode === 'sweep') {
    preview = `\u2192 ${sweepValues.length} run${sweepValues.length === 1 ? '' : 's'} (one per value)`;
    startLabel = `\u25b6 Start Sweep (${sweepValues.length} run${sweepValues.length === 1 ? '' : 's'})`;
    startDisabled = busy || scene === '' || sweepSetting === null || sweepValues.length === 0;
    onStart = onStartSweep;
  } else if (mode === 'weather') {
    preview = `\u2192 ${weatherRuns} run${weatherRuns === 1 ? '' : 's'} (${wxWeathers.length} weather × ${wxReps} repetition${wxReps === 1 ? '' : 's'})`;
    startLabel = `\u25b6 Start Weather Runs (${weatherRuns} run${weatherRuns === 1 ? '' : 's'})`;
    startDisabled = busy || !weatherReady;
    onStart = onStartWeather;
  } else if (mode === 'reference') {
    preview = `\u2192 ${referenceTotal} run${referenceTotal === 1 ? '' : 's'} (one per scene)`;
    startLabel = `\u25b6 Start Reference Suite (${referenceTotal} scene${referenceTotal === 1 ? '' : 's'})`;
    startDisabled = busy;
    onStart = onStartReference;
  } else {
    preview = `\u2192 ${wxRunCount} run${wxRunCount === 1 ? '' : 's'} (${wxWeathers.length} weather × ${wxValues.length} value${wxValues.length === 1 ? '' : 's'} × ${wxReps} repetition${wxReps === 1 ? '' : 's'})`;
    startLabel = `\u25b6 Start Matrix (${wxRunCount} run${wxRunCount === 1 ? '' : 's'})`;
    startDisabled = busy || !wxReady;
    onStart = onStartWx;
  }

  return (
    <>
      {/* ── Mode switch ──────────────────────────────────────────────────── */}
      <div className="row mode-switch" role="tablist" aria-label="Build-a-run mode">
        {MODE_TABS.map(t => (
          <button
            key={t.id}
            type="button"
            role="tab"
            aria-selected={mode === t.id}
            className={mode === t.id ? 'mode-tab active' : 'mode-tab'}
            onClick={() => setMode(t.id)}
          >
            {t.label}
          </button>
        ))}
      </div>

      {mode !== 'reference' && (
        <div className="row mt-12" style={{ gap: 8 }}>
          <label className="field" style={{ flex: 1 }}>
            Scene
            <Dropdown
              value={scene}
              options={[{ value: '', label: 'Pick a scene…' }, ...sceneOptions]}
              ariaLabel="Scene for this run"
              onChange={setScene}
            />
          </label>
        </div>
      )}

      {/* ── Repeat ──────────────────────────────────────────────────────── */}
      {mode === 'repeat' && (
        <>
          <div className="row mt-12">
            <button type="button" className="btn" disabled={busy || scene === ''} onClick={onAddToQueue}>
              + Add to Queue
            </button>
            <span className="meta-fine">Adds the scene picked above, once per click — edit its count below.</span>
          </div>

          {queueDraft.length === 0 ? (
            <p className="desc mt-12">
              Empty — pick a scene above and add it (repeatedly, for a mixed queue), in the order you
              want them to run.
            </p>
          ) : (
            <div className="mt-12" style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
              {queueDraft.map((entry, i) => (
                <div
                  key={`${entry.sceneName}-${i}`}
                  className="row"
                  style={{
                    gap: 8,
                    padding: '6px 10px',
                    border: '1px solid var(--glass-border)',
                    borderRadius: 'var(--radius-sm)',
                  }}
                >
                  <span className="muted" style={{ width: 20 }}>
                    {i + 1}.
                  </span>
                  <span style={{ flex: 1, minWidth: 0, overflow: 'hidden', textOverflow: 'ellipsis' }}>
                    {entry.sceneName}
                  </span>
                  <label className="row" style={{ gap: 6 }}>
                    <span className="meta-fine">×</span>
                    <input
                      type="number"
                      aria-label={`Repetitions for ${entry.sceneName}`}
                      min={1}
                      max={MAX_QUEUE_REPETITIONS}
                      value={entry.repetitions}
                      disabled={busy}
                      onChange={e => {
                        const n = Number(e.target.value);
                        onQueueRepsChange(i, Number.isFinite(n) ? n : 1);
                      }}
                      style={{ width: 56 }}
                    />
                  </label>
                  <button
                    type="button"
                    className="btn ghost"
                    disabled={busy || i === 0}
                    title="Move earlier in the queue"
                    onClick={() => onMoveQueueEntryUp(i)}
                  >
                    ↑
                  </button>
                  <button
                    type="button"
                    className="btn ghost"
                    disabled={busy || i === queueDraft.length - 1}
                    title="Move later in the queue"
                    onClick={() => onMoveQueueEntryDown(i)}
                  >
                    ↓
                  </button>
                  <button
                    type="button"
                    className="btn ghost"
                    disabled={busy}
                    title="Remove from the queue"
                    onClick={() => onRemoveFromQueue(i)}
                  >
                    ✕
                  </button>
                </div>
              ))}
            </div>
          )}
        </>
      )}

      {/* ── Setting sweep ──────────────────────────────────────────────── */}
      {mode === 'sweep' && (
        <>
          <div className="row mt-12">
            <label className="field" style={{ flex: 1 }}>
              Setting
              <Dropdown
                value={sweepSettingKey}
                options={[
                  { value: '', label: 'Pick a setting…' },
                  ...settings.map(s => ({ value: s.key, label: s.label })),
                ]}
                ariaLabel="Setting to sweep"
                onChange={onSweepSettingKeyChange}
              />
            </label>
          </div>

          {sweepSetting === null ? (
            <p className="desc mt-12">
              Pick a scene and a setting above. The game starts again for every value, because it
              only reads its settings when it starts.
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
              {sweepSetting.choices.map(choice => (
                <label key={choice.text} className="row" style={{ gap: 5, cursor: 'pointer' }}>
                  <input
                    type="checkbox"
                    checked={sweepValues.includes(choice.text)}
                    disabled={busy}
                    onChange={() => onToggleSweepValue(choice.text)}
                  />
                  {choice.text}
                </label>
              ))}
            </div>
          )}
        </>
      )}

      {/* ── Weather × setting ─────────────────────────────────────────── */}
      {mode === 'weather-setting' && (
        <>
          <div className="row mt-12">
            <label className="field" style={{ flex: 1 }}>
              Setting
              <Dropdown
                value={wxSettingKey}
                options={[
                  { value: '', label: 'Pick a setting…' },
                  ...settings.map(s => ({ value: s.key, label: s.label })),
                ]}
                ariaLabel="Setting to matrix"
                onChange={onWxSettingKeyChange}
              />
            </label>
          </div>

          {wxSetting === null ? (
            <p className="desc mt-12">
              Pick a scene and a setting above. The game starts again for every value, because it
              only reads its settings when it starts.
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
              {wxSetting.choices.map(choice => (
                <label key={choice.text} className="row" style={{ gap: 5, cursor: 'pointer' }}>
                  <input
                    type="checkbox"
                    checked={wxValues.includes(choice.text)}
                    disabled={busy}
                    onChange={() => onToggleWxValue(choice.text)}
                  />
                  {choice.text}
                </label>
              ))}
            </div>
          )}
        </>
      )}

      {/* ── Weather, in both modes that vary it ─────────────────────── */}
      {(mode === 'weather' || mode === 'weather-setting') && (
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
                checked={wxWeathers.includes(opt.id)}
                disabled={busy}
                onChange={() => onToggleWxWeather(opt.id)}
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
              value={wxReps}
              disabled={busy}
              onChange={e => {
                const n = Number(e.target.value);
                onWxRepsChange(Number.isFinite(n) ? n : 1);
              }}
              style={{ width: 56 }}
            />
          </label>
        </div>
      )}

      {(mode === 'weather' || mode === 'weather-setting') && pluginHint}

      {/* ── Reference scenes ───────────────────────────────────────────── */}
      {mode === 'reference' && (
        <p className="desc mt-12">
          Fast Highway Driving, Mayhem and Crowded City Walkthrough: the same three scenes for
          everyone, so results can be compared.
          {missingScenes.length > 0 && (
            <>
              {' '}
              Not recorded yet: {missingScenes.join(', ')}. Starting installs the bundled ones first.{' '}
              <button type="button" className="settings-link" onClick={onRecordScenes}>
                Record them
              </button>
            </>
          )}
        </p>
      )}

      {/* ── Live run-count preview + Start (shared by every mode) ───────── */}
      <div className="row mt-12" style={{ alignItems: 'baseline', gap: 8 }}>
        <span style={{ fontSize: 20, fontWeight: 600 }}>{preview}</span>
      </div>
      <div className="row mt-12">
        <button type="button" className="btn primary" disabled={startDisabled} onClick={onStart}>
          {startLabel}
        </button>
        <span className="meta-fine">
          {mode === 'repeat' &&
            'Runs every entry back to back, in order, unattended — cancel anytime from the status strip above.'}
          {mode === 'sweep' &&
            'VIceBench closes and starts the game for each value, and puts your own settings back. Cancel anytime from the status strip above.'}
          {mode === 'weather' &&
            'Each run sets its weather and holds it. Needs a scene with a saved start. Cancel anytime from the status strip above.'}
          {mode === 'reference' && 'Runs them back to back, unattended. Cancel anytime from the status strip above.'}
          {mode === 'weather-setting' &&
            'VIceBench closes and starts the game for each value, and runs every weather in it. Your own settings come back after. Cancel anytime from the status strip above.'}
        </span>
      </div>
    </>
  );
}
