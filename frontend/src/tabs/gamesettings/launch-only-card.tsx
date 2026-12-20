/**
 * The "Set at launch, not here" card: the launch-only settings, each with its
 * label, the launch-option explanation and the env-override line. Split out
 * of `GameSettings.tsx`; pure presentational.
 */
import type { ReactElement } from 'react';
import type { LaunchOnlyRow } from '../../lib/api';
import { Pill } from '../../components/Pill';

export function LaunchOnlyCard({
  items,
  layerName,
}: {
  items: LaunchOnlyRow[];
  /** The active layer's display name — the launcher that passes these options. */
  layerName: string;
}): ReactElement {
  return (
    <div className="card">
      <div className="ini-head">
        <h3>Set at launch, not here</h3>
        <span className="spacer" />
        <Pill>
          {items.length} Key{items.length === 1 ? '' : 's'}
        </Pill>
      </div>
      {items.map(item => (
        <div className="kv" key={item.label}>
          <span className="key">{item.label}</span>
          <span className="val">
            <span className="muted" style={{ fontSize: 12.5 }}>
              These are passed as a launch option (by the {layerName} launcher, or its
              environment variable) instead — change them there.
            </span>
          </span>
          <span className="about">
            {item.about}
            {item.env !== null && (
              <span className="env-line">
                Overridable via <span className="env-name">{item.env}</span>
              </span>
            )}
          </span>
        </div>
      ))}
    </div>
  );
}