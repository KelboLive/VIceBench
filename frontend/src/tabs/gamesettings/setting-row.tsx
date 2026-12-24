/**
 * One setting on one line: its name, what it does in short, whether it's been
 * changed, and its value. The layer's full description, and the variable that
 * overrides it, open under it from the info button. Split out of
 * `GameSettings.tsx`; the change arrives as a callback prop carrying the RAW ini
 * token (never the numeric value).
 */
import { useId, useState, type ReactElement } from 'react';
import type { SettingRow } from '../../lib/api';
import { Dropdown, type DDOption } from '../../components/Dropdown';
import { Pill } from '../../components/Pill';
import { dispVal } from '../../lib/format';
import { inShort, saysMore } from './meta';

export function SettingRowCard(props: {
  row: SettingRow;
  /** The backend's pending token for this key; '' means Default. */
  value: string;
  /** True while a command is in flight — disables the control. */
  disabled: boolean;
  onSet: (token: string) => void;
}): ReactElement {
  const { row } = props;
  const [open, setOpen] = useState(false);
  const moreId = useId();
  // Option value is the RAW token (Choice.text); the label is display-formatted.
  const options: DDOption[] = [
    { value: '', label: 'Default' },
    ...row.choices.map(c => ({ value: c.text, label: dispVal(c.text) })),
  ];

  return (
    <div className="gs-row">
      <div className="gs-row-top">
        <span className="key">{row.label}</span>
        <span className="gs-short">{inShort(row)}</span>
        {props.value !== '' && <Pill tone="accent">Changed</Pill>}
        {saysMore(row) && <button
          type="button"
          className="gs-info"
          aria-label={`More about ${row.label}`}
          aria-expanded={open}
          aria-controls={moreId}
          onClick={() => setOpen(o => !o)}
        >
          <svg aria-hidden="true" width="20" height="20" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round">
            <circle cx="10" cy="10" r="8" />
            <path d="M10 9v5M10 6v.1" />
          </svg>
        </button>}
        <span className="val">
          <Dropdown
            value={props.value}
            options={options}
            onChange={props.onSet}
            disabled={props.disabled}
            ariaLabel={row.label}
          />
        </span>
      </div>
      {open && (
        <span className="about" id={moreId}>
          {row.about}
          {row.env !== null && (
            <span className="env-line">
              Its environment variable is <span className="env-name">{row.env}</span>
            </span>
          )}
        </span>
      )}
    </div>
  );
}
