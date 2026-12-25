/**
 * The location catalog picker: a searchable, two-level (Region → Category)
 * browse list over the bundled location catalog — ~1,900 rows, too many for
 * `catalog-picker.tsx`'s single flat category axis (which works fine at the
 * vehicle/weapon picker's ~360/260-row scale, see that file's own docs) to
 * group sanely. Reached from the "Browse locations…" button next to Capture
 * Position in `pending-card.tsx`'s "Starting state" row.
 *
 * Picking a row teleports the player there and makes it the pending scene's
 * start (`teleport_to_catalog_location`), tagged with `location_catalog_id`
 * so a later successful, manually-confirmed run can promote the location to
 * Confirmed (see `location_confirmations.rs`). One action, not two buttons:
 * the start is recorded whether or not the teleport itself lands, and the
 * toast says which happened.
 *
 * A row with no `(x, y)` (the source has none for it — never invented, see
 * `location_catalog.rs`'s module docs) is muted and not pickable, same
 * "needs something this picker can't give it" convention
 * `catalog-picker.tsx` uses for a non-resolvable vehicle/weapon row.
 */
import { useMemo, useState, type ReactElement } from 'react';
import type { LocationCatalogEntry } from '../../lib/api';
import { Pill } from '../../components/Pill';
import { Tooltip } from '../../components/Tooltip';
import { countBy, matches } from './helpers';
import { Picker, PickerFilter } from './picker';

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

const regionOf = (row: LocationCatalogEntry) => row.region ?? UNREGIONED;

export function LocationPickerModal(props: {
  rows: LocationCatalogEntry[] | null;
  onClose: () => void;
  onUseForScene: (row: LocationCatalogEntry) => void;
}): ReactElement {
  const { rows, onUseForScene, onClose } = props;
  const [search, setSearch] = useState('');
  const [region, setRegion] = useState(ALL_REGIONS);
  const [category, setCategory] = useState(ALL_CATEGORIES);

  // Rows without a region are a group like any other (see
  // `location_catalog.rs`), after the ones with a name.
  const regions = useMemo(() => {
    const groups = countBy(rows ?? [], regionOf);
    return [...groups.filter(([name]) => name !== UNREGIONED), ...groups.filter(([name]) => name === UNREGIONED)];
  }, [rows]);
  const inRegion = useMemo(
    () => (rows ?? []).filter(row => region === ALL_REGIONS || regionOf(row) === region),
    [rows, region],
  );
  const categories = useMemo(() => countBy(inRegion, row => row.category, categoryLabel), [inRegion]);
  // A search goes through everything, whatever is being browsed.
  const found = useMemo(
    () =>
      search.trim() === ''
        ? inRegion.filter(row => category === ALL_CATEGORIES || row.category === category)
        : (rows ?? []).filter(row => matches(search, [row.name, regionOf(row), categoryLabel(row.category)])),
    [rows, inRegion, search, category],
  );

  return (
    <Picker
      title="Choose a location"
      noun="location"
      placeholder="Search locations by name, region, category…"
      total={rows?.length ?? null}
      found={found}
      search={search}
      onSearch={setSearch}
      scope={`${region}\n${category}`}
      filters={
        <>
          <PickerFilter
            all={ALL_REGIONS}
            total={rows?.length ?? 0}
            groups={regions}
            value={region}
            onChange={next => {
              setRegion(next);
              // The one picked may not be in the new region at all.
              setCategory(ALL_CATEGORIES);
            }}
          />
          <PickerFilter
            all={ALL_CATEGORIES}
            total={inRegion.length}
            groups={categories}
            value={category}
            label={categoryLabel}
            onChange={setCategory}
          />
        </>
      }
      empty="Nothing matches — try a different search, region, or category."
      hint={
        <>
          Enter teleports to the highlighted row · Esc closes · positions are community-mapped and approximate, so once
          you land, walk to the exact spot and use Capture position
        </>
      }
      show={row => ({
        key: row.source_id,
        title: (
          <>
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
          </>
        ),
        meta: `${regionOf(row)} · ${categoryLabel(row.category)}`,
        metaTitle: row.raw_address ?? undefined,
        why:
          row.x !== null && row.y !== null ? null : "No position in the source data — not usable to set a scene's start",
        actions: (
          <Tooltip content="Moves you here now and puts you on the ground. Map positions are approximate, so walk to the exact spot you want and use Capture position.">
            <button
              type="button"
              className="btn small ghost"
              onClick={() => {
                onUseForScene(row);
                onClose();
              }}
            >
              Teleport here
            </button>
          </Tooltip>
        ),
      })}
      onPick={onUseForScene}
      onClose={onClose}
    />
  );
}
