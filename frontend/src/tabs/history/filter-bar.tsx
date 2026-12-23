/**
 * The History filter bar: free-text search (scene, runner, build, driver, or
 * GPU name), a scene dropdown, and a date-range preset dropdown. Purely a view over
 * `HistoryFilters` — `History.tsx` owns the state and does the actual
 * filtering (`helpers.filterHistory`) against `state.history`.
 */
import type { ReactElement } from 'react';
import { Dropdown, type DDOption } from '../../components/Dropdown';
import { SearchIcon } from '../../components/EmptyNote';
import type { HistoryDateRange, HistoryFilters } from './helpers';

const DATE_RANGE_OPTIONS: DDOption[] = [
  { value: 'all', label: 'All time' },
  { value: '7d', label: 'Last 7 days' },
  { value: '30d', label: 'Last 30 days' },
];

export function FilterBar({
  filters,
  scenes,
  onChange,
}: {
  filters: HistoryFilters;
  /** Distinct scene names in the full (unfiltered) history. */
  scenes: string[];
  onChange: (next: HistoryFilters) => void;
}): ReactElement {
  const sceneOptions: DDOption[] = [
    { value: '', label: 'All scenes' },
    ...scenes.map(s => ({ value: s, label: s })),
  ];

  return (
    <div className="subbar">
      <span className="search-wrap">
        <SearchIcon />
        <input
          type="text"
          aria-label="Search history"
          placeholder="Search scene, runner, build, driver, GPU…"
          value={filters.search}
          onChange={e => onChange({ ...filters, search: e.target.value })}
        />
      </span>
      <Dropdown
        value={filters.scene}
        options={sceneOptions}
        onChange={v => onChange({ ...filters, scene: v })}
        ariaLabel="Filter by scene"
        buttonLabel={filters.scene === '' ? 'All scenes' : filters.scene}
      />
      <Dropdown
        value={filters.dateRange}
        options={DATE_RANGE_OPTIONS}
        onChange={v => onChange({ ...filters, dateRange: v as HistoryDateRange })}
        ariaLabel="Filter by date range"
      />
    </div>
  );
}
