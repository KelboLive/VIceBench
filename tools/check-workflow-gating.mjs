// check-workflow-gating.mjs — a step whose `if:` condition names
// github.event_name (picking it out for a release/dispatch-only run) but
// never calls success()/failure()/always() will run even when an earlier
// step in the same job already failed: GitHub Actions only applies the
// implicit "skip after a prior failure" default when a step has NO `if:`
// at all — supplying your own `if:` expression replaces that default
// rather than ANDing with it. Two steps in this repo already hit exactly
// this (build-app.yml's and build-plugins.yml's "Attach to release"), so
// this is a real, recurring bug class here, not a hypothetical one.
//
// This is deliberately a narrow, regex-based lint for that one class of
// bug — not a general GitHub Actions expression evaluator. It:
//   1. scans every `.github/workflows/*.yml` file,
//   2. finds each single-line `if:` *step* condition — one indented deeper
//      than the nearest preceding `steps:` key, so a *job*-level `if:` (which
//      has no "skip after a prior step failed" default to replace, since a
//      job with no `needs:` isn't gated on anything to begin with) isn't
//      flagged,
//   3. flags one that mentions `event_name` without also calling
//      success()/failure()/always().
//
// Plain Node, no dependencies. Usage: node tools/check-workflow-gating.mjs
// Exit 0: clean. Exit 1: at least one ungated step found (listed). Exit 2:
// a multi-line `if:` was found (this checker doesn't support that shape —
// extend it rather than silently skipping).

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, '..');
const WORKFLOWS_DIR = path.join(repoRoot, '.github', 'workflows');

const STATUS_FNS = /\b(?:success|failure|always)\s*\(/;

function checkFile(file) {
  const text = fs.readFileSync(file, 'utf8');
  const lines = text.split(/\r?\n/);
  const violations = [];
  let lastStepName = null;
  let stepsIndent = null; // indent of the nearest preceding `steps:` key

  lines.forEach((raw, i) => {
    const lineNo = i + 1;
    const indent = raw.length - raw.trimStart().length;

    if (/^\s*steps:\s*$/.test(raw)) {
      stepsIndent = indent;
      return;
    }

    const nameMatch = /^\s*-\s*name:\s*(.+)$/.exec(raw);
    if (nameMatch) {
      lastStepName = nameMatch[1].trim();
      return;
    }

    const ifMatch = /^\s*if:\s*(.+)$/.exec(raw);
    if (!ifMatch) return;
    // A job-level `if:` sits at the same indent as `steps:`/`runs-on:`, not
    // nested inside a step — skip it, it's not the bug class this checks.
    if (stepsIndent === null || indent <= stepsIndent) return;
    const cond = ifMatch[1].trim();

    // This checker only understands a condition that fits on one line (every
    // `if:` in this repo's workflows does today). A block-scalar (`if: >` /
    // `if: |`) would need its continuation lines gathered before this check
    // means anything — fail loudly rather than silently passing it through.
    if (cond === '>' || cond === '|' || cond === '>-' || cond === '|-' || cond === '') {
      console.error(`error: ${path.relative(repoRoot, file)}:${lineNo}: multi-line "if:" not supported by this checker (step: ${lastStepName ?? '?'})`);
      process.exit(2);
    }

    if (/event_name/.test(cond) && !STATUS_FNS.test(cond)) {
      violations.push({
        file: path.relative(repoRoot, file),
        line: lineNo,
        step: lastStepName ?? '(unnamed step)',
        cond,
      });
    }
  });

  return violations;
}

function main() {
  if (!fs.existsSync(WORKFLOWS_DIR)) {
    console.error(`error: no such directory: ${path.relative(repoRoot, WORKFLOWS_DIR)}`);
    process.exit(2);
  }
  const files = fs
    .readdirSync(WORKFLOWS_DIR)
    .filter((f) => f.endsWith('.yml') || f.endsWith('.yaml'))
    .map((f) => path.join(WORKFLOWS_DIR, f));

  const violations = files.flatMap(checkFile);

  if (violations.length > 0) {
    console.error('Step(s) gated on github.event_name without success()/failure()/always():');
    console.error('(supplying a custom `if:` replaces the implicit "skip after a prior failure"');
    console.error(' default instead of ANDing with it — this step runs even after an earlier');
    console.error(' step in the job has already failed.)');
    for (const v of violations) {
      console.error(`  ${v.file}:${v.line}  step "${v.step}"  if: ${v.cond}`);
    }
    process.exit(1);
  }

  console.log(`${files.length} workflow file(s) checked, 0 ungated event_name conditions found.`);
  process.exit(0);
}

main();
