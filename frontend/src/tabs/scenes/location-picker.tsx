/**
 * The location catalog picker: a searchable, two-level (Region → Category)
 * browse list over the bundled location catalog — ~1,900 rows, too many for
 * `catalog-picker.tsx`'s single flat category axis (which works fine at the
 * vehicle/weapon picker's ~360/260-row scale, see that file's own docs) to
 * group sanely. Reached from the "Browse locations…" button next to Capture
 * Position in `pending-card.tsx`'s "Starting state" row.
 *
 * Picking a row stamps its `(x, y)` straight onto the pending scene's
 * captured state (through the same `update_scene_state` path Capture
 * Position uses), tags `location_catalog_id` so a later successful,
 * manually-confirmed run can promote the location to Confirmed (see
 * `location_confirmations.rs`), AND tries to teleport the player there right
 * now (`teleport_to_catalog_location` — reuses the plugin's existing
 * `teleport` action, the same one checkpoint/scene-replay already uses).
 * There is no separate "resolve" round trip and no "Give now"/"Spawn now"
 * action — a location isn't an in-game item to equip immediately, just a
 * starting position. One combined action rather than a two-button split:
 * the field-fill always happens regardless of whether the teleport itself
 * lands, so there's no case where a person would want one but not the
 * other — just a position recorded, or a position recorded AND a teleport,
 * success/failure distinguished by the toast the command surfaces.
 *
 * A row with no `(x, y)` (the source has none for it — never invented, see
 * `location_catalog.rs`'s module docs) is muted and not pickable, same
 * "needs something this picker can't give it" convention
 * `catalog-picker.tsx` uses for a non-resolvable vehicle/weapon row.
 */
import { useEffect, useMemo, useRef, useState, type ReactElement } from 'react';
import { useVirtualizer } from '@tanstack/react-virtual';
import type { LocationCatalogEntry } from '../../lib/api';
import { Modal } from '../../components/Modal';
import { Pill } from '../../components/Pill';
import { Tooltip } from '../../components/Tooltip';

const UNREGIONED = 'Unregioned';
const ALL_REGIONS = 'All regions';
const ALL_CATEGORIES = 'All';

const CATEGORY_LABELS: Record<string, string> = {
  landmark: 'Landmarks',
  nature: 'Nature',
  transport: 'Transport',
  business: 'Businesses',
};

function categoryLabel(category: string): string {
  return CATEGORY_LABELS[category] ?? category;
}

function norm(s: string): string {
  return s.toLowerCase();
}

const ESTIMATED_ROW_HEIGHT = 52;
const SEARCH_DEBOUNCE_MS = 120;

