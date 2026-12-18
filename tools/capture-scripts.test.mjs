// capture-scripts.test.mjs — regression test for the Chrome-process-leak fix
// across all four capture/recapture scripts: each used to call
// `await browser.close()` as a plain last statement, so a thrown error
// anywhere above it (a selector that never appears, a goto timeout, ...)
// skipped the close entirely and left a headless Chrome process running.
// They now do everything inside `try { ... } finally { await browser.close(); }`.
//
// This is tools/'s first test for anything beyond gen-api.mjs's pure
// resolveType(), and the first that needs to fake an external dependency
// (puppeteer-core) rather than just importing a pure function — these
// scripts run their whole body as top-level code the moment they're
// imported, there's no exported function to call directly. node:test's
// built-in module mocking (`t.mock.module`) makes this tractable without
// adding a mocking library as a new tools/ dependency, but it needs a
// still-experimental flag:
//
//   node --experimental-test-module-mocks --test tools/capture-scripts.test.mjs
//
// This isn't wired into any CI workflow or `npm test` — none of these four
// scripts are either (confirmed: no `.github/workflows/*.yml` references
// `capture`), they're manual local-dev tooling for regenerating committed
// screenshots. Run it by hand after touching any of the four.

import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));

const SCRIPTS = ['capture.mjs', 'capture-social.mjs', 'recapture-appsettings.mjs', 'recapture-gamesettings.mjs'];

for (const script of SCRIPTS) {
  test(`${script}: browser.close() still runs when the first page operation throws`, async (t) => {
    const outDir = fs.mkdtempSync(path.join(os.tmpdir(), 'vicebench-capture-test-'));
    process.env.OUT_DIR = outDir;
    process.env.BASE_URL = 'http://127.0.0.1:0'; // never reached — newPage() throws first

    let closeCalls = 0;
    t.mock.module('puppeteer-core', {
      defaultExport: {
        launch: async () => ({
          newPage: async () => {
            throw new Error('synthetic failure injected by capture-scripts.test.mjs');
          },
          close: async () => {
            closeCalls++;
          },
        }),
      },
    });

    await assert.rejects(() => import(path.join(here, script) + `?t=${Date.now()}`));
    assert.equal(closeCalls, 1, `${script} should call browser.close() exactly once despite the thrown error`);

    fs.rmSync(outDir, { recursive: true, force: true });
  });
}
