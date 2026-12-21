// check-repo-description.mjs — keep the repo's public face honest.
//
// Two drift-prone things a compile can't catch:
//   1. The GitHub repo's About description drifting from the canonical text
//      in tools/repo-description.txt — it's easy to edit it on github.com
//      and never commit the change, so the repo's front page quietly stops
//      matching the app.
//   2. README.md pointing at files that no longer exist — renamed or deleted
//      screenshots, docs, plugin folders, or source paths.
//
// Dependency-free like the rest of tools/: plain Node, check/apply split,
// exit codes 0 (ok) / 1 (drift) / 2 (error). `--fix` re-syncs the GitHub
// description from the canonical file (local convenience; needs `gh`
// authenticated — CI never runs it).
//
// What this does NOT check: whether the README's prose still matches the app
// (feature framing, hard-coded counts, screenshot captions). That's the human
// docs sweep in CONTRIBUTING.md's release checklist; this script catches the
// mechanically checkable subset — description sync and dangling references.
//
// Run by .github/workflows/repo-meta.yml on every push to main (no path
// filter — the description can drift with no repo change at all), on PRs
// touching the checked files, and weekly via cron.

import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, '..');

const REPO = 'KelboLive/VIceBench';
const CANONICAL_REL = 'tools/repo-description.txt';
const README_REL = 'README.md';

// Backtick-quoted paths are only checked when they start with one of these
// local top-level dirs — the README also quotes upstream paths (e.g.
// `crates/larp-game/src/settings.rs`) that aren't this repo's to resolve.
const LOCAL_TOP_DIRS = [
  'src-tauri/',
  'frontend/',
  'assets/',
  'docs/',
  'tools/',
  'route-pack/',
  'vicehook-plugin/',
  'kerosene-addon/',
  '.github/',
];

// Markdown links/images with a relative local target. Absolute URLs, pure
// anchors (#section), and mailto: are skipped; a trailing #anchor on a local
// target is stripped before the existence check.
function markdownRefs(text) {
  const refs = new Set();
  for (const m of text.matchAll(/!?\[[^\]]*\]\(([^)\s]+)\)/g)) {
    let target = m[1];
    if (/^(https?:|mailto:|#)/i.test(target)) continue;
    target = target.split('#')[0];
    if (target !== '') refs.add(target);
  }
  return [...refs];
}

function backtickPathRefs(text) {
  const refs = new Set();
  for (const m of text.matchAll(/`([^`]+)`/g)) {
    const token = m[1];
    if (LOCAL_TOP_DIRS.some((dir) => token.startsWith(dir))) refs.add(token);
  }
  return [...refs];
}

async function fetchLiveDescription() {
  const headers = {
    'User-Agent': 'vicebench-repo-meta-check',
    Accept: 'application/vnd.github+json',
  };
  // GITHUB_TOKEN when present (CI passes it) — the repo is public, so the
  // unauthenticated path works locally too.
  const token = process.env.GITHUB_TOKEN;
  if (token) headers.Authorization = `Bearer ${token}`;
  const res = await fetch(`https://api.github.com/repos/${REPO}`, { headers });
  if (!res.ok) {
    throw new Error(`GitHub API returned ${res.status} for ${REPO}`);
  }
  const json = await res.json();
  return (json.description ?? '').trim();
}

function applyDescriptionFix(canonical) {
  const r = spawnSync('gh', ['repo', 'edit', REPO, '--description', canonical], {
    stdio: 'inherit',
  });
  if (r.error || r.status !== 0) {
    console.error(
      '--fix failed: could not run `gh repo edit`. Is gh installed and authenticated?',
    );
    return false;
  }
  console.log(`GitHub description updated from ${CANONICAL_REL}.`);
  return true;
}

async function main() {
  const fix = process.argv.includes('--fix');
  const drift = [];

  // Check 1: the live About description matches the canonical file.
  const canonicalPath = path.join(repoRoot, CANONICAL_REL);
  if (!fs.existsSync(canonicalPath)) {
    console.error(`Missing canonical description file: ${CANONICAL_REL}`);
    process.exit(2);
  }
  const canonical = fs.readFileSync(canonicalPath, 'utf8').trim();
  let live;
  try {
    live = await fetchLiveDescription();
  } catch (e) {
    console.error(`Could not fetch the repo description: ${e.message}`);
    process.exit(2);
  }
  if (live !== canonical) {
    if (fix) {
      if (!applyDescriptionFix(canonical)) process.exit(2);
    } else {
      drift.push(
        `GitHub description differs from ${CANONICAL_REL}.\n` +
          `  live:      ${live === '' ? '(empty)' : live}\n` +
          `  canonical: ${canonical}\n` +
          `Fix: update ${CANONICAL_REL} to the intended text, then run ` +
          '`node tools/check-repo-description.mjs --fix` (or `gh repo edit ' +
          REPO + ' --description "..."`) and commit the file.',
      );
    }
  }

  // Check 2: every local reference in README.md resolves.
  const readmePath = path.join(repoRoot, README_REL);
  if (!fs.existsSync(readmePath)) {
    console.error(`Missing ${README_REL}`);
    process.exit(2);
  }
  const readme = fs.readFileSync(readmePath, 'utf8');
  const refs = [...markdownRefs(readme), ...backtickPathRefs(readme)];
  const missing = refs.filter((r) => !fs.existsSync(path.join(repoRoot, r)));
  if (missing.length > 0) {
    drift.push(
      `${README_REL} references ${missing.length} path(s) that don't exist:\n` +
        missing.map((r) => `  - ${r}`).join('\n') +
        `\nFix: update the reference (or restore the file) in ${README_REL}.`,
    );
  }

  if (drift.length > 0) {
    console.error(drift.join('\n\n'));
    process.exit(1);
  }
  console.log(
    `Repo meta ok: description matches ${CANONICAL_REL}; ` +
      `all ${refs.length} local README references resolve.`,
  );
  process.exit(0);
}

main();