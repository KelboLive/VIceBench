/**
 * Shared constants and the noise-band tone helper for the A/B tab, split out
 * of `AbTest.tsx` so the sibling card components can import them without a
 * circular dependency back into the tab file. `AbTest.tsx` re-exports
 * `callTone` so the existing unit test keeps importing it from there.
 */
import type { AbAxis, VerdictCall } from '../../lib/api';

/** What can be compared: the question a new comparison starts with. */
export const COMPARE: { axis: AbAxis; title: string; about: string; options: [string, string] }[] = [
  { axis: 'Settings', title: 'A setting', about: 'You change it yourself: VIceBench doesn’t know this layer’s settings.', options: ['Before', 'After'] },
  { axis: 'Build', title: 'A version', about: 'Of the game, a layer or your driver.', options: ['Old version', 'New version'] },
  { axis: 'Custom', title: 'Something else', about: 'A mod, a config file, anything you change yourself.', options: ['Without', 'With'] },
];

/** Noise-band call → pill tone. */
export function callTone(call: VerdictCall): 'default' | 'good' | 'warn' | 'bad' | 'accent' {
  switch (call) {
    case 'LikelyReal':
      return 'accent';
    case 'InsufficientData':
      return 'warn';
    default:
      return 'default';
  }
}

/** One arm as the create form holds it (raw text, trimmed on submit). */
export interface ArmDraft {
  arm_id: string;
  label: string;
}

/** The two options a new comparison of this kind starts with. */
export function defaultArms(axis: AbAxis): ArmDraft[] {
  const [first, second] = COMPARE.find(c => c.axis === axis)?.options ?? ['A', 'B'];
  return [
    { arm_id: 'a', label: first },
    { arm_id: 'b', label: second },
  ];
}
