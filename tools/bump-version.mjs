// bump-version.mjs — set the app version in every spot CI enforces to stay in sync.
//
// Usage:
//   node tools/bump-version.mjs X.Y.Z        e.g. node tools/bump-version.mjs 0.5.0
//                                            or with -prerelease/+build: 1.0.0-rc1
//
// Updates six spots across five files (CHANGELOG.md is deliberately NOT
// touched — the release date heading is a separate manual decision):
//   src-tauri/Cargo.toml         version = "X.Y.Z"     under [package]
//   src-tauri/Cargo.lock         version = "X.Y.Z"     in the [[package]] name = "vicebench" block
//   frontend/package.json        "version": "X.Y.Z"    root field
//   frontend/package-lock.json   "version": "X.Y.Z"    top level AND packages[""]
//   src-tauri/tauri.conf.json    "version": "X.Y.Z"    root field
//
// Edits are surgical single-line replacements: only the quoted version value
// on the matched line is rewritten (the line's indentation, trailing comma,
// and terminator are preserved), so each file's CRLF endings and formatting
// are untouched. Spots already at the target version are left alone
// (idempotent). Every file's original contents are captured BEFORE the first
// write, so if any write fails partway through, the files already rewritten
// are restored and the run exits non-zero — a failed bump never leaves the
// repo half-updated. After writing, all six spots are re-read and verified.
//
// Exit codes:
//   0  every spot is at the target version
//   1  a spot failed to update, or the final verification failed
//   2  bad usage (missing/invalid version argument), or a spot moved
//      between read and write
// Any failure during the write phase restores the files it already rewrote.

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, '..');

// X.Y.Z, optionally with a -prerelease and/or +build suffix (semver): e.g.
// 0.5.0, 1.0.0-rc1, 1.0.0-rc.1, 1.0.0+build.5.
const VERSION_RE = /^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$/;

// Replace only the quoted version value on a line, keeping the rest of the
// line (indentation, trailing comma) exactly as it was. The caller passes the
// line body without its terminator and re-attaches the terminator afterwards,
// so CRLF endings survive untouched.
const renderToml = (line, v) => line.replace(/(^\s*version\s*=\s*)"[^"]*"/, `$1"${v}"`);
const renderJson = (line, v) => line.replace(/(^\s*"version"\s*:\s*)"[^"]*"(,?)$/, `$1"${v}"$2`);

// ---------------------------------------------------------------------------
// The six spots. Each entry locates its version line and rewrites just that
// line. `find` returns { index, current } or throws when the spot cannot be
// located; `render(body, version)` returns the new line body (terminator
// excluded — the caller re-attaches it).
// ---------------------------------------------------------------------------
const SPOTS = [
  {
    file: 'src-tauri/Cargo.toml',
    label: 'Cargo.toml [package]',
    find(lines) {
      // First `version = "..."` line under the [package] section header.
      let inPackage = false;
      for (let i = 0; i < lines.length; i++) {
        const line = lines[i].replace(/\r$/, '');
        if (/^\s*\[/.test(line)) {
          inPackage = line.trim() === '[package]';
          continue;
        }
        if (inPackage) {
          const m = line.match(/^\s*version = "([^"]*)"/);
          if (m) return { index: i, current: m[1] };
        }
      }
      throw new Error('no version = "..." line found under [package]');
    },
    render: renderToml,
  },
  {
    file: 'src-tauri/Cargo.lock',
    label: 'Cargo.lock (vicebench package)',
    find(lines) {
      // The `version = "..."` line inside the [[package]] block whose
      // name = "vicebench" (its version line follows the name line).
      for (let i = 0; i < lines.length; i++) {
        if (lines[i].replace(/\r$/, '') !== 'name = "vicebench"') continue;
        for (let j = i + 1; j < lines.length; j++) {
          const line = lines[j].replace(/\r$/, '');
          if (/^\[\[package\]\]/.test(line)) break;
          const m = line.match(/^\s*version = "([^"]*)"/);
          if (m) return { index: j, current: m[1] };
        }
        throw new Error('no version = "..." line found in the vicebench [[package]] block');
      }
      throw new Error('no [[package]] block with name = "vicebench" found');
    },
    render: renderToml,
  },
  {
    file: 'frontend/package.json',
    label: 'package.json (root)',
    find: (lines) => findJsonKey(lines, ['version']),
    render: renderJson,
  },
  {
    file: 'frontend/package-lock.json',
    label: 'package-lock.json (top level)',
    find: (lines) => findJsonKey(lines, ['version']),
    render: renderJson,
  },
  {
    file: 'frontend/package-lock.json',
    label: 'package-lock.json (packages[""])',
    find: (lines) => findJsonKey(lines, ['packages', '', 'version']),
    render: renderJson,
  },
  {
    file: 'src-tauri/tauri.conf.json',
    label: 'tauri.conf.json (root)',
    find: (lines) => findJsonKey(lines, ['version']),
    render: renderJson,
  },
];

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

