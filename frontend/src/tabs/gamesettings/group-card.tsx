/**
 * A collapsible group card with the "{n} settings, {subtitle}" header and the
 * keyboard-accessible caret toggle. Split out of `GameSettings.tsx`; pure
 * presentational — the rows arrive via a render callback so the tab file owns
 * the per-row value/staging wiring.
 */
import type { ReactElement } from 'react';
import type { SettingRow } from '../../lib/api';

export function GroupCard(props: {
  title: string;
  subtitle: string;
  rows: SettingRow[];
  collapsed: boolean;
  onToggle: () => void;
  renderRow: (row: SettingRow) => ReactElement;
}): ReactElement {
  return (
    <div className={props.collapsed ? 'card group-card collapsed' : 'card group-card'}>
      <div
        className="group-head clickable"
        role="button"
        tabIndex={0}
        aria-expanded={props.collapsed ? 'false' : 'true'}
        onClick={props.onToggle}
        onKeyDown={e => {
          if (e.key === 'Enter' || e.key === ' ') {
            e.preventDefault();
            props.onToggle();
          }
        }}
      >
        <span className="caret" aria-hidden="true">
          <svg
            width="12"
            height="12"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="2.6"
            strokeLinecap="round"
            strokeLinejoin="round"
          >
            <polyline points="6 9 12 15 18 9" />
          </svg>
        </span>
        <h3>{props.title}</h3>
        <span className="muted group-sub">
          {props.rows.length} settings, {props.subtitle}
        </span>
      </div>
      <div className="group-body">{props.rows.map(props.renderRow)}</div>
    </div>
  );
}