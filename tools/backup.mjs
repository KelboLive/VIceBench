// Keeps a copy of everything GitHub has on VIceBench, for the day GitHub doesn't.
//
//   node tools/backup.mjs <folder>      e.g. node tools/backup.mjs D:\VIceBench-backup.git
//
// The folder is a bare git mirror (made if it isn't there) with all branches, tags
// and pull requests. What git doesn't hold goes in its `github` folder: every
// release with its installers, the issues, and what was said on them.
//
// It only ever adds. A branch that's deleted on GitHub stays here, and one that's
// rewritten keeps its old end under refs/kept. When GitHub doesn't answer, or
// doesn't have the project any more, what's here stays as it is.
//
// To work from it:           git clone <folder> VIceBench
// To put it somewhere new:   git -C <folder> push <address> "refs/heads/*:refs/heads/*" "refs/tags/*:refs/tags/*"

import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';

const OWNER = 'KelboLive';
const REPO = `${OWNER}/VIceBench`;
const API = `https://api.github.com/repos/${REPO}`;

const folder = process.argv[2] && path.resolve(process.argv[2]);
if (!folder) {
  console.error('Where to? node tools/backup.mjs <folder>');
  process.exit(2);
}

function git(dir, ...args) {
  // The folder can belong to another account of the same PC.
  const r = spawnSync('git', ['-c', 'safe.directory=*', '-C', dir, ...args], {
    encoding: 'utf8',
    env: { ...process.env, GIT_TERMINAL_PROMPT: '0' },
    maxBuffer: 1 << 28,
  });
  if (r.error) throw r.error;
  if (r.status !== 0) throw new Error(`git ${args[0]}: ${r.stderr.trim()}`);
  return r.stdout;
}

const tips = (dir) =>
  new Map(
    git(dir, 'for-each-ref', '--format=%(refname) %(objectname)', 'refs/heads', 'refs/tags')
      .split('\n')
      .filter(Boolean)
      .map((line) => line.split(' ')),
  );

/** Brings a bare mirror up to date without losing anything it had. */
function mirror(dir, url) {
  if (!fs.existsSync(path.join(dir, 'HEAD'))) {
    fs.mkdirSync(dir, { recursive: true });
    git(dir, 'init', '--quiet', '--bare', '--initial-branch=main');
  }
  const before = tips(dir);
  git(dir, 'fetch', '--quiet', '--no-prune', '--no-auto-gc', url, '+refs/*:refs/*');
  let changed = 0;
  for (const [ref, now] of tips(dir)) {
    const was = before.get(ref);
    if (was === now) continue;
    changed += 1;
    if (was === undefined) continue;
    const carriesOn =
      ref.startsWith('refs/heads/') &&
      git(dir, 'rev-list', '--count', `${now}..${was}`).trim() === '0';
    if (!carriesOn) git(dir, 'update-ref', `refs/kept/${ref.slice(5)}/${was.slice(0, 12)}`, was);
  }
  return changed;
}

async function get(url, accept = 'application/vnd.github+json') {
  const headers = { 'User-Agent': 'vicebench-backup', Accept: accept };
  if (process.env.GITHUB_TOKEN && url.startsWith(API)) {
    headers.Authorization = `Bearer ${process.env.GITHUB_TOKEN}`;
  }
  const res = await fetch(url, { headers });
  if (!res.ok) throw new Error(`GitHub answered ${res.status} for ${url}`);
  return res;
}

async function all(what) {
  const found = [];
  for (let page = 1; ; page += 1) {
    const sep = what.includes('?') ? '&' : '?';
    const some = await (await get(`${API}/${what}${sep}per_page=100&page=${page}`)).json();
    found.push(...some);
    if (some.length < 100) return found;
  }
}

/** Written beside its place first, so a cut-off write never replaces a good file. */
function put(file, bytes) {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(`${file}.part`, bytes);
  fs.renameSync(`${file}.part`, file);
}

const sha256 = (bytes) => `sha256:${createHash('sha256').update(bytes).digest('hex')}`;

async function releases(dir) {
  const list = await all('releases');
  let fetched = 0;
  for (const release of list) {
    for (const asset of release.assets) {
      const file = path.join(dir, 'releases', path.basename(release.tag_name), path.basename(asset.name));
      if (fs.existsSync(file)) {
        const have = fs.readFileSync(file);
        if (asset.digest ? sha256(have) === asset.digest : have.length === asset.size) continue;
      }
      const res = await get(asset.browser_download_url, 'application/octet-stream');
      const bytes = Buffer.from(await res.arrayBuffer());
      if (bytes.length !== asset.size || (asset.digest && sha256(bytes) !== asset.digest)) {
        throw new Error(`${release.tag_name}/${asset.name} didn't arrive whole.`);
      }
      put(file, bytes);
      fetched += 1;
    }
  }
  return { list, fetched };
}

/** What's in a saved list and not on GitHub any more stays in it. */
function keep(file, list) {
  const before = fs.existsSync(file) ? JSON.parse(fs.readFileSync(file, 'utf8')) : [];
  const here = new Set(list.map((entry) => entry.id));
  const merged = [...list, ...before.filter((entry) => !here.has(entry.id))];
  put(file, JSON.stringify(merged, null, 1));
  return merged.length;
}

try {
  const changed = mirror(folder, `https://github.com/${REPO}.git`);
  const extra = path.join(folder, 'github');
  // The settings lists the app looks up.
  mirror(path.join(extra, 'vicebench-feed.git'), `https://github.com/${OWNER}/vicebench-feed.git`);

  const { list, fetched } = await releases(extra);
  keep(path.join(extra, 'releases.json'), list);
  const issues = keep(path.join(extra, 'issues.json'), await all('issues?state=all'));
  keep(path.join(extra, 'pulls.json'), await all('pulls?state=all'));
  keep(path.join(extra, 'comments.json'), await all('issues/comments'));
  keep(path.join(extra, 'review-comments.json'), await all('pulls/comments'));
  put(path.join(extra, 'last-backup.txt'), `${new Date().toISOString()}\n`);
  console.log(
    `Backed up to ${folder}: ${changed} branches and tags changed, ${fetched} release files fetched. ` +
      `It holds ${list.length} releases, and ${issues} issues and pull requests.`,
  );
} catch (e) {
  console.error(`The backup isn't complete. What was there is still there. ${e.message}`);
  process.exitCode = 1;
}
