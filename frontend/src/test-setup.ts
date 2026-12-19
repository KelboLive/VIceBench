/**
 * Shared vitest setup: registers @testing-library/jest-dom matchers on
 * vitest's `expect`, and unmounts RTL renders between tests. RTL's
 * auto-cleanup only registers when vitest globals are on (they're off
 * here), so cleanup is registered explicitly — guarded on `document` so
 * the node-environment logic tests never touch the DOM. The matchers are
 * only exercised by the jsdom component tests (per-file
 * `@vitest-environment jsdom` docblock — the global environment stays node).
 */
import '@testing-library/jest-dom/vitest';
import { afterEach } from 'vitest';
import { cleanup } from '@testing-library/react';

// jsdom doesn't implement scrollIntoView (it's undefined on Element). The
// App settings deep-link consumption calls it when a focus target lands, so
// stub it as a no-op — the scroll itself is browser-only behavior.
if (typeof Element !== 'undefined' && Element.prototype.scrollIntoView === undefined) {
  Element.prototype.scrollIntoView = function () {};
}

afterEach(() => {
  if (typeof document !== 'undefined') cleanup();
});