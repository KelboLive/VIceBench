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
import { useMemo, useState, type ReactElement } from 'react';
import { PluginLink } from '../../components/PluginLink';
import type { PluginRow } from '../../lib/plugins';
import { countBy, matches } from './helpers';
import { Picker, PickerFilter } from './picker';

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

const ALL = 'All';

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
  const { rows, noun, onUseForScene, onGiveNow, giveNowNeeds, onClose } = props;
  const [search, setSearch] = useState('');
  const [category, setCategory] = useState(ALL);
  const categories = useMemo(() => countBy(rows ?? [], row => row.category), [rows]);
  // The ones that can be picked come first.
  const found = useMemo(() => {
    const all = (rows ?? []).filter(
      row =>
        (category === ALL || row.category === category) &&
        matches(search, [row.label, row.name, row.category, row.meta]),
    );
    return [...all.filter(row => row.resolvable), ...all.filter(row => !row.resolvable)];
  }, [rows, search, category]);

  return (
    <Picker
      title={props.title}
      noun={noun}
      placeholder={`Search ${noun}s by name, category${noun === 'weapon' ? ', maker' : ''}…`}
      total={rows?.length ?? null}
      found={found}
      search={search}
      onSearch={setSearch}
      scope={category}
      notice={
        giveNowNeeds != null && (
          <p className="meta-fine mt-8">
            “{props.giveNowLabel}” needs {giveNowNeeds === 'plugin-kerosene' ? 'Kerosene' : 'the VIceBench plugin'}.{' '}
            <PluginLink plugin={giveNowNeeds}>Install it</PluginLink>
          </p>
        )
      }
      filters={
        <PickerFilter all={ALL} total={rows?.length ?? 0} groups={categories} value={category} onChange={setCategory} />
      }
      empty="Nothing matches — try a different search or category."
      hint={
        <>
          Enter uses the highlighted row for this scene · Esc closes · capture-only rows are muted and need
          Kerosene&rsquo;s own Capture flow instead.
        </>
      }
      show={row => ({
        key: row.key,
        title: row.label,
        meta: row.meta !== null && row.meta !== '' ? `${row.category} · ${row.meta}` : row.category,
        why: row.resolvable ? null : 'Needs Capture — not resolvable by name',
        actions: (
          <>
            {onGiveNow !== undefined && (
              <button
                type="button"
                className="btn small ghost"
                disabled={props.giveNowDisabled}
                onClick={() => onGiveNow(row.name)}
              >
                {props.giveNowLabel}
              </button>
            )}
            <button
              type="button"
              className="btn small ghost"
              onClick={() => {
                onUseForScene(row.name);
                onClose();
              }}
            >
              Use for this scene
            </button>
          </>
        ),
      })}
      onPick={row => onUseForScene(row.name)}
      onClose={onClose}
    />
  );
}
