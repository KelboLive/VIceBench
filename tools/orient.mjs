// orient.mjs — print the repo's orientation at a glance so an agent (or human)
// landing in the checkout knows where they stand before touching anything:
// which branch, what's dirty, whether they're ahead/behind, what CI says, and
// how fresh the settings feed is. Dependency-free plain Node.
//
// Three sections, each optional and degrading to a note instead of failing:
//   1. Git state   — always available (needs `git`).
//   2. Recent CI   — latest run per workflow via `gh` (needs gh + network).
//   3. Feed        — the public settings feed's freshness via the GitHub raw
//                    index (needs network). The feed repo is the same one the
//                    app reads (see src-tauri/src/registry_feed.rs).
//
// Usage: node tools/orient.mjs [--no-ci] [--no-feed]
//   --no-ci    skip the GitHub Actions section (offline / no gh)
//   --no-feed  skip the settings-feed section (offline)
//
// Exit 0: printed (partial info is fine — that's the point). Exit 2: can't run
// (not inside a git repository, or git is unavailable).

import { spawnSync } from 'node:child_process';

const argv = process.argv.slice(2);
const noCi = argv.includes('--no-ci');
const noFeed = argv.includes('--no-feed');

const FEED_INDEX_URL =
  'https://raw.githubusercontent.com/KelboLive/vicebench-feed/main/index.json';
const USER_AGENT = 'vicebench-check-vendor-sync';
const FEED_MAX_AGE_HOURS = 24; // mirrors registry_feed.rs's FEED_MAX_AGE

function run(cmd, args, opts = {}) {
  return spawnSync(cmd, args, {
    encoding: 'utf8',
    timeout: opts.timeout ?? 20000,
    ...opts,
  });
}

const git = (args, opts) => run('git', args, opts);

// ── Locate the repo root and work from it ─────────────────────────────────
const root = git(['rev-parse', '--show-toplevel']);
if (root.error || root.status !== 0) {
  console.error('orient: not inside a git repository (or git is unavailable).');
  process.exit(2);
}
process.chdir(root.stdout.trim());

// ── 1. Git state ──────────────────────────────────────────────────────────
const branch = git(['rev-parse', '--abbrev-ref', 'HEAD']).stdout.trim();
const head = git(['rev-parse', '--short', 'HEAD']).stdout.trim();
const subject = git(['log', '-1', '--pretty=%s']).stdout.trim();
const remote = git(['remote', 'get-url', 'origin']);
const remoteUrl = remote.status === 0 ? remote.stdout.trim() : '(no origin)';
const status = git(['status', '--porcelain']).stdout.trim();

let tracking = '';
const up = git(['rev-parse', '--abbrev-ref', '--symbolic-full-name', '@{u}']);
if (up.status === 0) {
  const upName = up.stdout.trim();
  const counts = git(['rev-list', '--left-right', '--count', `${upName}...HEAD`]);
  if (counts.status === 0) {
    const [behind, ahead] = counts.stdout.trim().split(/\s+/).map(Number);
    tracking =
      ahead === 0 && behind === 0
        ? `up to date with ${upName}`
        : `${ahead} ahead, ${behind} behind ${upName}`;
  }
} else {
  tracking = 'no upstream configured';
}

console.log('VIceBench — orientation');
console.log('=======================');
console.log(`Repo      ${remoteUrl}`);
console.log(`Branch    ${branch}  (${tracking})`);
console.log(`HEAD      ${head}  ${subject}`);
if (status === '') {
  console.log('Tree      clean');
} else {
  const lines = status.split(/\r?\n/);
  const untracked = lines.filter((l) => l.startsWith('??')).length;
  const other = lines.length - untracked;
  console.log(`Tree      ${other} modified/staged, ${untracked} untracked`);
  for (const l of lines.slice(0, 12)) console.log(`          ${l}`);
  if (lines.length > 12) console.log(`          … ${lines.length - 12} more`);
}

// ── 2. Recent CI (latest run per workflow) ────────────────────────────────
if (!noCi) {
  console.log('');
  console.log('Recent CI (latest run per workflow)');
  const gh = run(
    'gh',
    ['run', 'list', '--limit', '40', '--json', 'workflowName,headSha,conclusion,event'],
    { timeout: 20000 },
  );
  let runs = null;
  if (gh.status === 0) {
    try {
      runs = JSON.parse(gh.stdout);
    } catch {
      runs = null;
    }
  }
  if (!runs) {
    console.log('  (unavailable — gh not installed/authed, or no network)');
  } else if (runs.length === 0) {
    console.log('  (no runs found for this branch)');
  } else {
    const latest = new Map();
    for (const r of runs) {
      if (!latest.has(r.workflowName)) latest.set(r.workflowName, r);
    }
    for (const [name, r] of latest) {
      const mark =
        r.conclusion === 'success'
          ? '✓'
          : r.conclusion === 'failure'
            ? '✗'
            : r.conclusion === null
              ? '⋯' // still running
              : '·'; // cancelled / other
      const state = r.conclusion ?? 'running';
      console.log(
        `  ${mark} ${name.padEnd(30)} ${r.headSha.slice(0, 7)}  ${r.event}  (${state})`,
      );
    }
  }
}

// ── 3. Settings feed freshness ────────────────────────────────────────────
if (!noFeed) {
  console.log('');
  console.log('Settings feed (KelboLive/vicebench-feed)');
  try {
    const res = await fetch(FEED_INDEX_URL, {
      headers: { 'User-Agent': USER_AGENT },
      signal: AbortSignal.timeout(15000),
    });
    if (!res.ok) {
      console.log(`  (unavailable — HTTP ${res.status})`);
    } else {
      const index = await res.json();
      const ageH = (Date.now() - Date.parse(index.generated_at)) / 3_600_000;
      const stale = ageH > FEED_MAX_AGE_HOURS ? '  ← STALE (older than the app trusts)' : '';
      console.log(`  generated ${index.generated_at}  (${ageH.toFixed(1)} h ago)${stale}`);
      for (const layer of index.layers ?? []) {
        console.log(
          `  ${layer.layer.padEnd(16)} ${String(layer.setting_count).padStart(4)} settings  (${layer.repo}@${layer.ref})`,
        );
      }
    }
  } catch {
    console.log('  (unavailable — fetch failed or timed out)');
  }
}

// ── Pointers ──────────────────────────────────────────────────────────────
console.log('');
console.log('Read first:   AGENTS.md — commands, architecture map, rules');
console.log('Fast check:   node tools/gate.mjs --quick   (static checks only)');
console.log('Full gate:    node tools/gate.mjs           (run before committing)');
console.log('Scratch:      .scratch/ is gitignored — throwaway files go there');