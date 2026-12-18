// check-workflow-rust-cache.mjs — Swatinem/rust-cache@v2 takes a
// `workspaces:` input (a newline- or comma-separated list of crate
// directories); `workdir:` is not a recognized input for that action, so a
// step using it is silently ignored by the action and gets zero Rust
// caching — no error, no warning, just a slower (and on a flaky network, a
// potentially failing) build. build-app.yml hit exactly this (fixed in
// 8d861b4: "use rust-cache's valid 'workspaces' input instead of the
// invalid 'workdir' key") and vendor-sync.yml's `sync` job had the same typo
// sitting unfixed — the same bug class recurring is reason enough for a
// standing check.
//
// Narrow, regex/indentation-based scan (same style as the other
// tools/check-workflow-*.mjs scripts) — not a general YAML or action-schema
// validator. It only knows about this one action's one documented input
// name; it is not a stand-in for actually validating actions' input schemas.
//
// Plain Node, no dependencies. Usage:
//   node tools/check-workflow-rust-cache.mjs
// Exit 0: clean. Exit 1: a rust-cache step uses `workdir:` instead of
// `workspaces:`.

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, '..');
const WORKFLOWS_DIR = path.join(repoRoot, '.github', 'workflows');

function checkFile(file) {
  const lines = fs.readFileSync(file, 'utf8').split(/\r?\n/);
  const rel = path.relative(repoRoot, file);
  const violations = [];

  lines.forEach((raw, i) => {
    if (!/uses:\s*Swatinem\/rust-cache@/.test(raw)) return;
    const usesIndent = raw.length - raw.trimStart().length;

    // `with:` is a sibling key of `uses:` (same indent, both directly under
    // the step), so first find it without leaving the step (indent must
    // stay >= usesIndent throughout — a shallower indent means we've hit the
    // next step or left the steps list).
    let withIndent = null;
    let j = i + 1;
    for (; j < lines.length; j++) {
      const line = lines[j];
      if (!line.trim()) continue;
      const indent = line.length - line.trimStart().length;
      if (indent < usesIndent) break; // left this step with no `with:`
      if (indent === usesIndent) {
        if (/^\s*with:\s*$/.test(line)) withIndent = indent;
        break; // either found `with:`, or hit the step's next sibling key
      }
    }
    if (withIndent === null) return;

    // Now scan the `with:` block itself (deeper-indented lines) for `workdir:`.
    for (j = j + 1; j < lines.length; j++) {
      const line = lines[j];
      if (!line.trim()) continue;
      const indent = line.length - line.trimStart().length;
      if (indent <= withIndent) break; // left the with: block
      if (/^\s*workdir:/.test(line)) {
        violations.push({ file: rel, line: j + 1 });
        break;
      }
    }
  });

  return violations;
}

function main() {
  const files = fs
    .readdirSync(WORKFLOWS_DIR)
    .filter((f) => f.endsWith('.yml') || f.endsWith('.yaml'))
    .map((f) => path.join(WORKFLOWS_DIR, f));

  const violations = files.flatMap(checkFile);

  if (violations.length > 0) {
    console.error('Swatinem/rust-cache@v2 step(s) using the invalid "workdir:" input (should be "workspaces:"):');
    for (const v of violations) console.error(`  ${v.file}:${v.line}`);
    process.exit(1);
  }

  console.log(`${files.length} workflow file(s) checked, no rust-cache steps using "workdir:".`);
  process.exit(0);
}

main();
