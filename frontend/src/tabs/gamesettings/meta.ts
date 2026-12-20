/**
 * Group definitions and the grouping rule for the settings editor, split out
 * of `GameSettings.tsx` so the sibling components can import them without a
 * circular dependency back into the tab file. `GameSettings.tsx` re-exports
 * `groupOf` so the existing unit test keeps importing it from there.
 */
import type { SettingRow } from '../../lib/api';

// ── Group definitions (egui render order: Picture, HDR tuning, Experimental) ─

export interface GroupDef {
  id: string;
  title: string;
  subtitle: string;
}

export const GROUPS: GroupDef[] = [
  { id: 'picture', title: 'Picture', subtitle: 'tested on this layer' },
  { id: 'hdr', title: 'HDR tuning', subtitle: 'only matters with HDR10 on' },
  {
    id: 'experimental',
    title: 'Experimental',
    subtitle: 'effect on this host not fully confirmed — change one at a time',
  },
];

/** The old UI's grouping: Picture keys starting with "hdr" are HDR tuning. */
export function groupOf(row: SettingRow): string {
  if (row.page === 'untested') return 'experimental';
  return row.key.startsWith('hdr') ? 'hdr' : 'picture';
}