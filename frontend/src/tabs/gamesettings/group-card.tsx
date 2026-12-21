/**
 * A collapsible group card with the "{n} settings, {subtitle}" header and the
 * keyboard-accessible caret toggle. Split out of `GameSettings.tsx`; pure
 * presentational — the rows arrive via a render callback so the tab file owns
 * the per-row value/staging wiring. The disclosure head/body itself is the
 * shared `components/Disclosure` component.
 */
import type { ReactElement } from 'react';
import type { SettingRow } from '../../lib/api';
import { Disclosure } from '../../components/Disclosure';

export function GroupCard(props: {
  title: string;
  subtitle: string;
  rows: SettingRow[];
  collapsed: boolean;
  onToggle: () => void;
  renderRow: (row: SettingRow) => ReactElement;
}): ReactElement {
  return (
    <Disclosure
      title={props.title}
      subtitle={`${props.rows.length} settings, ${props.subtitle}`}
      collapsed={props.collapsed}
      onToggle={props.onToggle}
    >
      {props.rows.map(props.renderRow)}
    </Disclosure>
  );
}