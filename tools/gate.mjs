// gate.mjs — run the full pre-commit gate in one command.
//
// The gate runs the core checks CI runs (mirrored in CONTRIBUTING.md's
// release checklist): Rust fmt/clippy/test + the stub-layer crate's own tests
// from src-tauri/, tsc/eslint/vitest from frontend/, and the root tooling
// checks — gen-api drift + its regression tests, the path-filter checker's
// own regression test, the capture-scripts regression test, and the four
// workflow-lint checkers documented in tools/README.md. CI additionally runs
// the rehearsal harness against a BUILT stub exe (build-app.yml), which needs
// the build step and so stays CI-only; a green local run covers everything
// short of that. Fail-fast, like CI's sequential steps: the first red step
// stops the run and prints its exit code.
//
// `tsc -b` is deliberately in the gate: a type-only regression once slipped
// through several commits because the per-commit gate skipped the typecheck
// the CI build job runs (76ef668 in the audit trail).
//
// NOT included: tools/check-repo-description.mjs — it hits the GitHub API, so
// it can't run offline; CI's repo-meta job runs it on every push instead. The
// rehearsal harness (src-tauri/tests/rehearsal.rs) needs a built stub exe and
// is run by build-app.yml; the stub crate's own unit tests DO run here,
// mirroring build-app.yml's "Stub layer tests and build" step.
//
// Plain Node, no dependencies. Needs a Rust toolchain and frontend deps
// (`npm ci` in frontend/). Usage: node tools/gate.mjs [--quick]
//
// `--quick` runs the static checks only — format, lints, types, generated-file
// drift, and the workflow lint checkers — with no test suites, so an agent
// iterating on a change gets a signal in seconds (warm build cache). The full
// gate (the default) adds the test suites and is what runs before a commit.
// Exit 0: every step green. Exit 1: a step failed (named, with its code).
// Exit 2: environment error (src-tauri/ or frontend/ missing, or a step's
// binary couldn't run).

import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, '..');

// npm/npx run through the shell (shell: true on their steps): on Windows they
// are .cmd wrappers, and Node refuses to spawn those without a shell (the
// CVE-2024-27984 EINVAL) — cmd.exe resolves the bare name via PATHEXT. Their
// args are static literals, so they go as one command string (passing an args
// array with shell: true trips Node's DEP0190). The cargo and Node steps spawn
// directly instead: process.execPath can contain spaces, which a shell-joined
// command line would split.
const steps = [
  { label: 'cargo fmt', cmd: 'cargo', args: ['fmt', '--', '--check'], cwd: 'src-tauri' },
  { label: 'cargo clippy', cmd: 'cargo', args: ['clippy', '--locked', '--all-targets', '--', '-D', 'warnings'], cwd: 'src-tauri' },
  { label: 'cargo test', cmd: 'cargo', args: ['test', '--locked'], cwd: 'src-tauri' },
  // Mirrors build-app.yml's "Stub layer tests and build (rehearsal harness)":
  // the stub crate's own tests, run from src-tauri/ so rust-toolchain.toml
  // pins the toolchain (the stub crate has no toolchain file of its own). The
  // harness build + rehearsal run stay CI-only (they need the built exe).
  { label: 'stub-layer tests', cmd: 'cargo', args: ['test', '--locked', '--manifest-path', '../tools/stub-layer/Cargo.toml'], cwd: 'src-tauri' },
  { label: 'tsc -b', cmd: 'npx', args: ['tsc', '-b'], cwd: 'frontend', shell: true },
  { label: 'eslint', cmd: 'npm', args: ['run', 'lint'], cwd: 'frontend', shell: true },
  { label: 'vitest', cmd: 'npm', args: ['test'], cwd: 'frontend', shell: true },
  { label: 'gen-api --check', cmd: process.execPath, args: ['tools/gen-api.mjs', '--check'], cwd: '.' },
  { label: 'gen-api regression tests', cmd: process.execPath, args: ['tools/gen-api.test.mjs'], cwd: '.' },
  { label: 'path-filter checker regression tests', cmd: process.execPath, args: ['tools/check-workflow-path-filters.test.mjs'], cwd: '.' },
  { label: 'capture scripts regression tests', cmd: process.execPath, args: ['--experimental-test-module-mocks', '--test', 'tools/capture-scripts.test.mjs'], cwd: '.' },
  { label: 'workflow path filters', cmd: process.execPath, args: ['tools/check-workflow-path-filters.mjs'], cwd: '.' },
  { label: 'workflow step gating', cmd: process.execPath, args: ['tools/check-workflow-gating.mjs'], cwd: '.' },
  { label: 'rust-cache workdir', cmd: process.execPath, args: ['tools/check-workflow-rust-cache.mjs'], cwd: '.' },
  { label: 'vendor-sync trigger', cmd: process.execPath, args: ['tools/check-vendor-sync-trigger.mjs'], cwd: '.' },
];

// `--quick` selects the static checks (no test suites). Matched by label so the
// step list above stays the single source of truth. The test-suite steps
// (cargo test, stub-layer tests, vitest, and the tooling regression tests) are
// deliberately left out — they're the "before you commit" half, not the
// "does my change compile and lint" half.
const QUICK_LABELS = new Set([
  'cargo fmt',
  'cargo clippy',
  'tsc -b',
  'eslint',
  'gen-api --check',
  'workflow path filters',
  'workflow step gating',
  'rust-cache workdir',
  'vendor-sync trigger',
]);
const quick = process.argv.includes('--quick');
const selected = quick ? steps.filter((s) => QUICK_LABELS.has(s.label)) : steps;
if (quick) {
  console.log('gate: quick mode — static checks only; run the full gate before committing.');
}

// Preflight: the two workspaces the steps run in must exist.
for (const dir of ['src-tauri', 'frontend']) {
  if (!fs.existsSync(path.join(repoRoot, dir))) {
    console.error(`gate: missing ${dir}/ — run from a checkout of the repo root.`);
    process.exit(2);
  }
}

const started = Date.now();
for (const [i, step] of selected.entries()) {
  const where = step.cwd === '.' ? 'repo root' : `${step.cwd}/`;
  console.log(`\n==> [${i + 1}/${selected.length}] ${step.label} (${where})`);
  // spawnSync can both return an error and throw (the .cmd EINVAL throws
  // synchronously) — catch both so a missing binary is exit 2, not a crash.
  const opts = { cwd: path.join(repoRoot, step.cwd), stdio: 'inherit' };
  let r;
  try {
    r = step.shell === true
      ? spawnSync(`${step.cmd} ${step.args.join(' ')}`, { ...opts, shell: true })
      : spawnSync(step.cmd, step.args, opts);
  } catch (e) {
    console.error(`gate: could not run "${step.cmd}": ${e.message}`);
    process.exit(2);
  }
  if (r.error) {
    console.error(`gate: could not run "${step.cmd}": ${r.error.message}`);
    process.exit(2);
  }
  if (r.status !== 0) {
    console.error(`\ngate: "${step.label}" failed with exit code ${r.status} — fix it and re-run.`);
    process.exit(1);
  }
}
console.log(`\ngate green: ${selected.length}/${selected.length} steps passed in ${((Date.now() - started) / 1000).toFixed(1)}s.`);