/**
 * The vehicle/weapon catalog picker: a searchable, category-filterable,
 * virtualized browse list over the verified catalog, reached from the
 * "Vehicle name"/"Weapon name" fields in `pending-card.tsx`'s Advanced setup
 * group. Replaces typing a name blind — the one thing pending-card.tsx used
 * to ask for with no list, no dropdown, no autocomplete — with a list you
 * can actually search and see before committing to anything.
 *
 * Every row carries one of two actions, both only for a `resolvable` row:
 * - "Use for this scene" — resolves the name through the same verified
 *   catalog `resolve_vehicle_name`/`resolve_weapon_name` already use and
 *   stamps it onto the pending scene's state (unchanged path — see
 *   `Scenes.tsx`'s `resolveVehicle`/`resolveWeapon`). Closes the picker.
 * - "Give now" / "Spawn now" — fires the matching native call immediately
 *   (`give_weapon_by_name`/`spawn_vehicle_by_name`), so the person can
 *   confirm the item is actually right in-game before building the rest of
 *   the scene around it. A pure in-game side effect: it never touches the
 *   scene's saved state, so trying three vehicles before settling on one
 *   never leaves a stray name behind. Stays open — picking is often
 *   iterative ("try this one... no, that one").
 * A non-resolvable row (needs Kerosene's own Capture flow instead) renders
 * muted with an inline explanation, and does neither — no dead-end click, no
 * tooltip-only hint to miss.
 */
import { useEffect, useMemo, useRef, useState, type ReactElement } from 'react';
import { useVirtualizer } from '@tanstack/react-virtual';
import { PluginLink } from '../../components/PluginLink';
import type { PluginRow } from '../../lib/plugins';
import { Modal } from '../../components/Modal';

/** One row's data, normalized from either `VehicleCatalogEntry` or
 * `WeaponCatalogEntry` by the caller — this component knows nothing about
 * the two wire shapes' different extra fields (vehicles carry `title`,
 * weapons carry `maker`/`class`/`caliber`), only this common shape. */
export interface CatalogPickerItem {
  /** What gets typed into the name field / resolved / given / spawned. Not
   * unique by itself — vehicle names repeat across categories (e.g.
   * "coquette4" is both Super and Police & Service) — `key` is. */
  name: string;
  /** What the row shows as its title (a nicer catalog title when the
   * backend has one, else the same as `name`). */
  label: string;
  key: string;
  category: string;
  /** Secondary descriptor line (weapon maker/class/caliber joined); `null`
   * when the catalog has nothing more to say (vehicles). */
  meta: string | null;
  resolvable: boolean;
}

const ESTIMATED_ROW_HEIGHT = 52;
const SEARCH_DEBOUNCE_MS = 120;

function norm(s: string): string {
  return s.toLowerCase();
}

