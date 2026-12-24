/**
 * The saved-scenes list, virtualized the same way `RunsTable` virtualizes
 * History (see `../history/runs-table.tsx`): a bounded, scrollable viewport
 * with `@tanstack/react-virtual` absolutely positioning each row and
 * `measureElement` correcting the estimated height to each row's real one —
 * scene rows vary in height (the metadata-pill line is conditional, the
 * route/freecam pills and the per-scene action buttons differ per row), so
 * dynamic measurement matters here too.
 *
 * `SceneItem` itself is untouched — each virtual item just wraps one in the
 * same absolutely-positioned shell `RunsTable` uses for `Row`.
 */
import { useRef, type ReactElement } from 'react';
import { useVirtualizer } from '@tanstack/react-virtual';
import type { SceneRow } from '../../lib/api';
import { SceneItem } from './scene-item';

/** Estimated row height (px) for the virtualizer's first layout pass — it
 *  then measures each row's real height and corrects itself. Scene rows run
 *  taller than history rows on average (the optional pill line), hence the
 *  larger estimate than `runs-table.tsx`'s. */
const ESTIMATED_ROW_HEIGHT = 96;
/** Reproduces `.scene-item`'s own `margin-bottom: 8px`, since absolutely
 *  positioned rows can't rely on it to space themselves. */
const ROW_GAP = 8;

/** One saved scene plus everything its row needs — computed per-scene by the
 *  caller (`Scenes.tsx`), which alone knows the layer/runner/rename state a
 *  row depends on. */
export interface ScenesListRow {
  scene: SceneRow;
  renaming: boolean;
  layerName: string | null;
  needsSetup: boolean;
  onSetup: () => void;
  onBenchmark: () => void;
  onDrive: () => void;
  onFly: () => void;
  onExport: () => void;
  onDelete: () => void;
  onStartRename: () => void;
  onCommitRename: (newName: string) => void;
}

export function ScenesList({
  rows,
  canBenchmark,
  keroseneInstalled,
  busy,
  renameDraft,
  onRenameDraft,
  onCancelRename,
}: {
  rows: ScenesListRow[];
  /** Nothing else is running in the game. */
  canBenchmark: boolean;
  /** `null` while that isn't known. */
  keroseneInstalled: boolean | null;
  busy: boolean;
  /** The inline rename editor's current draft text — shared across rows
   *  since only one can be renaming at a time. */
  renameDraft: string;
  onRenameDraft: (value: string) => void;
  onCancelRename: () => void;
}): ReactElement {
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => ESTIMATED_ROW_HEIGHT,
    overscan: 8,
    // jsdom (and any environment without real layout) reports a 0×0
    // bounding rect before the first ResizeObserver callback, which would
    // otherwise compute an empty visible range — matches the viewport's
    // `max-height` (.scenes-rows-viewport) so the initial range is sane both
    // in tests and on first paint.
    initialRect: { width: 0, height: 560 },
  });

  return (
    <div className="scenes-rows-viewport" ref={scrollRef}>
      <div style={{ position: 'relative', height: virtualizer.getTotalSize(), width: '100%' }}>
        {virtualizer.getVirtualItems().map(item => {
          const row = rows[item.index];
          return (
            <div
              key={row.scene.name}
              ref={virtualizer.measureElement}
              data-index={item.index}
              style={{
                position: 'absolute',
                top: 0,
                left: 0,
                width: '100%',
                paddingBottom: ROW_GAP,
                transform: `translateY(${item.start}px)`,
              }}
            >
              <SceneItem
                scene={row.scene}
                canBenchmark={canBenchmark}
                busy={busy}
                renaming={row.renaming}
                renameDraft={renameDraft}
                layerName={row.layerName}
                needsSetup={row.needsSetup}
                keroseneInstalled={keroseneInstalled}
                onSetup={row.onSetup}
                onBenchmark={row.onBenchmark}
                onDrive={row.onDrive}
                onFly={row.onFly}
                onExport={row.onExport}
                onDelete={row.onDelete}
                onStartRename={row.onStartRename}
                onCommitRename={row.onCommitRename}
                onCancelRename={onCancelRename}
                onRenameDraft={onRenameDraft}
              />
            </div>
          );
        })}
      </div>
    </div>
  );
}
