/**
 * Shared constants and the noise-band tone helper for the A/B tab, split out
 * of `AbTest.tsx` so the sibling card components can import them without a
 * circular dependency back into the tab file. `AbTest.tsx` re-exports
 * `callTone` so the existing unit test keeps importing it from there.
 */
import type { AbAxis, VerdictCall } from '../../lib/api';
import type { DDOption } from '../../components/Dropdown';

/** Axis labels + the fairness rule each one implies. */
export const AXIS_OPTIONS: DDOption[] = [
  { value: 'Build', label: 'Build' },
  { value: 'Settings', label: 'Settings' },
  { value: 'Custom', label: 'Custom' },
];

export const AXIS_ABOUT: Record<AbAxis, string> = {
  Build: 'Two different builds — everything else stays the same.',
  Settings: 'One setting differs (the one you pick below); everything else stays the same.',
  Custom: 'Anything else — a driver, a mod, a config tweak. Settings are not checked.',
};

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

/** The create form's default two-arm starting point — also the reset target
 * once a session is successfully created. */
export const DEFAULT_ARMS: ArmDraft[] = [
  { arm_id: 'a', label: 'Build A' },
  { arm_id: 'b', label: 'Build B' },
];