// Locate the line index of the JSON key at `keyPath`, where keyPath is the
// chain of keys from the root object to the target key — e.g. ['version']
// for a root field, ['packages', '', 'version'] for the root package entry
// in package-lock.json. Tracks bracket depth and the enclosing object keys;
// npm/tauri JSON files always put an object's `{` on the same line as its
// key, which this relies on. String contents are masked before counting
// brackets so braces inside strings cannot skew the depth.
function findJsonKey(lines, keyPath) {
  const stack = []; // one entry per open { or [; object entries carry their key
  const parent = keyPath.slice(0, -1); // enclosing-object key chain of the target
  const key = keyPath[keyPath.length - 1];
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i].replace(/\r$/, '');
    const keyMatch = line.match(/^\s*"((?:[^"\\]|\\.)*)"\s*:/);
    if (keyMatch && keyMatch[1] === key) {
      const objectPath = stack.filter((k) => k !== undefined);
      if (
        objectPath.length === parent.length &&
        objectPath.every((k, p) => k === parent[p])
      ) {
        const m = line.match(/^\s*"version"\s*:\s*"([^"]*)"/);
        if (!m) throw new Error(`key ${JSON.stringify(keyPath)} is not a string value`);
        return { index: i, current: m[1] };
      }
    }
    const masked = line.replace(/"(?:[^"\\]|\\.)*"/g, '""');
    for (const ch of masked) {
      if (ch === '{') stack.push(keyMatch ? keyMatch[1] : undefined);
      else if (ch === '[') stack.push(undefined);
      else if (ch === '}' || ch === ']') stack.pop();
    }
  }
  throw new Error(`JSON key at ${JSON.stringify(keyPath)} not found`);
}

// Read a spot's current version from disk (used for the report and the
// final verification re-read).
function readSpot(spot) {
  const text = fs.readFileSync(path.resolve(repoRoot, spot.file), 'utf8');
  const { index, current } = spot.find(text.split('\n'));
  return { index, current };
}

function fail(msg) {
  console.error(`error: ${msg}`);
  process.exit(2);
}

// A failure raised inside the write phase, carrying the exit code it should
// end with (2 = spot moved, 1 = render produced no change). The write-phase
// catch rolls the updated files back before honoring it; anything unexpected
// that escapes the phase exits 1 after rollback.
class SpotError extends Error {
  constructor(message, exitCode) {
    super(message);
    this.exitCode = exitCode;
  }
}

// ---------------------------------------------------------------------------
// Main
// ---------------------------------------------------------------------------

