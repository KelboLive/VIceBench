/**
 * The `.kv` row primitives used across the App settings cards. Split out of
 * `AppSettings.tsx` so the tab file owns the draft/save state and the cards own
 * their layout; these three are pure presentational rows (no store, no api).
 *
 * They reuse the existing `.kv` grid (key / val / about) from globals.css —
 * no new CSS.
 */
import { useEffect, useRef, useState } from 'react';
import type { ReactElement } from 'react';
import { keyCap, keyName } from '../../lib/keys';

/** A path field: text input + a "Browse…" button inside `.path-wrap`.
 * `rowId` marks the row as a deep-link target (see lib/focus's FOCUS_ROWS);
 * rows without one are never jumped to. */
export function PathRow(props: {
  label: string;
  about: string;
  value: string;
  placeholder?: string;
  rowId?: string;
  onInput: (value: string) => void;
  onBrowse: () => void;
}): ReactElement {
  return (
    <div className="kv as-row wide" data-focus-row={props.rowId}>
      <span className="key">{props.label}</span>
      <span className="val">
        <span className="path-wrap">
          <input
            type="text"
            aria-label={props.label}
            value={props.value}
            placeholder={props.placeholder}
            onChange={e => props.onInput(e.target.value)}
          />
          <button type="button" className="btn small ghost" onClick={props.onBrowse}>
            Browse…
          </button>
        </span>
      </span>
      <span className="about">{props.about}</span>
    </div>
  );
}

/**
 * A numeric field with a unit suffix (`.meta-fine`), clamped to its range.
 *
 * The raw text lives in local state so typing is never clamped mid-keystroke
 * (e.g. "0.5" in a min-1 field, or clearing the field to retype). The parsed +
 * clamped number is committed on blur or Enter; an empty/invalid draft reverts
 * to the last committed value. Re-syncs from the prop when the committed value
 * changes from outside (a config refresh) — but ONLY while there is no
 * in-progress edit to protect: the `editing` ref is set on the first keystroke
 * and cleared on commit, so an external refresh that lands mid-edit can't wipe
 * the text the user is still typing (the parent's `dirty` ref only flips on
 * commit, so it can't guard this window on its own).
 */
export function NumberRow(props: {
  label: string;
  about: string;
  value: number;
  min: number;
  max: number;
  step: number;
  suffix: string;
  onInput: (value: number) => void;
}): ReactElement {
  const [draft, setDraft] = useState(() => String(props.value));
  // True while the user has typed something not yet committed. While true, an
  // external change to `props.value` must not clobber the in-progress text.
  const editing = useRef(false);

  // Re-sync the text when the committed value changes externally — unless the
  // user is mid-edit, in which case their draft wins until they commit.
  useEffect(() => {
    if (!editing.current) setDraft(String(props.value));
  }, [props.value]);

  const commit = () => {
    editing.current = false;
    const text = draft.trim();
    if (text === '') {
      setDraft(String(props.value)); // empty → revert to last committed value
      return;
    }
    const n = Number(text);
    if (!Number.isFinite(n)) {
      setDraft(String(props.value)); // invalid → revert
      return;
    }
    const clamped = Math.min(props.max, Math.max(props.min, n));
    setDraft(String(clamped));
    // Only commit when the value actually changed — prevents silent rewrites
    // when the user focuses and blurs without editing (e.g. a rounded minute
    // display like "2" for 90 s would commit 120 s).
    if (clamped !== props.value) {
      props.onInput(clamped);
    }
  };

  return (
    <div className="kv as-row">
      <span className="key">{props.label}</span>
      <span className="val">
        <span className="path-wrap">
          <input
            type="number"
            aria-label={props.label}
            value={draft}
            min={props.min}
            max={props.max}
            step={props.step}
            style={{ maxWidth: 150 }}
            onChange={e => {
              editing.current = true;
              setDraft(e.target.value);
            }}
            onBlur={commit}
            onKeyDown={e => {
              if (e.key === 'Enter') commit();
            }}
          />
          {props.suffix !== '' && <span className="meta-fine">{props.suffix}</span>}
        </span>
      </span>
      <span className="about">{props.about}</span>
    </div>
  );
}

/** A plain text field (no browse) — used for the PresentMon command. */
export function TextRow(props: {
  label: string;
  about: string;
  value: string;
  placeholder?: string;
  onInput: (value: string) => void;
}): ReactElement {
  return (
    <div className="kv as-row wide">
      <span className="key">{props.label}</span>
      <span className="val">
        <input
          type="text"
          aria-label={props.label}
          value={props.value}
          placeholder={props.placeholder}
          onChange={e => props.onInput(e.target.value)}
        />
      </span>
      <span className="about">{props.about}</span>
    </div>
  );
}

/** Text that's kept when its field is left, on its own rather than with the rest
 * of the settings. */
export function LabelRow(props: {
  label: string;
  about: string;
  value: string;
  placeholder?: string;
  onCommit: (value: string) => void;
}): ReactElement {
  const [draft, setDraft] = useState<string | null>(null);
  const commit = () => {
    if (draft !== null && draft !== props.value) props.onCommit(draft);
    setDraft(null);
  };
  return (
    <div className="kv as-row">
      <span className="key">{props.label}</span>
      <span className="val">
        <input
          type="text"
          aria-label={props.label}
          value={draft ?? props.value}
          placeholder={props.placeholder}
          onChange={e => setDraft(e.target.value)}
          onBlur={commit}
          onKeyDown={e => {
            if (e.key === 'Enter') commit();
          }}
        />
      </span>
      <span className="about">{props.about}</span>
    </div>
  );
}

/**
 * A hotkey: press the button, then the key. `clash` is what else that key does,
 * when it's taken twice.
 */
export function HotkeyRow(props: {
  label: string;
  about: string;
  value: string;
  clash: string | null;
  onInput: (value: string) => void;
}): ReactElement {
  const [listening, setListening] = useState(false);
  const name = props.value.trim();
  return (
    <div className="kv as-row">
      <span className="key">{props.label}</span>
      <span className="val">
        <span className="row">
          <button
            type="button"
            className={`btn small${listening ? ' teal' : ''}`}
            style={{ minWidth: 92 }}
            aria-label={`${props.label}: ${listening ? 'press a key' : name === '' ? 'off' : keyCap(name)}`}
            onClick={() => setListening(true)}
            onBlur={() => setListening(false)}
            onKeyDown={e => {
              if (!listening) return;
              e.preventDefault();
              e.stopPropagation();
              if (e.key === 'Escape') return setListening(false);
              const picked = keyName(e.code);
              if (picked === null) return;
              setListening(false);
              props.onInput(picked);
            }}
          >
            {listening ? 'Press a key…' : name === '' ? 'Off' : keyCap(name)}
          </button>
          {name !== '' && !listening && (
            <button
              type="button"
              className="btn small ghost"
              aria-label={`Turn off ${props.label}`}
              onClick={() => props.onInput('')}
            >
              Turn off
            </button>
          )}
        </span>
      </span>
      <span className="about">
        {props.clash !== null && (
          <b style={{ color: 'var(--amber, #ffc65c)' }}>Also used for {props.clash}. Pick another key. </b>
        )}
        {props.about}
      </span>
    </div>
  );
}
