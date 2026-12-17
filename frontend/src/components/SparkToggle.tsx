import { useStore, type SparkMode } from '../state';

const MODES: { id: SparkMode; label: string }[] = [
  { id: 'flow', label: 'Flow' },
  { id: 'bars', label: 'Bars' },
  { id: 'dots', label: 'Dots' },
];

/**
 * Flow / Bars / Dots switch. Bound to the store, so it restyles BOTH the
 * stat-tile sparklines and the big frame-time graph (the toggle is one
 * rendering mode for the whole dashboard).
 */
export function SparkToggle() {
  const { sparkMode, setSparkMode } = useStore();
  return (
    <div className="sparktoggle">
      {MODES.map(m => (
        <button
          key={m.id}
          type="button"
          className={sparkMode === m.id ? 'on' : ''}
          aria-pressed={sparkMode === m.id}
          onClick={() => setSparkMode(m.id)}
        >
          {m.label}
        </button>
      ))}
    </div>
  );
}