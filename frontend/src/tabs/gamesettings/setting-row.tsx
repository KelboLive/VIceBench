/**
 * One registry setting row: label + restart badge, the themed value dropdown,
 * and the about + env-override line. Split out of `GameSettings.tsx`; pure
 * presentational, the change arrives as a callback prop carrying the RAW ini
 * token (never the numeric value).
 */
import type { ReactElement } from 'react';
import type { SettingRow } from '../../lib/api';
import { Dropdown, type DDOption } from '../../components/Dropdown';
import { dispVal } from '../../lib/format';

export function SettingRowCard(props: {
  row: SettingRow;
  /** The backend's pending token for this key; '' means Default. */
  value: string;
  /** True while a command is in flight — disables the control. */
  disabled: boolean;
  onSet: (token: string) => void;
}): ReactElement {
  const { row } = props;
  const restart = row.when.kind === 'start';
  // Option value is the RAW token (Choice.text); the label is display-formatted.
  const options: DDOption[] = [
    { value: '', label: 'Default' },
    ...row.choices.map(c => ({ value: c.text, label: dispVal(c.text) })),
  ];

  return (
    <div className={restart ? 'gs-row restart' : 'gs-row'}>
      <div className="gs-row-top">
        <span className="key">
          {row.label}
          {restart && (
            <span className="badge-restart" title={row.when.reason ?? undefined}>
              restart
            </span>
          )}
        </span>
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
      <span className="about">
        {row.about}
        {row.env !== null && (
          <span className="env-line">
            Overridable via <span className="env-name">{row.env}</span>
          </span>
        )}
      </span>
    </div>
  );
}