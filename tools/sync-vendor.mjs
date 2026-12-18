import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { SOURCES, headerBlock, diffLines, buildHunks, fetchUpstream, applyCopyScrub } from './vendor-sources.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, '..');

const HELP = `sync-vendor.mjs — re-sync vendored settings registries from their upstream sources

Reconstructs each vendored file under src-tauri/src/vendor/ as:

  [existing ViceBench provenance //! note] + [upstream header block + body]

with known deviations applied:

  - larp_settings_registry: strip the upstream locale_tests module, from the
    #[cfg(test)] line immediately preceding \`mod locale_tests\` through EOF.
  - settings_registry and larp_settings_registry: re-inject
    \`#![allow(clippy::unwrap_used)]\` as the first line of the test module(s)
    that call \`.unwrap()\` (upstream carries no such allow; the crate-level
    \`#![deny(clippy::unwrap_used)]\` in src-tauri/src/main.rs is re-allowed
    locally so the vendored tests pass the CI clippy gate).
  - all three: re-apply the copy scrub — user-facing strings say
    "'coming soon" instead of "the game" (commit 4fe4372). Only non-comment
    lines are scrubbed (\`about:\` literals and default-text \`Some(...)\`
    arms); comments are left alone.

By default this is a DRY RUN: it prints, per registry, the +/- line counts and
a short unified diff of what would change, and writes nothing. Pass --apply to
write the reconstructed files (preserving CRLF).

Usage:
  node tools/sync-vendor.mjs [options]

  name                  One of:
                          settings_registry
                          larp_settings_registry
                          larp_more_better_settings_registry

Options:
  --apply               Write reconstructed files (default: dry-run)
  --out DIR             With --apply, write each reconstructed file into DIR
                        (by basename) instead of overwriting it in place
  --only NAME           Sync only one registry (repeatable)
  --max-hunks N         Max diff hunks to print (default 5; 0 = print all)
  --help                Show this help

Exit codes:
  0  sync completed (or dry-run printed)
  2  error (bad arguments, fetch failure, missing local file, upstream header
     block no longer matches the local note, or known-deviation marker missing)
`;

function fail(msg) {
  console.error(`error: ${msg}`);
  process.exit(2);
}

function parseArgs(argv) {
  const opts = { apply: false, only: [], maxHunks: 5 };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === '--help' || a === '-h') {
      console.log(HELP);
      process.exit(0);
    } else if (a === '--apply') {
      opts.apply = true;
    } else if (a === '--only' || a === '--out') {
      const val = argv[++i];
      if (val === undefined || val.startsWith('--')) fail(`${a} needs a value`);
      if (a === '--only') opts.only.push(val);
      else opts.out = val;
    } else if (a === '--max-hunks') {
      const val = argv[++i];
      if (val === undefined || !/^\d+$/.test(val)) fail('--max-hunks needs a non-negative integer');
      opts.maxHunks = Number(val);
    } else if (a.startsWith('--')) {
      fail(`unknown option ${a} (see --help)`);
    } else {
      fail(`unexpected argument "${a}" (use --only ${a} to select a registry)`);
    }
  }
  return opts;
}

function toLf(text) {
  return text.replace(/\r\n?/g, '\n');
}

function endsWithLines(haystack, needle) {
  if (needle.length > haystack.length) return false;
  const offset = haystack.length - needle.length;
  for (let i = 0; i < needle.length; i++) {
    if (haystack[offset + i] !== needle[i]) return false;
  }
  return true;
}