function main() {
  const argv = process.argv.slice(2);
  if (argv.length !== 1) {
    fail(`usage: node tools/bump-version.mjs X.Y.Z (got ${argv.length} argument(s))`);
  }
  const target = argv[0];
  if (!VERSION_RE.test(target)) {
    fail(
      `"${target}" is not a valid version — expected X.Y.Z, optionally with ` +
        `-prerelease or +build (e.g. 0.5.0, 1.0.0-rc1, 1.0.0+build.5)`,
    );
  }

  // 1. Read all six spots up front; a missing spot aborts before any write.
  const spots = [];
  for (const spot of SPOTS) {
    try {
      const { index, current } = readSpot(spot);
      spots.push({ ...spot, index, current });
    } catch (e) {
      fail(`${spot.file} (${spot.label}): ${e.message}`);
    }
  }

  // 1b. Capture the original contents of every file we might write, BEFORE
  // any write, so a mid-write failure can restore them all (rollback).
  const originals = new Map(); // absolute file path -> pre-run contents
  for (const spot of SPOTS) {
    const file = path.resolve(repoRoot, spot.file);
    if (originals.has(file)) continue; // two spots share package-lock.json
    try {
      originals.set(file, fs.readFileSync(file, 'utf8'));
    } catch (e) {
      fail(`${spot.file}: cannot capture original contents for rollback: ${e.message}`);
    }
  }

  // 2. Report each spot, then write only the ones that differ. Any failure
  // in this phase restores the files already rewritten before exiting, so a
  // failed bump never leaves the repo half-updated.
  const allAlready = spots.every((s) => s.current === target);
  console.log(`bump-version: target ${target} — ${allAlready ? 'all spots already at target' : 'updating spots that differ'}`);
  let changed = 0;
  const written = new Set(); // files rewritten so far — the rollback targets
  for (const spot of spots) {
    if (spot.current === target) {
      console.log(`  ${spot.file} (${spot.label}): already ${target} — no change`);
      continue;
    }
    const file = path.resolve(repoRoot, spot.file);
    try {
      const text = fs.readFileSync(file, 'utf8');
      const lines = text.split('\n');
      // Re-locate: the spot must still be where the up-front read found it.
      const found = spot.find(lines);
      if (found.index !== spot.index) {
        throw new SpotError(`${spot.file} (${spot.label}): spot moved between read and write`, 2);
      }
      // Split the line into body + terminator once, render the body, then put
      // the terminator back — render never sees (or duplicates) the \r.
      const oldLine = lines[found.index];
      const eol = oldLine.endsWith('\r') ? '\r' : '';
      const body = oldLine.slice(0, oldLine.length - eol.length);
      const newBody = spot.render(body, target);
      if (newBody === body) {
        throw new SpotError(
          `${spot.file} (${spot.label}): render produced no change on line ${found.index + 1}`,
          1,
        );
      }
      lines[found.index] = newBody + eol;
      fs.writeFileSync(file, lines.join('\n'));
      written.add(file);
      changed++;
      console.log(`  ${spot.file} (${spot.label}): ${spot.current} -> ${target}`);
    } catch (e) {
      console.error(`error: ${e.message}`);
      if (written.size > 0) {
        for (const f of written) {
          try {
            fs.writeFileSync(f, originals.get(f));
          } catch (re) {
            console.error(`error: rollback failed for ${path.relative(repoRoot, f)}: ${re.message}`);
          }
        }
        console.error(`rolled back ${written.size} file(s) to their pre-run contents.`);
      }
      process.exit(e instanceof SpotError ? e.exitCode : 1);
    }
  }

  // 3. Re-read every spot from disk and verify all six equal the target.
  console.log('verification:');
  let verified = 0;
  for (const spot of SPOTS) {
    try {
      const { current } = readSpot(spot);
      if (current === target) {
        verified++;
        console.log(`  ${spot.file} (${spot.label}): ${current} — OK`);
      } else {
        console.log(`  ${spot.file} (${spot.label}): ${current} — MISMATCH (expected ${target})`);
      }
    } catch (e) {
      console.log(`  ${spot.file} (${spot.label}): unreadable — ${e.message}`);
    }
  }

  console.log('');
  if (verified !== SPOTS.length) {
    console.log(`FAILED: only ${verified}/${SPOTS.length} spots are at ${target} (exit 1).`);
    process.exit(1);
  }
  console.log(`All ${SPOTS.length} spots in sync at ${target} (${changed} spot(s) updated, ${SPOTS.length - changed} already correct).`);
  console.log('NOTE: CHANGELOG.md was not touched — add the release date heading manually.');
  process.exit(0);
}

main();