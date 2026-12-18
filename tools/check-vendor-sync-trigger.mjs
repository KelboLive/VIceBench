// check-vendor-sync-trigger.mjs — vendor-sync.yml's `check-vendor-sync.mjs`/
// `sync-vendor.mjs` drift-checking logic used to be validated only by a
// weekly cron run (non-blocking even then, per the workflow's own header
// comment) — a PR that broke the sync tooling itself got zero CI feedback
// until the next Monday. This asserts the workflow has a push/pull_request
// trigger whose `paths:` covers the sync tooling and the vendor directory it
// diffs, so a regression in the tooling is caught on the PR that introduced
// it.
//
// Narrow, regex/indentation-based check (same style as the other
// tools/check-workflow-*.mjs scripts) — not a general YAML parser. Plain
// Node, no dependencies. Usage:
//   node tools/check-vendor-sync-trigger.mjs
// Exit 0: clean. Exit 1: the trigger or a required path is missing.

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, '..');
const FILE = path.join(repoRoot, '.github', 'workflows', 'vendor-sync.yml');
const REQUIRED_PATHS = ['tools/sync-vendor.mjs', 'tools/check-vendor-sync.mjs', 'src-tauri/src/vendor/**'];

// Same small indentation-based `paths:` extractor used by
// check-workflow-path-filters.mjs.
function pathsUnder(lines, triggerKey) {
  let triggerIndent = null;
  let pathsIndent = null;
  let inPaths = false;
  const paths = [];
  for (const raw of lines) {
    if (!raw.trim()) continue;
    const indent = raw.length - raw.trimStart().length;
    const trimmed = raw.trim();

    if (triggerIndent === null) {
      if (new RegExp(`^${triggerKey}:\\s*$`).test(trimmed)) triggerIndent = indent;
      continue;
    }
    if (indent <= triggerIndent) break;
    if (!inPaths) {
      if (/^paths:\s*$/.test(trimmed)) {
        inPaths = true;
        pathsIndent = indent;
      }
      continue;
    }
    if (indent <= pathsIndent) break;
    const m = /^-\s*["'](.+)["']\s*$/.exec(trimmed);
    if (m) paths.push(m[1]);
  }
  return triggerIndent === null ? null : paths;
}

function main() {
  if (!fs.existsSync(FILE)) {
    console.error(`error: no such file: ${path.relative(repoRoot, FILE)}`);
    process.exit(2);
  }
  const lines = fs.readFileSync(FILE, 'utf8').split(/\r?\n/);
  const prPaths = pathsUnder(lines, 'pull_request');

  if (prPaths === null) {
    console.error(
      `FAIL: ${path.relative(repoRoot, FILE)} has no "pull_request.paths" trigger — ` +
        'a PR that breaks tools/sync-vendor.mjs or tools/check-vendor-sync.mjs gets no CI feedback ' +
        'until the next scheduled run.',
    );
    process.exit(1);
  }

  const missing = REQUIRED_PATHS.filter((p) => !prPaths.includes(p));
  if (missing.length > 0) {
    console.error(
      `FAIL: ${path.relative(repoRoot, FILE)}'s "pull_request.paths" is missing: ${missing.join(', ')}`,
    );
    process.exit(1);
  }

  console.log(
    `${path.relative(repoRoot, FILE)}: pull_request.paths covers all of ${REQUIRED_PATHS.join(', ')}.`,
  );
  process.exit(0);
}

main();
