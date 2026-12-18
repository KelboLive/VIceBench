import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, '..');

const HELP = `check-vendor-sync.mjs — diff the vendored settings registries against their upstream sources

The three files under src-tauri/src/vendor/ are hand-copied, point-in-time
snapshots of upstream runner-repo files. ViceBench does NOT pin the upstream
commit or ref, so re-sync is manual and this tool is an on-demand check, not
a CI gate: YOU supply the upstream repo and the ref to compare against.

Usage:
  node tools/check-vendor-sync.mjs [options] [name ...]

  name            One or more vendored file names (default: all of them):
                    settings_registry
                    larp_settings_registry
                    larp_more_better_settings_registry

Options:
  --repo OWNER/REPO   Repo slug (overrides the config map)
  --host HOST         Raw-file host; default GitHub (raw.githubusercontent.com).
                      A Gitea/Forgejo host (e.g. git.larpcity.xyz) uses
                      /{repo}/raw/branch/{ref}/{path}, so --ref is a branch.
  --path PATH         Path of the file inside the upstream repo
  --ref REF           Git ref to fetch: branch, tag, or commit SHA
  --local FILE        Local vendored file (path relative to the repo root)
  --url URL           Full raw-file URL; overrides --repo/--host/--path/--ref.
                      Use this to pin a tag/commit on a Gitea host, whose
                      /raw/branch/ form only resolves branches.
  --max-hunks N       Max diff hunks to print (default 20; 0 = print all)
  --help              Show this help

With no name arguments the tool checks every entry of the SOURCES config map
at the top of this script. With --repo/--path/--ref/--local it checks one
ad-hoc target instead (all four are required then).

The comparison ignores line-ending differences (the vendored copies are CRLF,
the raw hosts serve LF) and ignores the ViceBench provenance note at the top of
each vendored file; it checks that the upstream file's own header block is
present verbatim in the local copy, then diffs the code bodies.

Exit codes:
  0  every checked file is in sync with its upstream ref
  1  drift found in at least one file
  2  error (bad arguments, fetch failure, missing local file)
`;

// ---------------------------------------------------------------------------
// Config map: where each vendored file came from.
//
// These repo slugs are BEST-EFFORT identification, NOT pinned provenance —
// ViceBench records no upstream commit anywhere. Verify the slug, and pass
// --ref (or edit the ref here) to choose the commit/branch to compare
// against. Everything here can be overridden from the CLI.
// ---------------------------------------------------------------------------
const SOURCES = {
  settings_registry: {
    repo: 'skuza-oss/vodka', // VODKA
    path: 'crates/larp-game/src/settings.rs',
    ref: 'main',
    local: 'src-tauri/src/vendor/settings_registry.rs',
  },
  larp_settings_registry: {
    repo: 'larpcity/larp', // LARPCity. The GitHub repo is DMCA-blocked (since
    // 2026-12-16); the project mirrors it on a Gitea host at git.larpcity.xyz,
    // which is what `host` points at. Gitea raw URLs use /raw/branch/<ref>/, so
    // `ref` here is a branch name; for a tag/commit pass a full --url.
    host: 'git.larpcity.xyz',
    path: 'crates/larp-game/src/settings.rs',
    ref: 'main',
    local: 'src-tauri/src/vendor/larp_settings_registry.rs',
    knownDeviation:
      'The vendored copy intentionally drops the upstream `locale_tests` module (see the file header), so removed lines at the end of the diff are expected.',
  },
  larp_more_better_settings_registry: {
    repo: 'larp-more-better/larp-more-better',
    path: 'crates/larp-game/src/settings.rs',
    ref: 'main',
    local: 'src-tauri/src/vendor/larp_more_better_settings_registry.rs',
  },
};

function fail(msg) {
  console.error(`error: ${msg}`);
  process.exit(2);
}

function parseArgs(argv) {
  const opts = { names: [], overrides: {} };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === '--help' || a === '-h') {
      console.log(HELP);
      process.exit(0);
    } else if (
      a === '--repo' ||
      a === '--host' ||
      a === '--path' ||
      a === '--ref' ||
      a === '--local' ||
      a === '--url'
    ) {
      const key = a.slice(2);
      const val = argv[++i];
      if (val === undefined || val.startsWith('--')) fail(`${a} needs a value`);
      opts.overrides[key] = val;
    } else if (a === '--max-hunks') {
      const val = argv[++i];
      if (val === undefined || !/^\d+$/.test(val)) fail('--max-hunks needs a non-negative integer');
      opts.maxHunks = Number(val);
    } else if (a.startsWith('--')) {
      fail(`unknown option ${a} (see --help)`);
    } else {
      opts.names.push(a);
    }
  }
  return opts;
}

// Split into lines with line endings normalized to LF (vendored copies are
// CRLF on Windows; GitHub raw serves LF — that must not count as drift).
function lines(text) {
  return text.replace(/\r\n/g, '\n').split('\n');
}