export function CatalogPickerModal(props: {
  title: string;
  /** "vehicle" / "weapon" — only used for placeholder/empty-state copy. */
  noun: string;
  rows: CatalogPickerItem[] | null;
  onClose: () => void;
  onUseForScene: (name: string) => void;
  /** Leave out where there's nothing to try in the game. */
  onGiveNow?: (name: string) => void;
  giveNowLabel?: string;
  giveNowDisabled?: boolean;
  /** The plugin that has to be installed for it. */
  giveNowNeeds?: PluginRow | null;
}): ReactElement {
  const { rows } = props;
  const searchRef = useRef<HTMLInputElement | null>(null);

  const [searchDraft, setSearchDraft] = useState('');
  const [search, setSearch] = useState('');
  const [category, setCategory] = useState<string>('All');
  const [focusedIndex, setFocusedIndex] = useState(0);

  // Debounced search: 361/260-row substring filtering is cheap enough to run
  // on every keystroke, but a short debounce still smooths out fast typing
  // (the filtered list reflowing the virtualizer on every single keystroke
  // is the only thing worth avoiding here).
  useEffect(() => {
    const t = window.setTimeout(() => setSearch(searchDraft), SEARCH_DEBOUNCE_MS);
    return () => window.clearTimeout(t);
  }, [searchDraft]);

  const categories = useMemo(() => {
    if (rows === null) return [];
    const counts = new Map<string, number>();
    for (const r of rows) counts.set(r.category, (counts.get(r.category) ?? 0) + 1);
    return Array.from(counts.entries()).sort((a, b) => a[0].localeCompare(b[0]));
  }, [rows]);

  const filtered = useMemo(() => {
    if (rows === null) return [];
    const q = norm(search.trim());
    return rows.filter(r => {
      if (category !== 'All' && r.category !== category) return false;
      if (q === '') return true;
      return (
        norm(r.label).includes(q) ||
        norm(r.name).includes(q) ||
        norm(r.category).includes(q) ||
        (r.meta !== null && norm(r.meta).includes(q))
      );
    });
  }, [rows, search, category]);

  // Clamp the keyboard cursor whenever the filtered list changes shape (a
  // new search/category can shrink it out from under the current index).
  useEffect(() => {
    setFocusedIndex(i => Math.min(i, Math.max(0, filtered.length - 1)));
  }, [filtered.length]);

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

  // Modal itself focuses the first focusable element on open and restores
  // focus to whatever opened the picker (the "Browse…" button) on close —
  // this just steers that initial focus onto the search box specifically,
  // the one dialog in the app backed by a real search-as-you-browse list.
  useEffect(() => {
    searchRef.current?.focus();
  }, []);

  const applyUseForScene = (name: string) => {
    props.onUseForScene(name);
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
      if (row !== undefined && row.resolvable) applyUseForScene(row.name);
    }
  };

  return (
    <Modal title={props.title} onClose={props.onClose}>
      <div className="card catalog-picker">
        <div className="row" style={{ justifyContent: 'space-between', alignItems: 'baseline' }}>
          <h3 className="m-0">{props.title}</h3>
          <span className="meta-fine">
            {rows === null ? 'Loading…' : `${filtered.length} of ${rows.length}`}
          </span>
        </div>

        {props.giveNowNeeds != null && (
          <p className="meta-fine mt-8">
            “{props.giveNowLabel}” needs{' '}
            {props.giveNowNeeds === 'plugin-kerosene' ? 'Kerosene' : 'the VIceBench plugin'}.{' '}
            <PluginLink plugin={props.giveNowNeeds}>Install it</PluginLink>
          </p>
        )}

        <input
          ref={searchRef}
          type="text"
          className="catalog-picker-search mt-10"
          placeholder={`Search ${props.noun}s by name, category${props.noun === 'weapon' ? ', maker' : ''}…`}
          value={searchDraft}
          onChange={e => setSearchDraft(e.target.value)}
          onKeyDown={onSearchKeyDown}
          aria-label={`Search ${props.noun}s`}
        />

        {categories.length > 1 && (
          <div className="catalog-picker-categories mt-8">
            <button
              type="button"
              className={`catalog-picker-category${category === 'All' ? ' selected' : ''}`}
              onClick={() => setCategory('All')}
            >
              All · {rows?.length ?? 0}
            </button>
            {categories.map(([name, count]) => (
              <button
                key={name}
                type="button"
                className={`catalog-picker-category${category === name ? ' selected' : ''}`}
                onClick={() => setCategory(name)}
              >
                {name} · {count}
              </button>
            ))}
          </div>
        )}

        <div className="catalog-picker-rows mt-10" ref={scrollRef} role="listbox" aria-label={`${props.noun} results`}>
          {rows !== null && filtered.length === 0 && (
            <p className="group-sub" style={{ padding: '12px 4px' }}>
              Nothing matches — try a different search or category.
            </p>
          )}
          <div style={{ position: 'relative', height: virtualizer.getTotalSize(), width: '100%' }}>
            {virtualizer.getVirtualItems().map(item => {
              const row = filtered[item.index];
              const isFocused = item.index === focusedIndex;
              return (
                <div
                  key={row.key}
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
                    aria-disabled={!row.resolvable}
                    className={[
                      'scene-item',
                      'catalog-picker-row',
                      isFocused ? 'selected' : '',
                      row.resolvable ? '' : 'catalog-picker-row-muted',
                    ]
                      .filter(Boolean)
                      .join(' ')}
                    onMouseEnter={() => setFocusedIndex(item.index)}
                  >
                    <div style={{ minWidth: 0, flex: 1 }}>
                      <div className="name" style={{ overflow: 'hidden', textOverflow: 'ellipsis' }}>
                        {row.label}
                      </div>
                      <div className="meta">
                        {row.category}
                        {row.meta !== null && row.meta !== '' ? ` · ${row.meta}` : ''}
                      </div>
                      {!row.resolvable && (
                        <div className="catalog-picker-capture-note">
                          Needs Capture — not resolvable by name
                        </div>
                      )}
                    </div>
                    {row.resolvable && (
                      <div className="row" style={{ gap: 6, flexShrink: 0 }}>
                        {props.onGiveNow !== undefined && (
                          <button
                            type="button"
                            className="btn small ghost"
                            disabled={props.giveNowDisabled}
                            onClick={() => props.onGiveNow?.(row.name)}
                          >
                            {props.giveNowLabel}
                          </button>
                        )}
                        <button
                          type="button"
                          className="btn small ghost"
                          onClick={() => applyUseForScene(row.name)}
                        >
                          Use for this scene
                        </button>
                      </div>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        </div>

        <p className="meta-fine mt-8">
          Enter uses the highlighted row for this scene · Esc closes · capture-only rows are muted and need
          Kerosene&rsquo;s own Capture flow instead.
        </p>
      </div>
    </Modal>
  );
}