export function LocationPickerModal(props: {
  rows: LocationCatalogEntry[] | null;
  onClose: () => void;
  onUseForScene: (row: LocationCatalogEntry) => void;
}): ReactElement {
  const { rows } = props;
  const searchRef = useRef<HTMLInputElement | null>(null);

  const [searchDraft, setSearchDraft] = useState('');
  const [search, setSearch] = useState('');
  const [region, setRegion] = useState<string>(ALL_REGIONS);
  const [category, setCategory] = useState<string>(ALL_CATEGORIES);
  const [focusedIndex, setFocusedIndex] = useState(0);

  useEffect(() => {
    const t = window.setTimeout(() => setSearch(searchDraft), SEARCH_DEBOUNCE_MS);
    return () => window.clearTimeout(t);
  }, [searchDraft]);

  // Region groups, each with its own row count — "Unregioned" for a row with
  // no region (see `location_catalog.rs`'s module docs for why that's an
  // honest bucket, not a dropped record), sorted after the named regions.
  const regions = useMemo(() => {
    if (rows === null) return [];
    const counts = new Map<string, number>();
    for (const r of rows) counts.set(r.region ?? UNREGIONED, (counts.get(r.region ?? UNREGIONED) ?? 0) + 1);
    const named = Array.from(counts.entries())
      .filter(([name]) => name !== UNREGIONED)
      .sort((a, b) => a[0].localeCompare(b[0]));
    const unregioned = counts.get(UNREGIONED);
    return unregioned !== undefined ? [...named, [UNREGIONED, unregioned] as [string, number]] : named;
  }, [rows]);

  // Category chips, scoped to the selected region — same two-tier pattern
  // `catalog-picker.tsx` uses for its single category row, just computed
  // against the region-filtered subset instead of the whole catalog.
  const regionFiltered = useMemo(() => {
    if (rows === null) return [];
    if (region === ALL_REGIONS) return rows;
    return rows.filter(r => (r.region ?? UNREGIONED) === region);
  }, [rows, region]);

  const categories = useMemo(() => {
    const counts = new Map<string, number>();
    for (const r of regionFiltered) counts.set(r.category, (counts.get(r.category) ?? 0) + 1);
    return Array.from(counts.entries()).sort((a, b) => categoryLabel(a[0]).localeCompare(categoryLabel(b[0])));
  }, [regionFiltered]);

  // Search runs across the WHOLE catalog regardless of region/category — a
  // parallel path to browsing, same as the vehicle/weapon picker's search.
  const filtered = useMemo(() => {
    if (rows === null) return [];
    const q = norm(search.trim());
    const scoped = q === '' ? regionFiltered : rows;
    return scoped.filter(r => {
      if (q === '') {
        return category === ALL_CATEGORIES || r.category === category;
      }
      return (
        norm(r.name).includes(q) ||
        norm(r.region ?? UNREGIONED).includes(q) ||
        norm(categoryLabel(r.category)).includes(q)
      );
    });
  }, [rows, regionFiltered, search, category]);

  useEffect(() => {
    setFocusedIndex(i => Math.min(i, Math.max(0, filtered.length - 1)));
  }, [filtered.length]);

  // Switching region resets the category scope — a category chip from the
  // old region's subset may not even exist in the new one.
  useEffect(() => {
    setCategory(ALL_CATEGORIES);
  }, [region]);

  const scrollRef = useRef<HTMLDivElement | null>(null);
  const virtualizer = useVirtualizer({
    count: filtered.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => ESTIMATED_ROW_HEIGHT,
    overscan: 10,
    initialRect: { width: 0, height: 420 },
  });

  useEffect(() => {
    virtualizer.scrollToIndex(focusedIndex, { align: 'auto' });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [focusedIndex]);

  useEffect(() => {
    searchRef.current?.focus();
  }, []);

  const applyUseForScene = (row: LocationCatalogEntry) => {
    props.onUseForScene(row);
    props.onClose();
  };

  const onSearchKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      setFocusedIndex(i => Math.min(filtered.length - 1, i + 1));
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      setFocusedIndex(i => Math.max(0, i - 1));
    } else if (e.key === 'Enter') {
      e.preventDefault();
      const row = filtered[focusedIndex];
      if (row !== undefined && row.x !== null && row.y !== null) applyUseForScene(row);
    }
  };

  return (
    <Modal title="Choose a location" onClose={props.onClose}>
      <div className="card catalog-picker">
        <div className="row" style={{ justifyContent: 'space-between', alignItems: 'baseline' }}>
          <h3 className="m-0">Choose a location</h3>
          <span className="meta-fine">
            {rows === null ? 'Loading…' : `${filtered.length} of ${rows.length}`}
          </span>
        </div>

        <input
          ref={searchRef}
          type="text"
          className="catalog-picker-search mt-10"
          placeholder="Search locations by name, region, category…"
          value={searchDraft}
          onChange={e => setSearchDraft(e.target.value)}
          onKeyDown={onSearchKeyDown}
          aria-label="Search locations"
        />

        {regions.length > 1 && (
          <div className="catalog-picker-categories mt-8">
            <button
              type="button"
              className={`catalog-picker-category${region === ALL_REGIONS ? ' selected' : ''}`}
              onClick={() => setRegion(ALL_REGIONS)}
            >
              {ALL_REGIONS} · {rows?.length ?? 0}
            </button>
            {regions.map(([name, count]) => (
              <button
                key={name}
                type="button"
                className={`catalog-picker-category${region === name ? ' selected' : ''}`}
                onClick={() => setRegion(name)}
              >
                {name} · {count}
              </button>
            ))}
          </div>
        )}

        {categories.length > 1 && (
          <div className="catalog-picker-categories mt-8">
            <button
              type="button"
              className={`catalog-picker-category${category === ALL_CATEGORIES ? ' selected' : ''}`}
              onClick={() => setCategory(ALL_CATEGORIES)}
            >
              {ALL_CATEGORIES} · {regionFiltered.length}
            </button>
            {categories.map(([name, count]) => (
              <button
                key={name}
                type="button"
                className={`catalog-picker-category${category === name ? ' selected' : ''}`}
                onClick={() => setCategory(name)}
              >
                {categoryLabel(name)} · {count}
              </button>
            ))}
          </div>
        )}

        <div className="catalog-picker-rows mt-10" ref={scrollRef} role="listbox" aria-label="location results">
          {rows !== null && filtered.length === 0 && (
            <p className="group-sub" style={{ padding: '12px 4px' }}>
              Nothing matches — try a different search, region, or category.
            </p>
          )}
          <div style={{ position: 'relative', height: virtualizer.getTotalSize(), width: '100%' }}>
            {virtualizer.getVirtualItems().map(item => {
              const row = filtered[item.index];
              const isFocused = item.index === focusedIndex;
              const pickable = row.x !== null && row.y !== null;
              return (
                <div
                  key={row.source_id}
                  ref={virtualizer.measureElement}
                  data-index={item.index}
                  style={{
                    position: 'absolute',
                    top: 0,
                    left: 0,
                    width: '100%',
                    paddingBottom: 6,
                    transform: `translateY(${item.start}px)`,
                  }}
                >
                  <div
                    role="option"
                    aria-selected={isFocused}
                    aria-disabled={!pickable}
                    className={[
                      'scene-item',
                      'catalog-picker-row',
                      isFocused ? 'selected' : '',
                      pickable ? '' : 'catalog-picker-row-muted',
                    ]
                      .filter(Boolean)
                      .join(' ')}
                    onMouseEnter={() => setFocusedIndex(item.index)}
                  >
                    <div style={{ minWidth: 0, flex: 1 }}>
                      <div className="name" style={{ overflow: 'hidden', textOverflow: 'ellipsis' }}>
                        {row.name}
                        {row.status === 'Confirmed' ? (
                          <Tooltip content="A past run landed here and was manually confirmed — see App Settings' third-party credits for what that does and doesn't prove.">
                            <Pill tone="good" className="ml-8">
                              Confirmed
                            </Pill>
                          </Tooltip>
                        ) : (
                          <Tooltip content="Community-mapped position, never verified against the real game — stand here and run it once to promote it.">
                            <Pill tone="warn" className="ml-8">
                              Approximate
                            </Pill>
                          </Tooltip>
                        )}
                      </div>
                      <div className="meta" title={row.raw_address ?? undefined}>
                        {row.region ?? UNREGIONED} · {categoryLabel(row.category)}
                      </div>
                      {!pickable && (
                        <div className="catalog-picker-capture-note">
                          No position in the source data — not usable to set a scene's start
                        </div>
                      )}
                    </div>
                    {pickable && (
                      <div className="row" style={{ gap: 6, flexShrink: 0 }}>
                        <Tooltip content="Teleports you here now using only this location's x/y — an approximate drop, not a guaranteed landing. Stand here and Capture Position once to lock in the real height and heading.">
                          <button type="button" className="btn small ghost" onClick={() => applyUseForScene(row)}>
                            Teleport here
                          </button>
                        </Tooltip>
                      </div>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        </div>

        <p className="meta-fine mt-8">
          Enter teleports to the highlighted row · Esc closes · this is an approximate drop, not a guaranteed landing
          — only x/y come from this source, so height and heading stay whatever the scene already had; stand there
          and Capture Position once to fine-tune them.
        </p>
      </div>
    </Modal>
  );
}
