/**
 * A collapsible tier wrapping a handful of the tab's own `.card` sections —
 * the App settings equivalent of `gamesettings/group-card.tsx`, adapted for
 * this tab's shape: GameSettings groups rows under one shared card chrome,
 * but App settings' nine cards are already full `.card`s in their own right,
 * so nesting another full card around them would double up the border/
 * background. `.as-tier` (globals.css) keeps the wrapper quiet — a dashed
 * outline, same spirit as the old "Diagnostics & support" affordance this
 * replaces — so the cards inside still read as the primary surface. The
 * disclosure head/body itself is still the shared `components/Disclosure`.
 */
import type { ReactElement, ReactNode } from 'react';
import { Disclosure } from '../../components/Disclosure';

export function TierGroup(props: {
  title: string;
  subtitle: string;
  collapsed: boolean;
  onToggle: () => void;
  children: ReactNode;
}): ReactElement {
  return (
    <Disclosure
      title={props.title}
      subtitle={props.subtitle}
      collapsed={props.collapsed}
      onToggle={props.onToggle}
      className="as-tier"
    >
      {props.children}
    </Disclosure>
  );
}
