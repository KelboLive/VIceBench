/**
 * The run-queue builder: pick scenes (from the same list Scenes/History
 * know about) and a repetition count each, in whatever order you want them
 * to run, then start them back to back unattended — e.g. an overnight
 * regression sweep across a driver update. Split out of `run-card.tsx` so the
 * (longer) builder markup doesn't crowd the everyday Start/Stop row; the
 * draft list itself lives in `Dashboard.tsx` alongside the other run-card
 * drafts.
 *
 * Hidden whenever a run or suite (reference/A/B/matrix/this queue) is active —
 * `run-card.tsx`'s existing suite-status row already covers the "is one
 * running right now" strip and its Cancel button for every suite kind,
 * including this one, so this component only renders the BUILDER.
 *
 * Collapsed by default behind a `Disclosure` (same pattern as the run card's
 * own "Advanced" group) — the daily-use row stays Start/Stop/HUD; this is an
 * occasional, deliberate action you open when you want it.
 */
import { useState, type ReactElement } from 'react';
import { Dropdown, type DDOption } from '../../components/Dropdown';
import { Disclosure } from '../../components/Disclosure';

export interface QueueDraftEntry {
  sceneName: string;
  repetitions: number;
}

const MAX_REPETITIONS = 50;

export function QueueBuilder({
  sceneOptions,
  draft,
  addValue,
  onAddValueChange,
  onAdd,
  onRemove,
  onMoveUp,
  onMoveDown,
  onRepsChange,
  onStart,
  busy,
}: {
  /** Every recorded scene — the same list Scenes/History show. */
  sceneOptions: DDOption[];
  draft: QueueDraftEntry[];
  /** The scene picked in the "add" dropdown, not yet added to the queue. */
  addValue: string;
  onAddValueChange: (value: string) => void;
  onAdd: () => void;
  onRemove: (index: number) => void;
  onMoveUp: (index: number) => void;
  onMoveDown: (index: number) => void;
  onRepsChange: (index: number, n: number) => void;
  onStart: () => void;
  busy: boolean;
}): ReactElement {
  const [open, setOpen] = useState(false);
  const totalRuns = draft.reduce((sum, e) => sum + e.repetitions, 0);
  return (
    <Disclosure
      title="Run Queue"
      subtitle={draft.length > 0 ? `${totalRuns} run${totalRuns === 1 ? '' : 's'} queued` : 'unattended back-to-back runs'}
      collapsed={!open}
      onToggle={() => setOpen(v => !v)}
      className="mt-12"
    >
      {/* Rendered only while open (not just CSS-hidden): a second mounted
          Dropdown over the same scene list would otherwise collide with the
          "Scene to replay" picker's own options for any `getByRole` query
          that doesn't scope to a container. */}
      {open && (
        <>
          <div className="row" style={{ gap: 8 }}>
            <label className="field" style={{ flex: 1 }}>
              Add scene
              <Dropdown
                value={addValue}
                options={[{ value: '', label: 'Pick a scene…' }, ...sceneOptions]}
                ariaLabel="Add scene to run queue"
                onChange={onAddValueChange}
              />
            </label>
            <button type="button" className="btn" disabled={busy || addValue === ''} onClick={onAdd}>
              + Add to Queue
            </button>
          </div>

          {draft.length === 0 ? (
            <p className="desc mt-12">
              Empty — add scenes above, in the order you want them to run, with how many times each.
            </p>
          ) : (
            <div className="mt-12" style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
              {draft.map((entry, i) => (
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
                  <span className="mono muted" style={{ width: 20 }}>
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
                      max={MAX_REPETITIONS}
                      value={entry.repetitions}
                      disabled={busy}
                      onChange={(e) => {
                        const n = Number(e.target.value);
                        onRepsChange(i, Number.isFinite(n) ? n : 1);
                      }}
                      style={{ width: 56 }}
                    />
                  </label>
                  <button
                    type="button"
                    className="btn ghost"
                    disabled={busy || i === 0}
                    title="Move earlier in the queue"
                    onClick={() => onMoveUp(i)}
                  >
                    ↑
                  </button>
                  <button
                    type="button"
                    className="btn ghost"
                    disabled={busy || i === draft.length - 1}
                    title="Move later in the queue"
                    onClick={() => onMoveDown(i)}
                  >
                    ↓
                  </button>
                  <button
                    type="button"
                    className="btn ghost"
                    disabled={busy}
                    title="Remove from the queue"
                    onClick={() => onRemove(i)}
                  >
                    ✕
                  </button>
                </div>
              ))}
            </div>
          )}

          <div className="row mt-12">
            <button
              type="button"
              className="btn primary"
              disabled={busy || draft.length === 0}
              onClick={onStart}
            >
              ▶ Start Queue ({totalRuns} run{totalRuns === 1 ? '' : 's'})
            </button>
            <span className="meta-fine">
              Runs every entry back to back, in order, unattended — cancel anytime from the status
              strip above.
            </span>
          </div>
        </>
      )}
    </Disclosure>
  );
}
