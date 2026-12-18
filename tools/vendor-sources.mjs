// Shared config map and helpers for the vendored settings registries.
// Imported by both check-vendor-sync.mjs (drift check) and sync-vendor.mjs
// (rewrites the vendored copies from upstream).

// ---------------------------------------------------------------------------
// Config map: where each vendored file came from.
//
// These repo slugs are BEST-EFFORT identification, NOT pinned provenance —
// ViceBench records no upstream commit anywhere. Verify the slug, and pass
// --ref (or edit the ref here) to choose the commit/branch to compare
// against. Everything here can be overridden from the CLI of check-vendor-sync.
// ---------------------------------------------------------------------------
export const SOURCES = {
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
    // Machine-readable form of the knownDeviation above: sync-vendor.mjs
    // removes from the `#[cfg(test)]` line immediately preceding
    // `mod locale_tests` through EOF.
    stripModule: 'locale_tests',
  },
  larp_more_better_settings_registry: {
    repo: 'larp-more-better/larp-more-better',
    path: 'crates/larp-game/src/settings.rs',
    ref: 'main',
    local: 'src-tauri/src/vendor/larp_more_better_settings_registry.rs',
  },
};

// Split into lines with line endings normalized to LF (vendored copies are
// CRLF on Windows; GitHub raw serves LF — that must not count as drift).
export function lines(text) {
  return text.replace(/\r\n/g, '\n').split('\n');
}

// The leading run of `//!` comment lines (the file's header block).
export function headerBlock(ls) {
  let n = 0;
  while (n < ls.length && ls[n].startsWith('//!')) n++;
  return ls.slice(0, n);
}

