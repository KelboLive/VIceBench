/**
 * The raw settings.ini editor — the hybrid editor's fallback for a layer with
 * no settings registry (a runtime layer with no vendored registry and no
 * override applied; see `SettingsState.has_registry`). Shows the file's text
 * in a monospace textarea and saves it back byte-for-byte (`write_settings_raw`
 * — no CRLF re-forming, no key validation). Split out of `GameSettings.tsx`;
 * the tab owns the loaded text, the dirty check and the save action, so this
 * card stays presentational.
 *
 * The read error is rendered inline here rather than toasted: on entry the
 * only surface the user has is this card, and a toast would vanish before they
 * could act on it.
 */
import type { ReactElement } from 'react';
import { WarnBanner } from '../../components/WarnBanner';
import { RawEditorIcon } from './icons';

export function RawEditorCard({
  layerName,
  path,
  text,
  dirty,
  loading,
  error,
  busy,
  onEdit,
  onSave,
}: {
  /** The active layer's display name — names the file in the description. */
  layerName: string;
  /** The settings.ini path being edited (shown read-only for context). */
  path: string;
  /** The current editor text (the file's contents as last loaded/saved). */
  text: string;
  /** True when the text differs from what was loaded/saved. */
  dirty: boolean;
  /** True while the initial read is in flight. */
  loading: boolean;
  /** A read error, if the initial read failed. */
  error: string | null;
  /** True while a command is in flight. */
  busy: boolean;
  onEdit: (text: string) => void;
  onSave: () => void;
}): ReactElement {
  const canSave = !loading && !busy && dirty && error === null;
  return (
    <div className="card">
      <div className="ini-head">
        <span className="group-head-icon" aria-hidden="true">
          <RawEditorIcon />
        </span>
        <h3>Edit settings.ini directly</h3>
        <span className="spacer" />
        <button type="button" className="btn teal small" disabled={!canSave} onClick={onSave}>
          Save settings.ini
        </button>
      </div>
      <p className="desc">
        {layerName} has no settings registry yet, so there are no typed dropdowns for it.
        Edit the file directly — VIceBench writes it back exactly as you type it.
      </p>
      <p className="desc mono">{path}</p>
      {error !== null ? (
        <WarnBanner>{error}</WarnBanner>
      ) : loading ? (
        <p className="desc muted">Loading settings.ini…</p>
      ) : (
        <textarea
          className="ini-editor"
          aria-label="settings.ini contents"
          spellCheck={false}
          value={text}
          disabled={busy}
          onChange={e => onEdit(e.target.value)}
        />
      )}
    </div>
  );
}