function escapeRegExp(s) {
  return s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

// Apply a known deviation that drops a module that runs to EOF: strip from
// the `#[cfg(test)]` line immediately preceding `mod <module>` through EOF.
function stripModuleToEof(upLf, upLines, upHeader, moduleName) {
  const modRe = new RegExp(`^\\s*(?:pub(?:\\([^)]*\\))?\\s+)?mod\\s+${escapeRegExp(moduleName)}\\b`);
  const matches = [];
  for (let i = upHeader.length; i < upLines.length; i++) {
    if (modRe.test(upLines[i])) matches.push(i);
  }
  if (matches.length === 0) {
    throw new Error(
      `known-deviation marker not found: upstream has no line matching "mod ${moduleName}"; ` +
        `update SOURCES or the deviation handling before syncing`,
    );
  }
  if (matches.length > 1) {
    throw new Error(
      `known-deviation marker is ambiguous: found ${matches.length} lines matching "mod ${moduleName}" ` +
        `(lines ${matches.map((i) => i + 1).join(', ')}); refusing to guess which to strip`,
    );
  }
  const modIdx = matches[0];
  const cfgIdx = modIdx - 1;
  if (cfgIdx < upHeader.length || !/^\s*#\[cfg\(test\)\]\s*$/.test(upLines[cfgIdx])) {
    const prev = cfgIdx >= 0 ? JSON.stringify(upLines[cfgIdx]) : '(none)';
    throw new Error(
      `known-deviation marker "mod ${moduleName}" found at upstream line ${modIdx + 1}, but the ` +
        `preceding line is not #[cfg(test)] (got ${prev}); refusing to guess where to strip`,
    );
  }
  // Slice the normalized upstream text at the start of the #[cfg(test)] line.
  let offset = 0;
  for (let i = 0; i < cfgIdx; i++) offset += upLines[i].length + 1;
  return { text: upLf.slice(0, offset), strippedFrom: cfgIdx + 1 };
}

// Known deviation (mirror of the locale_tests strip above): the crate-level
// `#![deny(clippy::unwrap_used)]` in src-tauri/src/main.rs is re-allowed
// locally inside the vendored test modules that call `.unwrap()`. Upstream
// carries no such allow, so a verbatim sync would drop it and the vendored
// tests would trip the crate-level deny under `cargo clippy --all-targets --
// -D warnings`. Re-inject the allow as the first line of each configured test
// module. Mirrored in check-vendor-sync.mjs, which tolerates the same line.
const ALLOW_LINE = '#![allow(clippy::unwrap_used)]';
const ALLOW_REINJECT = {
  settings_registry: ['tests'],
  larp_settings_registry: ['renamed_tests'],
};

// Insert ALLOW_LINE as the first line of each named test module in bodyLf
// (LF-normalized text). Returns { text, inserted } where `inserted` lists
// { moduleName, already } per module (already = the allow was already there,
// so nothing was inserted — keeps the sync idempotent if upstream ever adds
// the allow itself).
function injectAllow(bodyLf, moduleNames) {
  const lines = bodyLf.split('\n');
  const inserted = [];
  for (const moduleName of moduleNames) {
    const modRe = new RegExp(`^\\s*(?:pub(?:\\([^)]*\\))?\\s+)?mod\\s+${escapeRegExp(moduleName)}\\b`);
    const matches = [];
    for (let i = 0; i < lines.length; i++) {
      if (modRe.test(lines[i])) matches.push(i);
    }
    if (matches.length === 0) {
      throw new Error(
        `known-deviation marker not found: no line matching "mod ${moduleName}" in the upstream body; ` +
          `update ALLOW_REINJECT before syncing`,
      );
    }
    if (matches.length > 1) {
      throw new Error(
        `known-deviation marker is ambiguous: found ${matches.length} lines matching "mod ${moduleName}" ` +
          `(lines ${matches.map((i) => i + 1).join(', ')}); refusing to guess where to insert the allow`,
      );
    }
    const modIdx = matches[0];
    if (!/\{\s*$/.test(lines[modIdx])) {
      throw new Error(
        `known-deviation marker "mod ${moduleName}" found at line ${modIdx + 1}, but its line does not ` +
          `open a block with "{" (got ${JSON.stringify(lines[modIdx])}); refusing to guess where to ` +
          `insert the allow`,
      );
    }
    const next = lines[modIdx + 1];
    if (next !== undefined && next.trim() === ALLOW_LINE) {
      inserted.push({ moduleName, already: true });
      continue;
    }
    lines.splice(modIdx + 1, 0, `    ${ALLOW_LINE}`);
    inserted.push({ moduleName, already: false });
  }
  return { text: lines.join('\n'), inserted };
}

async function reconstructOne(name, cfg, opts) {
  const localPath = path.resolve(repoRoot, cfg.local);
  const host = cfg.host || 'github';
  console.log(`\n=== ${name} ===`);
  console.log(`  upstream: ${cfg.repo} @ ${cfg.ref} — ${cfg.path}${host === 'github' ? '' : ` (host: ${host})`}`);
  console.log(`  local:    ${cfg.local}`);

  if (!fs.existsSync(localPath)) throw new Error(`local vendored file not found: ${cfg.local}`);
  const localText = fs.readFileSync(localPath, 'utf8');
  const eol = localText.includes('\r\n') ? '\r\n' : '\n';
  const localLf = toLf(localText);
  const localLines = localLf.split('\n');
  const localHeader = headerBlock(localLines);

  const { url, text: upRaw } = await fetchUpstream(cfg);
  console.log(`  fetched:  ${url}`);
  const upLf = toLf(upRaw);
  const upLines = upLf.split('\n');
  const upHeader = headerBlock(upLines);

  if (upHeader.length === 0) {
    throw new Error('upstream file has no leading //! header block; cannot locate the provenance note');
  }

  // The local leading //! block is [ViceBench provenance note] + [old upstream
  // header]. If the current upstream header is not its suffix verbatim, the
  // header changed (or the local note was edited) and the boundary is no
  // longer trustworthy: abort for manual review.
  if (!endsWithLines(localHeader, upHeader)) {
    throw new Error(
      `upstream header block (${upHeader.length} lines) is not present verbatim at the end of the local ` +
        `leading //! block (${localHeader.length} lines); the upstream header may have changed or the local ` +
        `provenance note needs manual review — refusing to rewrite`,
    );
  }
  const provenanceLines = localHeader.slice(0, localHeader.length - upHeader.length);

  let upBodyText = upLf;
  if (cfg.stripModule) {
    const { text, strippedFrom } = stripModuleToEof(upLf, upLines, upHeader, cfg.stripModule);
    upBodyText = text;
    console.log(
      `  deviation: stripped mod ${cfg.stripModule} from upstream line ${strippedFrom} to EOF ` +
        `(${upLines.length - strippedFrom + 1} lines; known deviation)`,
    );
  }

  const allowModules = ALLOW_REINJECT[name] ?? [];
  if (allowModules.length > 0) {
    const { text, inserted } = injectAllow(upBodyText, allowModules);
    upBodyText = text;
    for (const ins of inserted) {
      console.log(
        ins.already
          ? `  deviation: mod ${ins.moduleName} already carries ${ALLOW_LINE} — nothing to re-inject`
          : `  deviation: re-injected ${ALLOW_LINE} into mod ${ins.moduleName} (known deviation)`,
      );
    }
  }

  // Copy scrub (known deviation, commit 4fe4372): user-facing strings say
  // "'coming soon" instead of "the game". Re-apply it so the written copy
  // keeps the policy; comments are left alone (see applyCopyScrub).
  const scrubbed = applyCopyScrub(upBodyText);
  if (scrubbed !== upBodyText) {
    const before = upBodyText.split('\n');
    const after = scrubbed.split('\n');
    let scrubbedLines = 0;
    for (let i = 0; i < after.length; i++) if (before[i] !== after[i]) scrubbedLines++;
    upBodyText = scrubbed;
    console.log(
      `  deviation: re-applied the copy scrub ("the game" -> "'coming soon" in ` +
        `${scrubbedLines} user-facing line(s); known deviation)`,
    );
  }

  const prefix = provenanceLines.length > 0 ? provenanceLines.join('\n') + '\n' : '';
  const newLf = prefix + upBodyText;
  const newText = eol === '\r\n' ? newLf.replace(/\n/g, '\r\n') : newLf;
  const newLines = newLf.split('\n');
  const changed = newText !== localText;

  if (!changed) {
    console.log(`  lines:    ${localLines.length} local lines — already in sync`);
    console.log(`  result:   NO CHANGE`);
    return { name, cfg, localPath, newText, changed: false };
  }

  const ops = diffLines(localLines, newLines);
  const { hunks, added, removed } = buildHunks(ops, localLines, newLines, 3);
  console.log(
    `  lines:    ${localLines.length} local -> ${newLines.length} reconstructed ` +
      `(+${added} added, -${removed} removed in ${hunks.length} hunk(s))`,
  );
  const max = opts.maxHunks ?? 5;
  const shownHunks = max === 0 ? hunks : hunks.slice(0, max);
  for (const h of shownHunks) {
    console.log(`  @@ local line ${h.startLine + 1} @@`);
    for (const l of h.body) console.log(`  ${l}`);
  }
  if (shownHunks.length < hunks.length) {
    console.log(`  ... ${hunks.length - shownHunks.length} more hunk(s) not shown (use --max-hunks 0 for all)`);
  }
  console.log(`  result:   ${opts.apply ? 'CHANGED' : 'WOULD CHANGE'}`);

  return { name, cfg, localPath, newText, changed: true, added, removed };
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));

  let names = opts.only.length > 0 ? [...new Set(opts.only)] : Object.keys(SOURCES);
  for (const name of names) {
    if (!SOURCES[name]) fail(`unknown vendored file name "${name}" (known: ${Object.keys(SOURCES).join(', ')})`);
  }

  const results = [];
  let errored = false;
  for (const name of names) {
    try {
      results.push(await reconstructOne(name, SOURCES[name], opts));
    } catch (e) {
      console.error(`error: ${name}: ${e.message}`);
      errored = true;
    }
  }

  if (errored) {
    console.error('\nAborted: one or more registries could not be reconstructed; nothing was written (exit 2).');
    process.exit(2);
  }

  const outDir = opts.out ? path.resolve(opts.out) : null;
  if (opts.apply && outDir) fs.mkdirSync(outDir, { recursive: true });

  let changedCount = 0;
  for (const r of results) {
    if (r.changed) changedCount++;
    if (!opts.apply) continue;
    if (outDir) {
      const dest = path.join(outDir, path.basename(r.cfg.local));
      fs.writeFileSync(dest, r.newText, 'utf8');
      console.log(`${r.changed ? 'wrote' : 'wrote (unchanged)'} ${dest}`);
    } else if (r.changed) {
      fs.writeFileSync(r.localPath, r.newText, 'utf8');
      console.log(`wrote ${r.cfg.local}`);
    }
  }

  console.log('\nSummary:');
  for (const r of results) {
    if (!r.changed) console.log(`  ${r.name}: no change`);
    else console.log(`  ${r.name}: ${opts.apply ? 'updated' : 'would change'} (+${r.added} added, -${r.removed} removed)`);
  }
  if (!opts.apply) {
    console.log(
      `\nDry-run: ${changedCount} of ${results.length} registry file(s) would change; nothing was written. ` +
        `Pass --apply to write them${outDir ? '' : ' in place'}.`,
    );
  } else if (outDir) {
    console.log(`\nWrote ${results.length} reconstructed file(s) to ${outDir} (not in place).`);
  } else if (changedCount === 0) {
    console.log('\nAll targeted registries are already in sync; nothing written.');
  } else {
    console.log(`\nUpdated ${changedCount} registry file(s) in place.`);
  }
  process.exit(0);
}

main();
