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

// jsdom doesn't implement ResizeObserver. `@tanstack/react-virtual` (the
// History runs list) uses it to measure row heights — stub it as a no-op so
// virtualized lists mount under jsdom; it falls back to its estimated size.
if (typeof globalThis.ResizeObserver === 'undefined') {
  globalThis.ResizeObserver = class {
    observe() {}
    unobserve() {}
    disconnect() {}
  };
}

// jsdom never lays anything out, so `clientWidth`/`clientHeight` are always
// 0 — `@tanstack/react-virtual` reads the scroll container's `clientHeight`
// on mount (before any ResizeObserver callback) to decide which rows are
// "visible", and a 0 height would compute an empty range and render no rows
// at all under jsdom. Give every element a non-zero size so virtualized
// lists render their rows in tests, same as they would with real layout.
if (typeof Element !== 'undefined') {
  Object.defineProperty(Element.prototype, 'clientWidth', { configurable: true, value: 600 });
  Object.defineProperty(Element.prototype, 'clientHeight', { configurable: true, value: 600 });
}

afterEach(() => {
  if (typeof document !== 'undefined') cleanup();
});