// Escape a string for safe interpolation into a RegExp.
export function escapeRegExp(s) {
  return s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

// ---------------------------------------------------------------------------
// Known deviation: a module that runs to EOF is dropped from the vendored copy
// (larp_settings_registry drops the upstream `locale_tests` module — see the
// file header). sync-vendor.mjs strips that span from the upstream body when it
// reconstructs the file; check-vendor-sync.mjs must strip the SAME span from the
// upstream body before diffing, or the intentionally-dropped module reads as
// drift. Both tools locate the strip point with this shared helper so they can
// never disagree about where the deviation starts (that disagreement is exactly
// the bug this helper exists to prevent).
//
// Returns the 0-based index of the `#[cfg(test)]` line immediately preceding
// `mod <moduleName>`, searching only the body (from `headerLen` onward). Throws
// when the marker is missing, ambiguous, or not preceded by `#[cfg(test)]` —
// the same strictness sync-vendor.mjs applies, so a restructured upstream fails
// loudly in both tools instead of silently mis-stripping.
// ---------------------------------------------------------------------------
export function findModuleStripStart(lines, headerLen, moduleName) {
  const modRe = new RegExp(`^\\s*(?:pub(?:\\([^)]*\\))?\\s+)?mod\\s+${escapeRegExp(moduleName)}\\b`);
  const matches = [];
  for (let i = headerLen; i < lines.length; i++) {
    if (modRe.test(lines[i])) matches.push(i);
  }
  if (matches.length === 0) {
    throw new Error(
      `known-deviation marker not found: no line matching "mod ${moduleName}"; ` +
        `update SOURCES or the deviation handling`,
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
  if (cfgIdx < headerLen || !/^\s*#\[cfg\(test\)\]\s*$/.test(lines[cfgIdx])) {
    const prev = cfgIdx >= 0 ? JSON.stringify(lines[cfgIdx]) : '(none)';
    throw new Error(
      `known-deviation marker "mod ${moduleName}" found at line ${modIdx + 1}, but the ` +
        `preceding line is not #[cfg(test)] (got ${prev}); refusing to guess where to strip`,
    );
  }
  return cfgIdx;
}

// Byte offset in the LF-normalized upstream text where the line at 0-based
// index `idx` begins: each preceding line contributes its length plus one
// newline. Shared so sync-vendor.mjs and check-vendor-sync.mjs slice the SAME
// byte span when they strip a known-deviation module, and can never disagree
// about where the stripped span ends (a line-array slice re-joined with '\n'
// drops the terminating newline of the last kept line; slicing the text does
// not — that mismatch read as a spurious one-line drift).
export function textOffsetAt(lines, idx) {
  let offset = 0;
  for (let i = 0; i < idx; i++) offset += lines[i].length + 1;
  return offset;
}

// ---------------------------------------------------------------------------
// Copy scrub (known deviation, commit 4fe4372): user-facing strings say
// "'coming soon" instead of "the game". The scrub touches only non-comment
// lines — the `about:` literals and the default-text `Some(...)` arms —
// because comments ("reaches the game", "the menu over the game", "the game
// timer's least step") are not user-facing and 4fe4372 deliberately left
// them alone. Possessive "the game's"/"The game's" -> "'coming soon's";
// non-possessive "the game X"/"The game X" -> "'coming soon' X. Applied to
// the upstream body by sync-vendor.mjs (so the written copy keeps the
// policy) and to the upstream body by check-vendor-sync.mjs (so the scrub
// never counts as drift).
// ---------------------------------------------------------------------------
export function applyCopyScrub(text) {
  return text
    .split('\n')
    .map((line) => (/^\s*\/\//.test(line) ? line : scrubLine(line)))
    .join('\n');
}

function scrubLine(line) {
  return line
    .replace(/The game'/g, "'coming soon'")
    .replace(/the game'/g, "'coming soon'")
    .replace(/The game\b/g, "'coming soon'")
    .replace(/the game\b/g, "'coming soon'");
}

// Longest-common-subsequence diff of two line arrays. Returns an op list:
// {t:'='|'-'|'+', ai?, bi?} where '-' = only in local (removed),
// '+' = only in upstream (added).
export function diffLines(a, b) {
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

export function shown(line) {
  return line.length > TRUNCATE_AT ? line.slice(0, TRUNCATE_AT) + ' …[truncated]' : line;
}

// Group the op list into unified-style hunks with `context` lines around each
// change. Returns { hunks, added, removed }.
export function buildHunks(ops, localLines, upLines, context) {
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
export function rawUrl(cfg) {
  if (cfg.url) return cfg.url;
  const host = cfg.host || 'github';
  if (host === 'github') {
    return `https://raw.githubusercontent.com/${cfg.repo}/${cfg.ref}/${cfg.path}`;
  }
  return `https://${host}/${cfg.repo}/raw/branch/${cfg.ref}/${cfg.path}`;
}

// Fetch limits: a hung host must not wedge the check forever, and a runaway
// response must not eat memory. Both fail loudly — callers (check-vendor-sync,
// sync-vendor) report fetch errors as exit 2.
const FETCH_TIMEOUT_MS = 60_000;
const MAX_RESPONSE_BYTES = 10 * 1024 * 1024; // 10 MiB — settings registries are far smaller

export async function fetchUpstream(cfg) {
  const url = rawUrl(cfg);
  let res;
  try {
    res = await fetch(url, {
      headers: { 'User-Agent': 'vicebench-check-vendor-sync' },
      signal: AbortSignal.timeout(FETCH_TIMEOUT_MS),
    });
  } catch (e) {
    // undici rejects with a DOMException named 'TimeoutError' when the signal
    // fires; keep that distinct from ordinary connection failures.
    if (e?.name === 'TimeoutError') {
      throw new Error(`fetch failed for ${url}: timed out after ${FETCH_TIMEOUT_MS / 1000}s`);
    }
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
  // Content-Length pre-check: reject an oversized response before reading a
  // single byte of the body.
  const declared = Number(res.headers.get('content-length'));
  if (Number.isFinite(declared) && declared > MAX_RESPONSE_BYTES) {
    throw new Error(
      `fetch failed for ${url}: Content-Length ${declared} exceeds the ${MAX_RESPONSE_BYTES}-byte cap`,
    );
  }
  // Byte-capped streaming read: even when Content-Length is absent or lying,
  // stop as soon as the cap is crossed instead of buffering an unbounded body.
  const reader = res.body?.getReader();
  if (!reader) {
    const text = await res.text();
    if (Buffer.byteLength(text) > MAX_RESPONSE_BYTES) {
      throw new Error(`fetch failed for ${url}: response exceeds the ${MAX_RESPONSE_BYTES}-byte cap`);
    }
    return { url, text };
  }
  const chunks = [];
  let total = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    total += value.byteLength;
    if (total > MAX_RESPONSE_BYTES) {
      await reader.cancel().catch(() => {});
      throw new Error(`fetch failed for ${url}: response exceeds the ${MAX_RESPONSE_BYTES}-byte cap`);
    }
    chunks.push(value);
  }
  return { url, text: Buffer.concat(chunks).toString('utf8') };
}
