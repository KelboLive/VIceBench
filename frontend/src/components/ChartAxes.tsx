/** The labels of a chart, over its drawing: in HTML, so they don't stretch with it. */
import type { ReactElement } from 'react';

export interface AxisLabel {
  /** Percent of the way across, or down. */
  at: number;
  label: string | number;
}

export function ChartAxes({ height, x, y }: { height: number; x: AxisLabel[]; y: AxisLabel[] }): ReactElement {
  return (
    <>
      <div className="axis-y" style={{ height }}>
        {y.map(({ at, label }) => (
          <span key={label} style={{ top: `${at.toFixed(2)}%` }}>
            {label}
          </span>
        ))}
      </div>
      <div className="axis-x">
        {x.map(({ at, label }, i) => (
          <span key={i} style={{ left: `${at.toFixed(2)}%` }}>
            {label}
          </span>
        ))}
      </div>
    </>
  );
}