// The leading run of `//!` comment lines (the file's header block).
function headerBlock(ls) {
  let n = 0;
  while (n < ls.length && ls[n].startsWith('//!')) n++;
  return ls.slice(0, n);
}

// Longest-common-subsequence diff of two line arrays. Returns an op list:
// {t:'='|'-'|'+', ai?, bi?} where '-' = only in local (removed),
// '+' = only in upstream (added).
function diffLines(a, b) {
  const n = a.length;
  const m = b.length;
  const w = m + 1;
  const dp = new Int32Array((n + 1) * w);
  for (let i = n - 1; i >= 0; i--) {
    for (let j = m - 1; j >= 0; j--) {
      dp[i * w + j] =
        a[i] === b[j]
          ? dp[(i + 1) * w + j + 1] + 1
          : Math.max(dp[(i + 1) * w + j], dp[i * w + j + 1]);
    }
  }
  const ops = [];
  let i = 0;
  let j = 0;
  while (i < n && j < m) {
    if (a[i] === b[j]) {
      ops.push({ t: '=' });
      i++;
      j++;
    } else if (dp[(i + 1) * w + j] >= dp[i * w + j + 1]) {
      ops.push({ t: '-' });
      i++;
    } else {
      ops.push({ t: '+' });
      j++;
    }
  }
  while (i < n) {
    ops.push({ t: '-' });
    i++;
  }
  while (j < m) {
    ops.push({ t: '+' });
    j++;
  }
  return ops;
}

const TRUNCATE_AT = 240;

function shown(line) {
  return line.length > TRUNCATE_AT ? line.slice(0, TRUNCATE_AT) + ' …[truncated]' : line;
}

// Group the op list into unified-style hunks with `context` lines around each
// change. Returns { hunks, added, removed }.
function buildHunks(ops, localLines, upLines, context) {
  // Attach line indices to the ops while walking them.
  let ai = 0;
  let bi = 0;
  const indexed = ops.map((op) => {
    if (op.t === '=') return { t: '=', ai: ai++, bi: bi++ };
    if (op.t === '-') return { t: '-', ai: ai++, bi: undefined };
    return { t: '+', ai: undefined, bi: bi++ };
  });

  let added = 0;
  let removed = 0;
  for (const op of indexed) {
    if (op.t === '+') added++;
    else if (op.t === '-') removed++;
  }

  const hunks = [];
  let i = 0;
  while (i < indexed.length) {
    if (indexed[i].t === '=') {
      i++;
      continue;
    }
    const start = i;
    let end = i;
    while (end < indexed.length && indexed[end].t !== '=') end++;
    const from = Math.max(0, start - context);
    const to = Math.min(indexed.length, end + context);
    const prev = hunks[hunks.length - 1];
    if (prev && from <= prev.to) {
      // Context ranges overlap: extend the previous hunk instead of repeating lines.
      prev.to = to;
      prev.body = buildHunkBody(indexed, prev.from, to, localLines, upLines);
      i = end;
      continue;
    }
    hunks.push({ startLine: start, from, to, body: buildHunkBody(indexed, from, to, localLines, upLines) });
    i = end;
  }
  return { hunks, added, removed };
}

function buildHunkBody(indexed, from, to, localLines, upLines) {
  const body = [];
  for (let k = from; k < to; k++) {
    const op = indexed[k];
    if (op.t === '=') body.push(` ${shown(localLines[op.ai])}`);
    else if (op.t === '-') body.push(`-${shown(localLines[op.ai])}`);
    else body.push(`+${shown(upLines[op.bi])}`);
  }
  return body;
}

// Build the raw-file URL for a source. A full `url` override wins; otherwise
// GitHub uses raw.githubusercontent.com, and a Gitea/Forgejo host (set via
// `host`) uses /{repo}/raw/branch/{ref}/{path} — its /raw/branch/ form only
// resolves branches, so use --url to pin a tag/commit there.
function rawUrl(cfg) {
  if (cfg.url) return cfg.url;
  const host = cfg.host || 'github';
  if (host === 'github') {
    return `https://raw.githubusercontent.com/${cfg.repo}/${cfg.ref}/${cfg.path}`;
  }
  return `https://${host}/${cfg.repo}/raw/branch/${cfg.ref}/${cfg.path}`;
}

async function fetchUpstream(cfg) {
  const url = rawUrl(cfg);
  let res;
  try {
    res = await fetch(url, { headers: { 'User-Agent': 'vicebench-check-vendor-sync' } });
  } catch (e) {
    throw new Error(`fetch failed for ${url}: ${e.message}`);
  }
  if (!res.ok) {
    let hint = '';
    if (res.status === 404) {
      hint = ' — check the repo slug, path and ref; the repo may be private, blocked, or the file may not exist at that ref';
    } else if (res.status === 403 || res.status === 451) {
      hint = ' — the host is refusing access (rate limit, or the repo is blocked)';
    }
    throw new Error(`fetch failed for ${url}: HTTP ${res.status}${hint}`);
  }
  return { url, text: await res.text() };
}

