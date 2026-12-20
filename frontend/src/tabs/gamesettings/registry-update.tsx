/**
 * The runtime registry update flow (check → review → apply): the status card
 * with its Check button, the review panel with the diff summary and
 * Apply/Discard, and the per-change rows. Split out of `GameSettings.tsx`;
 * pure presentational — the check/apply/discard actions arrive as callback
 * props, and the tab file owns the check/apply state.
 */
import type { ReactElement } from 'react';
import type { RegistryDiffRow, RegistryUpdateCheck, RegistryUpdateStatus } from '../../lib/api';
import { Pill } from '../../components/Pill';
import { EmptyNote } from '../../components/EmptyNote';

/** One changed setting in the diff: before → after, with the changed fields. */
function ChangeRow(props: { change: RegistryDiffRow['changed'][number] }): ReactElement {
  const { change } = props;
  return (
    <div className="kv" key={change.key}>
      <span className="key">
        {change.after.label}
        <span className="muted" style={{ fontSize: 11.5 }}>
          {' '}({change.key})
        </span>
      </span>
      <span className="val">
        <span className="muted" style={{ fontSize: 12.5 }}>
          {change.fields.join(', ')} changed
        </span>
      </span>
      <span className="about">
        <span className="muted">Before: </span>
        {change.before.about}
        <br />
        <span className="muted">After: </span>
        {change.after.about}
      </span>
    </div>
  );
}

/** The review panel: what the check found, with Apply / Discard. */
function ReviewPanel(props: {
  check: RegistryUpdateCheck;
  busy: boolean;
  onApply: () => void;
  onDiscard: () => void;
}): ReactElement {
  const { check } = props;
  const d = check.diff;
  // The row counts are only for the label text; whether anything differs at
  // all comes straight off the wire (`RegistryDiff::is_empty()`) instead of
  // being recomputed here from the same counts.
  const total = d.added.length + d.removed.length + d.changed.length + d.renamed_added.length + d.renamed_removed.length;
  return (
    <div className="card">
      <div className="ini-head">
        <h3>Registry update — review</h3>
        <span className="spacer" />
        <Pill tone={d.is_empty ? 'good' : 'warn'}>
          {d.is_empty ? 'Up to date' : `${total} change${total === 1 ? '' : 's'}`}
        </Pill>
      </div>
      <p className="desc">
        Fetched <span className="muted">{check.fetched_at}</span> from{' '}
        <span className="muted">{check.source_url}</span> — {check.setting_count} settings.
        Nothing changes until you apply.
      </p>
      {d.is_empty ? (
        <EmptyNote>No drift — the vendored registry matches upstream.</EmptyNote>
      ) : (
        <>
          {d.added.length > 0 && (
            <div className="kv">
              <span className="key">Added</span>
              <span className="val">
                <Pill tone="good">{d.added.length}</Pill>
              </span>
              <span className="about">
                {d.added.map(s => s.key).join(', ')}
              </span>
            </div>
          )}
          {d.removed.length > 0 && (
            <div className="kv">
              <span className="key">Removed</span>
              <span className="val">
                <Pill tone="bad">{d.removed.length}</Pill>
              </span>
              <span className="about">
                {d.removed.map(s => s.key).join(', ')}
              </span>
            </div>
          )}
          {d.changed.map(change => (
            <ChangeRow key={change.key} change={change} />
          ))}
          {d.renamed_added.length > 0 && (
            <div className="kv">
              <span className="key">Renamed keys added</span>
              <span className="val">
                <Pill tone="good">{d.renamed_added.length}</Pill>
              </span>
              <span className="about">
                {d.renamed_added.map(r => `${r.old} → ${r.new}`).join(', ')}
              </span>
            </div>
          )}
          {d.renamed_removed.length > 0 && (
            <div className="kv">
              <span className="key">Renamed keys removed</span>
              <span className="val">
                <Pill tone="bad">{d.renamed_removed.length}</Pill>
              </span>
              <span className="about">
                {d.renamed_removed.map(r => `${r.old} → ${r.new}`).join(', ')}
              </span>
            </div>
          )}
        </>
      )}
      <div className="subbar" style={{ marginTop: 12 }}>
        <span className="spacer" />
        <button type="button" className="btn ghost" disabled={props.busy} onClick={props.onDiscard}>
          Discard
        </button>
        <button type="button" className="btn teal" disabled={props.busy} onClick={props.onApply}>
          Apply update
        </button>
      </div>
    </div>
  );
}

/** The runtime-registry card: status line + Check button, or the review panel. */
export function RegistryUpdateCard(props: {
  status: RegistryUpdateStatus | null;
  check: RegistryUpdateCheck | null;
  busy: boolean;
  onCheck: () => void;
  onApply: () => void;
  onDiscard: () => void;
}): ReactElement {
  const { status, check } = props;
  return (
    <div className="card">
      <div className="ini-head">
        <h3>Runtime registry</h3>
        <span className="spacer" />
        {status?.active === true ? (
          <Pill tone="accent" title={status.source_url ?? undefined}>
            Updated registry active
          </Pill>
        ) : (
          <Pill>Vendored registry</Pill>
        )}
        <button
          type="button"
          className="btn small ghost"
          disabled={props.busy || check !== null}
          onClick={props.onCheck}
        >
          {props.busy ? 'Checking…' : 'Check for updates'}
        </button>
      </div>
      {status?.active === true && status.fetched_at !== null && (
        <p className="desc">
          Applied <span className="muted">{status.fetched_at}</span> from{' '}
          <span className="muted">{status.source_url}</span>. The editor and its key/value
          validation now follow upstream.
        </p>
      )}
      {check !== null ? (
        <ReviewPanel check={check} busy={props.busy} onApply={props.onApply} onDiscard={props.onDiscard} />
      ) : (
        <p className="desc">
          Fetch the layer&apos;s upstream settings registry and review the diff before applying
          anything. Checking never changes what the app writes.
        </p>
      )}
    </div>
  );
}