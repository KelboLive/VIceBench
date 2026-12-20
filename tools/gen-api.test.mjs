// gen-api.test.mjs — regression tests for tools/gen-api.mjs's resolveType().
// Plain Node, no dependencies, no framework:
//
//   node tools/gen-api.test.mjs
//
// Exits 0 when every check passes, 1 otherwise (prints one "ok"/"FAIL" line
// per check). Run this alongside `node tools/gen-api.mjs --check` — it
// doesn't replace that drift check, it covers resolveType()'s internals in
// isolation so a future wrapper type is caught without needing a live Rust
// field that happens to exercise it.

import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { resolveType, fail, checkDemoCoverage } from './gen-api.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const genApiPath = path.join(here, 'gen-api.mjs');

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

const emptyCtx = () => ({ aliases: new Map(), index: new Map(), externals: new Set() });

test('Arc<T> unwraps transparently to whatever T resolves to', () => {
  assert.deepEqual(resolveType('Arc<Vec<String>>', emptyCtx()), { ts: 'string[]', refs: [] });
});

test('Box<T> unwraps transparently to whatever T resolves to', () => {
  assert.deepEqual(resolveType('Box<u32>', emptyCtx()), { ts: 'number', refs: [] });
});

test('Rc<T> unwraps transparently to whatever T resolves to', () => {
  assert.deepEqual(resolveType('Rc<String>', emptyCtx()), { ts: 'string', refs: [] });
});

test('Arc<Option<T>> composes with the existing Option<T> unwrap', () => {
  assert.deepEqual(resolveType('Arc<Option<String>>', emptyCtx()), { ts: 'string | null', refs: [] });
});

test('the unit type () resolves to void (a command returning Result<(), String>)', () => {
  assert.deepEqual(resolveType('()', emptyCtx()), { ts: 'void', refs: [] });
});

test('an unresolvable type exits 2 (the documented "error" code), not 1 ("drift") or an uncaught throw', () => {
  // The specifier must be a file:// URL: on Windows a bare absolute path
  // ("D:\...") is not a valid ESM URL and the import fails with
  // ERR_UNSUPPORTED_ESM_URL_SCHEME (exit 1) before resolveType ever runs.
  const script = `
    import { resolveType } from ${JSON.stringify(pathToFileURL(genApiPath).href)};
    resolveType('TotallyBogusType<Nope>', { aliases: new Map(), index: new Map(), externals: new Set() });
  `;
  assert.throws(
    () => execFileSync(process.execPath, ['--input-type=module', '-e', script], { stdio: 'pipe' }),
    (err) => {
      assert.equal(err.status, 2, `expected exit code 2, got ${err.status}`);
      assert.match(String(err.stderr), /^error: unknown type "TotallyBogusType<Nope>"/m);
      return true;
    },
  );
});

// checkDemoCoverage() calls fail() — which exits the process — so its failure
// paths are exercised in a subprocess, same pattern as the resolveType test
// above. The success path is called in-process: no exit, no throw.
function runGuardInSubprocess(scraped, demoNames) {
  const script = `
    import { checkDemoCoverage } from ${JSON.stringify(pathToFileURL(genApiPath).href)};
    checkDemoCoverage(${JSON.stringify(scraped)}, ${JSON.stringify(demoNames)});
  `;
  return execFileSync(process.execPath, ['--input-type=module', '-e', script], { stdio: 'pipe' });
}

test('demo parity: a real command with no demo case is a hard failure, not an info line', () => {
  assert.throws(
    () => runGuardInSubprocess(['get_state', 'list_adapters'], ['get_state']),
    (err) => {
      assert.equal(err.status, 2, `expected exit code 2, got ${err.status}`);
      assert.match(String(err.stderr), /demo IPC has no case for 1 command\(s\): list_adapters/);
      return true;
    },
  );
});

test('demo parity: a demo case for a command that doesn\'t exist still fails', () => {
  assert.throws(
    () => runGuardInSubprocess(['get_state'], ['get_state', 'ghost_command']),
    (err) => {
      assert.equal(err.status, 2, `expected exit code 2, got ${err.status}`);
      assert.match(String(err.stderr), /demo IPC handles unknown commands: ghost_command/);
      return true;
    },
  );
});

test('demo parity: full coverage passes silently', () => {
  checkDemoCoverage(['get_state', 'list_adapters'], ['get_state', 'list_adapters']);
});

test('fail() itself is the single exit(2) path (no bare throw bypasses it)', () => {
  // Guards against a future raw `throw new Error(...)` creeping back in:
  // every error in gen-api.mjs's own source must route through fail().
  const src = fs.readFileSync(genApiPath, 'utf8');
  assert.doesNotMatch(src, /throw new Error\(/, "found a raw `throw new Error(...)` that bypasses fail()'s exit(2) contract");
  assert.equal(typeof fail, 'function');
});

if (failures > 0) {
  console.error(`${failures} test(s) failed`);
  process.exit(1);
}
console.log('all gen-api.mjs regression tests passed');
