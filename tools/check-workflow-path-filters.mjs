// check-workflow-path-filters.mjs — a workflow that gates on `paths:` but
// invokes a tools/*.mjs script it doesn't list there will silently skip
// re-running when that script changes. build-app.yml invoking
// tools/smoke-app.mjs without listing it in `paths:` was exactly this bug.
//
// This is a narrow, regex/indentation-based scan (shares its `paths:`
// extractor, workflow-yaml-lite.mjs's pathsUnder(), with the other
// tools/check-workflow-*.mjs scripts) — not a general YAML or GitHub-
// Actions-expression engine. For every `.github/workflows/*.yml`
// file that has `push:`/`pull_request:` triggers with a `paths:` list, it:
//   1. collects every `node tools/<name>.mjs` invocation in the file
//      (ignoring comment lines),
//   2. collects the `paths:` entries under `push:` and under
//      `pull_request:` separately,
//   3. fails if an invoked script is missing from either list.
//
// A workflow with no push/pull_request `paths:` filter at all (e.g. a
// schedule-only workflow) is skipped — there's no filter to drift from.
//
// Plain Node, no dependencies. Usage:
//   node tools/check-workflow-path-filters.mjs
// Exit 0: clean. Exit 1: at least one invoked script missing from a filter.
// checkFile() is exported and main() only runs on direct invocation (the
// gen-api.mjs guard), so tools/check-workflow-path-filters.test.mjs can
// import it and run fixtures through it without this scan firing on import.

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { pathsUnder } from './workflow-yaml-lite.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, '..');
const WORKFLOWS_DIR = path.join(repoRoot, '.github', 'workflows');

// Collect every `tools/<name>.mjs` invoked via `node tools/...` in a non-
// comment line (so a doc-comment mentioning a script by name isn't treated
// as an invocation).
function invokedScripts(lines) {
  const found = new Set();
  for (const raw of lines) {
    if (/^\s*#/.test(raw)) continue;
    for (const m of raw.matchAll(/\bnode\s+tools\/([\w.-]+\.mjs)\b/g)) {
      found.add(`tools/${m[1]}`);
    }
  }
  return found;
}

export function checkFile(file) {
  const lines = fs.readFileSync(file, 'utf8').split(/\r?\n/);
  const rel = path.relative(repoRoot, file);
  const pushPaths = pathsUnder(lines, 'push');
  const prPaths = pathsUnder(lines, 'pull_request');

  // No path-filtered push/PR trigger at all (e.g. schedule-only) — nothing
  // to check here; that's a different concern (see check for #6).
  if (pushPaths === null && prPaths === null) return [];

  const invoked = invokedScripts(lines);
  const violations = [];
  for (const script of invoked) {
    if (pushPaths !== null && !pushPaths.includes(script)) {
      violations.push(`${rel}: "push.paths" invokes ${script} but doesn't list it`);
    }
    if (prPaths !== null && !prPaths.includes(script)) {
      violations.push(`${rel}: "pull_request.paths" invokes ${script} but doesn't list it`);
    }
  }
  return violations;
}

function main() {
  const files = fs
    .readdirSync(WORKFLOWS_DIR)
    .filter((f) => f.endsWith('.yml') || f.endsWith('.yaml'))
    .map((f) => path.join(WORKFLOWS_DIR, f));

  const violations = files.flatMap(checkFile);

  if (violations.length > 0) {
    console.error('Workflow invokes a tools/*.mjs script its own path filter would miss:');
    for (const v of violations) console.error(`  ${v}`);
    process.exit(1);
  }

  console.log(`${files.length} workflow file(s) checked, every invoked tools/*.mjs script is in its path filter(s).`);
  process.exit(0);
}

// Only run the scan when invoked directly — importing this module (the
// regression test) must not fire it. Same guard shape as gen-api.mjs.
if (process.argv[1] && fileURLToPath(import.meta.url) === path.resolve(process.argv[1])) {
  main();
}
