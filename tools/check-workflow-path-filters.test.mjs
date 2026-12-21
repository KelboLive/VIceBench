// check-workflow-path-filters.test.mjs — regression tests for the
// path-filter checker and its shared pathsUnder() extractor. Plain Node,
// no dependencies, no framework:
//
//   node tools/check-workflow-path-filters.test.mjs
//
// Exits 0 when every check passes, 1 otherwise (prints one "ok"/"FAIL" line
// per check), matching gen-api.test.mjs's harness.
//
// The bug this pins: pathsUnder() used to return [] for a trigger that
// exists but has no `paths:` key — repo-meta.yml's push trigger is exactly
// that, deliberately unfiltered (its header: the description can drift with
// no repo change, so every push re-checks). The checker read [] as "a
// filter that lists nothing" and flagged every invoked script, failing
// against a workflow that is correct by design. Such a trigger now returns
// null — pathsUnder()'s documented contract — and is skipped, while a
// trigger WITH a `paths:` key is still checked entry-by-entry, so the real
// bug class (a workflow invoking a tools/*.mjs script without listing it)
// stays caught.

import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { pathsUnder } from './workflow-yaml-lite.mjs';
import { checkFile } from './check-workflow-path-filters.mjs';

let failures = 0;
function test(name, fn) {
  try {
    fn();
    console.log(`ok - ${name}`);
  } catch (e) {
    failures++;
    console.error(`FAIL - ${name}: ${e.message}`);
  }
}

// Fixtures live in one temp dir (checkFile() reads from disk); removed at
// the end so the repo stays clean.
const tmpRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'wf-path-check-'));
function fixture(name, lines) {
  const file = path.join(tmpRoot, name);
  fs.writeFileSync(file, lines.join('\n') + '\n');
  return file;
}

// --- pathsUnder() unit tests ---

test('pathsUnder: trigger with no paths: key returns null (the repo-meta.yml case)', () => {
  const lines = [
    'on:',
    '  push:',
    '    branches: [main]',
    '  schedule:',
    "    - cron: '0 12 * * 1'",
  ];
  assert.equal(pathsUnder(lines, 'push'), null);
});

test('pathsUnder: absent trigger returns null', () => {
  const lines = ['on:', '  push:', '    branches: [main]'];
  assert.equal(pathsUnder(lines, 'pull_request'), null);
});

test('pathsUnder: trigger with a paths: list returns its entries', () => {
  const lines = [
    'on:',
    '  pull_request:',
    '    paths:',
    '      - "src-tauri/**"',
    '      - "tools/gen-api.mjs"',
  ];
  assert.deepEqual(pathsUnder(lines, 'pull_request'), ['src-tauri/**', 'tools/gen-api.mjs']);
});

// --- checkFile() end-to-end tests ---

test('checkFile: unfiltered trigger invoking scripts is not flagged (regression)', () => {
  const file = fixture('unfiltered.yml', [
    'name: Repo meta check',
    'on:',
    '  push:',
    '    branches: [main]',
    'jobs:',
    '  check:',
    '    runs-on: ubuntu-latest',
    '    steps:',
    '      - run: node tools/gen-api.mjs --check',
  ]);
  assert.deepEqual(checkFile(file), []);
});

test('checkFile: filtered trigger missing an invoked script is flagged', () => {
  const file = fixture('missing.yml', [
    'name: Build app',
    'on:',
    '  push:',
    '    paths:',
    '      - "src-tauri/**"',
    'jobs:',
    '  build:',
    '    runs-on: ubuntu-latest',
    '    steps:',
    '      - run: node tools/smoke-app.mjs',
  ]);
  const violations = checkFile(file);
  assert.equal(violations.length, 1);
  assert.match(violations[0], /tools\/smoke-app\.mjs/);
});

test('checkFile: filtered trigger listing the invoked script is clean', () => {
  const file = fixture('listed.yml', [
    'name: Build app',
    'on:',
    '  push:',
    '    paths:',
    '      - "src-tauri/**"',
    '      - "tools/smoke-app.mjs"',
    'jobs:',
    '  build:',
    '    runs-on: ubuntu-latest',
    '    steps:',
    '      - run: node tools/smoke-app.mjs',
  ]);
  assert.deepEqual(checkFile(file), []);
});

test('checkFile: schedule-only workflow is skipped', () => {
  const file = fixture('schedule.yml', [
    'name: Weekly',
    'on:',
    '  schedule:',
    "    - cron: '0 12 * * 1'",
    'jobs:',
    '  weekly:',
    '    runs-on: ubuntu-latest',
    '    steps:',
    '      - run: node tools/capture.mjs',
  ]);
  assert.deepEqual(checkFile(file), []);
});

fs.rmSync(tmpRoot, { recursive: true, force: true });
process.exit(failures > 0 ? 1 : 0);