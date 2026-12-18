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
import { resolveType } from './gen-api.mjs';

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

if (failures > 0) {
  console.error(`${failures} test(s) failed`);
  process.exit(1);
}
console.log('all gen-api.mjs regression tests passed');