async function checkOne(name, cfg, opts) {
  const localPath = path.resolve(repoRoot, cfg.local);
  const host = cfg.host || 'github';
  console.log(`\n=== ${name} ===`);
  console.log(`  upstream: ${cfg.repo} @ ${cfg.ref} — ${cfg.path}${host === 'github' ? '' : ` (host: ${host})`}`);
  console.log(`  local:    ${cfg.local}`);

  if (!fs.existsSync(localPath)) throw new Error(`local vendored file not found: ${cfg.local}`);
  const localText = fs.readFileSync(localPath, 'utf8');
  const { url, text: upText } = await fetchUpstream(cfg);
  console.log(`  fetched:  ${url}`);

  const localLines = lines(localText);
  const upLines = lines(upText);

  // 1. Header check: the upstream file's own `//!` header block must appear
  //    verbatim inside the local copy (the local file additionally carries a
  //    ViceBench provenance note above it, which is expected to differ).
  const upHeader = headerBlock(upLines);
  let headerOk = true;
  if (upHeader.length > 0) {
    headerOk = localText.replace(/\r\n/g, '\n').includes(upHeader.join('\n'));
    if (!headerOk) {
      console.log('  header:  DRIFT — the upstream file header block is not present verbatim in the local copy');
    } else {
      console.log(`  header:  upstream header block (${upHeader.length} lines) present verbatim in the local copy`);
    }
  }

  // 2. Body check: strip the leading `//!` block from both sides (local's
  //    provenance note + upstream header vs upstream header) and diff the
  //    code bodies.
  const localBody = localLines.slice(headerBlock(localLines).length);
  const upBody = upLines.slice(upHeader.length);
  const ops = diffLines(localBody, upBody);
  const { hunks, added, removed } = buildHunks(ops, localBody, upBody, 3);

  const drift = added > 0 || removed > 0 || !headerOk;
  if (!drift) {
    console.log(`  body:    in sync (${localBody.length} local lines vs ${upBody.length} upstream lines)`);
    console.log('  result:  IN SYNC');
    return false;
  }

  console.log(
    `  body:    ${localBody.length} local lines vs ${upBody.length} upstream lines — ` +
      `+${added} added, -${removed} removed in ${hunks.length} hunk(s)`,
  );
  if (cfg.knownDeviation) console.log(`  note:    known deviation: ${cfg.knownDeviation}`);
  console.log('  result:  DRIFT');
  const max = opts.maxHunks ?? 20;
  const shownHunks = max === 0 ? hunks : hunks.slice(0, max);
  for (const h of shownHunks) {
    console.log(`  @@ body line ${h.startLine + 1} @@`);
    for (const l of h.body) console.log(`  ${l}`);
  }
  if (shownHunks.length < hunks.length) {
    console.log(`  ... ${hunks.length - shownHunks.length} more hunk(s) not shown (use --max-hunks 0 for all)`);
  }
  return true;
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  const overrideKeys = Object.keys(opts.overrides);

  let targets;
  if (overrideKeys.length > 0) {
    // Ad-hoc single target. Either a full --url (+ --local), or the
    // --repo/--path/--ref/--local quartet.
    if (opts.names.length > 0) {
      fail('pass either file names or override flags, not both');
    }
    if (opts.overrides.url) {
      if (!opts.overrides.local) fail('--local is required with --url');
    } else {
      for (const k of ['repo', 'path', 'ref', 'local']) {
        if (!opts.overrides[k]) {
          fail(`--${k} is required for an ad-hoc check (got only ${overrideKeys.join(', ')})`);
        }
      }
    }
    targets = [['ad-hoc', opts.overrides]];
  } else {
    const names = opts.names.length > 0 ? opts.names : Object.keys(SOURCES);
    targets = [];
    for (const name of names) {
      const cfg = SOURCES[name];
      if (!cfg) fail(`unknown vendored file name "${name}" (known: ${Object.keys(SOURCES).join(', ')})`);
      targets.push([name, cfg]);
    }
  }

  let drifted = false;
  let errored = false;
  for (const [name, cfg] of targets) {
    try {
      const d = await checkOne(name, cfg, opts);
      if (d) drifted = true;
    } catch (e) {
      console.error(`error: ${name}: ${e.message}`);
      errored = true;
    }
  }

  console.log('');
  if (errored) {
    console.log('One or more checks failed with errors (exit 2).');
    process.exit(2);
  }
  if (drifted) {
    console.log('Drift found: at least one vendored file differs from its upstream ref (exit 1).');
    console.log('Re-sync is manual: re-copy the upstream file over the vendored one, then update its header note.');
    process.exit(1);
  }
  console.log('All checked files are in sync with their upstream refs (exit 0).');
  process.exit(0);
}

main();
