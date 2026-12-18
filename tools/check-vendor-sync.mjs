import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { SOURCES, lines, headerBlock, diffLines, buildHunks, fetchUpstream, applyCopyScrub, escapeRegExp, findModuleStripStart, textOffsetAt } from './vendor-sources.mjs';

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
present verbatim at the END of the local copy's leading //! block (the same
position check sync-vendor.mjs uses), then diffs the code bodies.

It also tolerates the known deviation that sync-vendor.mjs re-injects
\`#![allow(clippy::unwrap_used)]\` into the vendored test modules that call
\`.unwrap()\` (upstream carries no such allow): that line is stripped from the
local body before the diff, so it never counts as drift.

It also applies the copy-scrub deviation (commit 4fe4372: user-facing strings
say "'coming soon" instead of "the game") to the upstream body before the diff,
so the scrub in the local copy never counts as drift — the same scrub
sync-vendor.mjs re-applies when it writes.

It also applies the known-deviation module strip that sync-vendor.mjs performs
for larp_settings_registry (the vendored copy drops the upstream \`locale_tests\`
module): the same span is stripped from the upstream body before the diff, so
the intentionally-dropped module never counts as drift.

Exit codes:
  0  every checked file is in sync with its upstream ref
  1  drift found in at least one file
  2  error (bad arguments, fetch failure, missing local file)
`;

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

// Mirrored from sync-vendor.mjs: true when `needle` is exactly the trailing
// `needle.length` lines of `haystack`. Used for the header-position check —
// a plain substring match would pass on a zero-length header and on a header
// appearing anywhere in the file, which is too loose.
function endsWithLines(haystack, needle) {
  if (needle.length > haystack.length) return false;
  const offset = haystack.length - needle.length;
  for (let i = 0; i < needle.length; i++) {
    if (haystack[offset + i] !== needle[i]) return false;
  }
  return true;
}

// Known deviation mirrored from sync-vendor.mjs: after a sync, these test
// modules carry a re-injected `#![allow(clippy::unwrap_used)]` line that the
// upstream file does not have (the crate-level `#![deny(clippy::unwrap_used)]`
// in src-tauri/src/main.rs is re-allowed locally so the vendored tests pass
// the CI clippy gate). The line is stripped from the local body before the
// diff so it is not reported as unexpected drift.
const ALLOW_LINE = '#![allow(clippy::unwrap_used)]';
const ALLOW_REINJECT = {
  settings_registry: ['tests'],
  larp_settings_registry: ['renamed_tests'],
};

// Remove the re-injected allow line from the first line of each named test
// module in bodyLines. Returns { lines, found } where `found` lists the
// modules the line was actually removed from.
function stripReinjectedAllows(bodyLines, moduleNames) {
  const out = [];
  const found = [];
  for (let i = 0; i < bodyLines.length; i++) {
    out.push(bodyLines[i]);
    const modName = moduleNames.find((name) =>
      new RegExp(`^\\s*(?:pub(?:\\([^)]*\\))?\\s+)?mod\\s+${escapeRegExp(name)}\\b`).test(bodyLines[i]),
    );
    if (modName === undefined) continue;
    const next = bodyLines[i + 1];
    if (next !== undefined && next.trim() === ALLOW_LINE) {
      found.push(modName);
      i++; // skip the allow line that follows the module opening
    }
  }
  return { lines: out, found };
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

  // 1. Header check: the upstream file's own `//!` header block must sit at
  //    the END of the local copy's leading `//!` block (the local file carries
  //    a ViceBench provenance note above it, which is expected to differ).
  //    Mirrors sync-vendor.mjs: line-for-line suffix match at the expected
  //    position, and an empty upstream header is an error, not a free pass.
  const upHeader = headerBlock(upLines);
  if (upHeader.length === 0) {
    throw new Error('upstream file has no leading //! header block; cannot verify the header position');
  }
  const localHeader = headerBlock(localLines);
  const headerOk = endsWithLines(localHeader, upHeader);
  if (!headerOk) {
    console.log(
      `  header:  DRIFT — the upstream header block (${upHeader.length} lines) is not present verbatim ` +
        `at the end of the local leading //! block (${localHeader.length} lines)`,
    );
  } else {
    console.log(
      `  header:  upstream header block (${upHeader.length} lines) present verbatim at the end of the ` +
        `local leading //! block`,
    );
  }

  // 2. Body check: strip the leading `//!` block from both sides (local's
  //    provenance note + upstream header vs upstream header) and diff the
  //    code bodies. The re-injected `#![allow(clippy::unwrap_used)]` known
  //    deviation (see ALLOW_REINJECT above) is stripped from the local body
  //    first so it does not count as drift.
  let localBody = localLines.slice(headerBlock(localLines).length);
  const allowModules = ALLOW_REINJECT[name] ?? [];
  let allowFound = [];
  if (allowModules.length > 0) {
    const stripped = stripReinjectedAllows(localBody, allowModules);
    localBody = stripped.lines;
    allowFound = stripped.found;
    if (allowFound.length > 0) {
      console.log(
        `  note:    known deviation: stripped re-injected ${ALLOW_LINE} from mod ` +
          `${allowFound.join(', ')} before diffing (sync-vendor.mjs adds it; upstream has none)`,
      );
    }
  }
  // Apply the known-deviation module strip (cfg.stripModule — larp_settings_registry
  // drops the upstream `locale_tests` module) to the upstream body, mirroring
  // sync-vendor.mjs's stripModuleToEof, so the intentionally-dropped module never
  // reads as drift. Both tools locate the strip point with the shared
  // findModuleStripStart, so they cannot disagree about where it starts.
  let upBodyLines = upLines.slice(upHeader.length);
  if (cfg.stripModule) {
    const cfgIdx = findModuleStripStart(upLines, upHeader.length, cfg.stripModule);
    // Mirror sync-vendor.mjs's stripModuleToEof: slice the normalized upstream
    // text at the byte offset where the #[cfg(test)] line begins, so the kept
    // span retains the terminating newline of its last line. Re-joining a line
    // slice would drop that newline and read as a spurious one-line drift.
    const upLf = upText.replace(/\r\n/g, '\n');
    upBodyLines = lines(upLf.slice(0, textOffsetAt(upLines, cfgIdx))).slice(upHeader.length);
    console.log(
      `  note:    known deviation: stripped mod ${cfg.stripModule} from upstream line ` +
        `${cfgIdx + 1} to EOF before diffing (sync-vendor.mjs drops it; the vendored copy omits it)`,
    );
  }
  // Apply the copy-scrub deviation (commit 4fe4372) to the upstream body so
  // the "'coming soon" scrub in the local copy never counts as drift — the
  // same scrub sync-vendor.mjs re-applies when it writes.
  const upBody = lines(applyCopyScrub(upBodyLines.join('\n')));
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
