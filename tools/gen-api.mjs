// gen-api.mjs — regenerate the frontend's Tauri invoke wrappers + wire types
// from the Rust command surface, so the two can't drift apart.
//
// Dependency-free like the rest of tools/: plain Node, check/apply split,
// exit codes 0 (ok) / 1 (drift, --check only) / 2 (error).
//
// What it does:
//   1. Scrapes every `#[tauri::command]` in src-tauri/src/commands/*.rs
//      (name, async, params with Rust types, return type).
//   2. Cross-checks the scrape against main.rs's `generate_handler!` list
//      and the demo IPC's handled case labels — both directions are hard
//      failures (a real command with no demo case is drift too), and asserts
//      the command count.
//   3. Walks the type closure of every signature (AppState and everything
//      it references) across src-tauri/src, emitting a TypeScript interface
//      per struct, a string union per unit enum, and one invoke wrapper per
//      command.
//   4. Writes frontend/src/lib/api.generated.ts (CRLF). `--check` diffs the
//      regenerated output against the committed file instead of writing.
//
// Four types are deliberately NOT generated — they're hand-written in
// frontend/src/lib/types.ts (EXTERNAL_TYPES below); the generated file
// imports and re-exports them. A few fields/params are deliberately narrowed
// (FIELD_OVERRIDES / PARAM_OVERRIDES below) where Rust types them as
// `&'static str`/`String` but the frontend compares against literals.
//
// 64-bit conventions are left exactly as the backend renders them: values
// that exceed JS safe integers stay decimal strings (resolve_vehicle_name);
// u32s are plain numbers. Don't "fix" either side here.

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, '..');

// Known scope limit: commands are ONLY scraped from src-tauri/src/commands/*.rs.
// A `#[tauri::command]` defined anywhere else under src-tauri/src (e.g. in
// main.rs or a lib module) is invisible to this generator — it would slip past
// both the scrape and the generate_handler! cross-check. Keep commands in
// commands/*.rs.
const COMMANDS_DIR = 'src-tauri/src/commands';
const SRC_DIR = 'src-tauri/src';
const MAIN_RS = 'src-tauri/src/main.rs';
const DEMO_IPC = 'frontend/src/demo/ipc.ts';
const OUT_REL = 'frontend/src/lib/api.generated.ts';

// The command surface this generator was written against. A change here is
// a deliberate surface change: update the number in the same commit, or the
// guard below fails loudly.
const EXPECTED_COMMAND_COUNT = 119;
// Types that cross the boundary but are hand-written in
// frontend/src/lib/types.ts instead of generated. The generated file imports
// them from './types' and re-exports them (call sites keep importing from
// the lib/api barrel).
const EXTERNAL_TYPES = new Set(['FrameSourceKind', 'MessageKind', 'Runner', 'SceneState']);

// Rust-side renames that haven't reached their frontend counterpart yet: the
// Rust type on the left now carries the wire shape that used to belong to
// the external type on the right, so it resolves to that external type's
// name rather than failing as unknown. Port-agnostic Phase 1b split the
// closed `Runner` enum (vendored/runner.rs) into a `LayerId` newtype on the
// Rust side (Steps 2+3) ahead of the frontend's own widening (Step 4, its
// own PR) — remove this entry once Step 4 lands and add the frontend's new
// name to EXTERNAL_TYPES directly.
const RENAMED_EXTERNAL_TYPES = { LayerId: 'Runner' };

// Field-level narrowing: the frontend compares against these literals
// (GameSettings.tsx), so the generated union must stay narrow — whether Rust
// types the field as `&'static str` or `String`. Keyed "Type.field".
const FIELD_OVERRIDES = {
  'SettingRow.page': "'picture' | 'untested'",
  'RegistrySettingRow.page': "'picture' | 'untested'",
  'WhenRow.kind': "'now' | 'reset' | 'start'",
};

// Param-level narrowing: the backend only accepts these two plugin ids.
// Keyed "command.param".
const PARAM_OVERRIDES = {
  'install_companion_plugin.plugin': "'natives' | 'control'",
};

const HELP = `gen-api.mjs — regenerate frontend/src/lib/api.generated.ts from the Rust command surface

Scrapes every #[tauri::command] in src-tauri/src/commands/*.rs plus the wire
structs/enums they reference, and emits the frontend's invoke wrappers and
wire types. Cross-checks the scrape against main.rs's generate_handler! list
and the demo IPC's handled case labels — both directions are hard failures,
so a new command can't ship with the demo silently unable to handle it — and
asserts the command count (${EXPECTED_COMMAND_COUNT}), so a
renamed/added/removed command or a drifted committed file fails the run
instead of silently shipping.

Usage:
  node tools/gen-api.mjs [options]

Options:
  --check      Don't write; diff the regenerated output against the committed
               file and exit 1 on drift (CI gate)
  --manifest   Print the scraped command manifest as JSON instead of writing
  --help       Show this help

The output file is GENERATED — edit the Rust side (or the override maps at
the top of this script), then re-run. The hand-written Telemetry payload and
the four external types (SceneState/Runner/FrameSourceKind/MessageKind) stay
in the frontend's lib/api.ts and lib/types.ts; this script never touches them.

Serde renames are a hard error: the generator renders wire names verbatim, so
a #[serde(rename / rename_all / skip_serializing_if / ...)] attribute on any
generated struct, field, or enum fails the run (exit 2) instead of silently
emitting TypeScript that doesn't match the wire. #[serde(default)] is fine —
it never changes names. Commands are only scraped from
src-tauri/src/commands/*.rs (a known scope limit).

Exit codes:
  0  output written (or --check: committed file is up to date)
  1  drift found (--check only)
  2  error (bad arguments, scrape/guard failure, unhandled serde attribute, missing files)
`;

function fail(msg) {
  console.error(`error: ${msg}`);
  process.exit(2);
}

function parseArgs(argv) {
  const opts = { check: false, manifest: false };
  for (const a of argv) {
    if (a === '--help' || a === '-h') {
      console.log(HELP);
      process.exit(0);
    } else if (a === '--check') {
      opts.check = true;
    } else if (a === '--manifest') {
      opts.manifest = true;
    } else {
      fail(`unknown option ${a} (see --help)`);
    }
  }
  return opts;
}

// Split into lines with line endings normalized to LF (the generated file is
// CRLF on Windows; comparisons must not count line endings as drift).
function lines(text) {
  return text.replace(/\r\n/g, '\n').split('\n');
}

function readRepo(rel) {
  const p = path.resolve(repoRoot, rel);
  if (!fs.existsSync(p)) fail(`missing file: ${rel}`);
  return fs.readFileSync(p, 'utf8');
}

// ---------------------------------------------------------------------------
// Command scraping
// ---------------------------------------------------------------------------

// snake_case → camelCase (method names and wire arg keys).
function camel(s) {
  return s
    .split('_')
    .map((part, i) => (i === 0 ? part : part[0].toUpperCase() + part.slice(1)))
    .join('');
}

// Scan forward from an opening bracket to its matching close, tracking
// (), <> and [] depth together (param types nest all three: State<'_, X>,
// Vec<Option<Y>>, &'static [&'static str]). Returns the index just past the
// matching close.
function scanBalanced(text, openIdx) {
  let depth = 0;
  for (let i = openIdx; i < text.length; i++) {
    const c = text[i];
    if (c === '(' || c === '<' || c === '[') depth++;
    else if (c === ')' || c === '>' || c === ']') {
      depth--;
      if (depth === 0) return i + 1;
    }
  }
  fail('unbalanced signature');
}

// Split on top-level commas (depth 0 for (), <>, []), so generic types with
// inner commas (BTreeMap<String, String>) stay one piece.
function splitTopLevel(s) {
  const out = [];
  let depth = 0;
  let cur = '';
  for (const c of s) {
    if (c === '(' || c === '<' || c === '[') depth++;
    else if (c === ')' || c === '>' || c === ']') depth--;
    if (c === ',' && depth === 0) {
      out.push(cur);
      cur = '';
    } else {
      cur += c;
    }
  }
  if (cur.trim()) out.push(cur);
  return out.map((p) => p.trim()).filter(Boolean);
}

// Parse one `#[tauri::command]` signature starting at the attribute.
function parseCommand(text, attrIdx, file) {
  const head = /pub\s+(async\s+)?fn\s+(\w+)\s*\(/.exec(text.slice(attrIdx));
  if (!head || head.index > 200) {
    fail(`${file}: no fn signature right after #[tauri::command]`);
  }
  const isAsync = Boolean(head[1]);
  const name = head[2];
  const openIdx = attrIdx + head.index + head[0].length - 1; // the '('
  const paramsEnd = scanBalanced(text, openIdx);

  // `) -> Result<T, String> {` — T may itself be generic (Option<String>,
  // Vec<AdapterRow>) or fully qualified (crate::plugin_install::X).
  const arrow = /^\s*->\s*Result\s*</.exec(text.slice(paramsEnd));
  if (!arrow) fail(`${file}: ${name} doesn't return Result<T, String>`);
  const retOpen = paramsEnd + arrow.index + arrow[0].length - 1; // the '<'
  const retEnd = scanBalanced(text, retOpen);
  if (!/^\s*\{/.test(text.slice(retEnd))) {
    fail(`${file}: unexpected text after ${name}'s return type`);
  }
  // Result<T, String>: strip the trailing error type (greedy, so a T that
  // itself ends in `, String` — Option<String> — still parses right).
  const full = text.slice(retOpen + 1, retEnd - 1).trim();
  const retMatch = /^(.*),\s*String$/.exec(full);
  if (!retMatch) {
    fail(`${file}: ${name} returns Result<..., String>, got "${full}"`);
  }
  const returnRust = retMatch[1].trim();

  const params = splitTopLevel(text.slice(openIdx + 1, paramsEnd - 1)).map((p) => {
    const m = /^(\w+)\s*:\s*([\s\S]+)$/.exec(p);
    if (!m) fail(`${file}: unparsable param "${p}" in ${name}`);
    const rustType = m[2].trim();
    // Tauri-injected params never appear on the JS side.
    const injected = /^State\s*</.test(rustType) || rustType === 'AppHandle';
    return { name: m[1], rustType, injected };
  });

  return { name, isAsync, file, params, returnRust };
}

function scrapeCommands() {
  const dir = path.resolve(repoRoot, COMMANDS_DIR);
  if (!fs.existsSync(dir)) fail(`missing directory: ${COMMANDS_DIR}`);
  const files = fs
    .readdirSync(dir)
    .filter((f) => f.endsWith('.rs') && !f.includes('tests'))
    .sort();
  const commands = [];
  for (const f of files) {
    const text = readRepo(`${COMMANDS_DIR}/${f}`);
    for (const m of text.matchAll(/#\[tauri::command(?:\(async\))?\]/g)) {
      commands.push(parseCommand(text, m.index, `${COMMANDS_DIR}/${f}`));
    }
  }
  return commands;
}

// main.rs's generate_handler! list — the authoritative registration.
function scrapeHandlerList() {
  const text = readRepo(MAIN_RS);
  const block = /generate_handler!\[([\s\S]*?)\]/.exec(text);
  if (!block) fail(`${MAIN_RS}: no generate_handler! block found`);
  return [...block[1].matchAll(/commands::(\w+)/g)].map((m) => m[1]);
}

// The demo IPC's handled command names (case labels). `plugin:event|*` labels
// are Tauri's own plugin-event surface, not app commands — ignored.
function scrapeDemoCases() {
  const text = readRepo(DEMO_IPC);
  const names = [];
  for (const m of text.matchAll(/case\s+'([^']+)'/g)) {
    if (!m[1].includes('|')) names.push(m[1]);
  }
  return names;
}

// ---------------------------------------------------------------------------
// Type index + closure
// ---------------------------------------------------------------------------

// Index every `pub struct`/`pub enum`/`pub type` definition under
// src-tauri/src (vendor/ and test modules excluded — they carry no wire
// types). Duplicate names are a hard error: the closure lookup would be
// ambiguous.
function buildTypeIndex() {
  const root = path.resolve(repoRoot, SRC_DIR);
  const index = new Map(); // name -> { kind, file, startLine }

  const walk = (dir) => {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const full = path.join(dir, entry.name);
      const rel = path.relative(repoRoot, full).replace(/\\/g, '/');
      if (entry.isDirectory()) {
        if (entry.name === 'vendor') continue;
        walk(full);
      } else if (entry.name.endsWith('.rs') && !entry.name.includes('tests')) {
        const ls = lines(readRepo(rel));
        ls.forEach((line, i) => {
          let m = /^pub\s+struct\s+(\w+)\s*\{/.exec(line);
          if (m) addType(index, m[1], 'struct', rel, i + 1);
          else if ((m = /^pub\s+enum\s+(\w+)\s*\{/.exec(line))) {
            addType(index, m[1], 'enum', rel, i + 1);
          } else if ((m = /^pub\s+type\s+(\w+)\s*=\s*([^;]+);/.exec(line))) {
            addType(index, m[1], 'alias', rel, i + 1);
            index.get(m[1]).rhs = m[2].trim();
          }
        });
      }
    }
  };
  walk(root);
  return index;
}

function addType(index, name, kind, file, line) {
  if (index.has(name)) {
    const prev = index.get(name);
    fail(`duplicate type "${name}" (${prev.file}:${prev.line} and ${file}:${line})`);
  }
  index.set(name, { kind, file, line });
}

// ---------------------------------------------------------------------------
// Serde attribute detection
// ---------------------------------------------------------------------------
//
// The generator renders struct field names and enum variant names verbatim
// (the one exception: enum `rename_all = "lowercase"`, applied in renderType).
// Any serde attribute that renames or reshapes the wire — `rename`,
// `rename_all`, `skip_serializing_if`, `serialize_with`, `flatten`, ... —
// would make the generated TypeScript silently disagree with what serde
// actually puts on the wire, and `--check` would still PASS because the
// generator would deterministically produce the same wrong names. So such
// attributes are detected here and the run fails loudly (exit 2) instead.
// `#[serde(default)]` is the one exception: it fills missing fields on
// deserialize but never changes names, so it stays ignored.

// Collect one complete attribute starting at ls[i]. Attributes can span
// multiple lines (#[serde(\n default,\n ...)]), so keep reading until the
// brackets balance. Returns { text, next }: text is the attribute with
// whitespace collapsed, next is the index of the line after it.
function readAttrBlock(ls, i, file) {
  let depth = 0;
  const parts = [];
  for (let j = i; j < ls.length; j++) {
    parts.push(ls[j].trim());
    for (const c of ls[j]) {
      if (c === '[') depth++;
      else if (c === ']') depth--;
    }
    if (depth === 0) {
      return { text: parts.join(' ').replace(/\s+/g, ' ').trim(), next: j + 1 };
    }
  }
  fail(`${file}:${i + 1}: unterminated attribute block`);
}

// Parse `#[serde(...)]` into a Map of key -> raw value (null for bare keys).
// Returns null when the attribute isn't serde (#[derive], #[cfg], ...).
function parseSerde(attrText) {
  const m = /^#\[serde\s*\(([\s\S]*)\)\]$/.exec(attrText);
  if (!m) return null;
  const keys = new Map();
  for (const part of splitTopLevel(m[1])) {
    const kv = /^(\w+)\s*(?:=\s*(.+))?$/.exec(part);
    if (!kv) fail(`unparsable serde entry in attribute: "${part}"`);
    keys.set(kv[1], kv[2] ?? null);
  }
  return keys;
}

// Fail loudly (exit 2) on any serde attribute the generator can't render.
// `scope` is 'struct' | 'field' | 'enum' | 'variant' and only affects the
// message (and the one allowed exception: enum-level rename_all = "lowercase").
function checkSerde(attrText, file, line, typeName, scope) {
  let keys;
  try {
    keys = parseSerde(attrText);
  } catch (e) {
    fail(`${file}:${line}: ${typeName} (${scope}) has an unparsable serde attribute: ${e.message}`);
    return;
  }
  if (!keys) return; // not a serde attribute — nothing to validate
  for (const [key, value] of keys) {
    if (key === 'default') continue; // never changes wire names
    // Reads a value more leniently. What's written, and its type, stay the same.
    if (key === 'deserialize_with') continue;
    const bare = value ? value.replace(/^"(.*)"$/, '$1') : null;
    // Enum rename_all = "lowercase" is the one rename the generator applies
    // (renderType lowercases the variants); anything else fails loudly.
    if (scope === 'enum' && key === 'rename_all' && bare === 'lowercase') continue;
    fail(
      `${file}:${line}: ${typeName} (${scope}) carries #[serde(${key}${value ? ` = ${value}` : ''})] — ` +
        `gen-api.mjs renders wire names verbatim and cannot apply this attribute. Remove it or ` +
        `extend the generator; silently ignoring it would emit TypeScript that doesn't match ` +
        `the serde wire format.`,
    );
  }
}

// Collect the attribute blocks directly ABOVE a definition line. Struct- and
// enum-level attributes sit before `pub struct`/`pub enum` (e.g.
// #[serde(default)] above AppConfig, #[serde(rename_all = ...)] above an
// enum), so a body-only scan would never see them. Walks upward from the
// definition, skipping doc comments and blank lines, and gathers whole
// attribute blocks — including ones spanning multiple lines. While walking
// upward, ']' means "a block closer seen below" (pending) and '[' closes one;
// a block ends when pending returns to 0. A line at pending 0 that isn't a
// block opener (#[...) and isn't a pure closer line ()] / )]) ends the region.
// Returns the blocks top-down.
function readPreAttrs(ls, start, file) {
  const blocks = [];
  const parts = [];
  let pending = 0; // unclosed ']' seen so far while walking upward
  for (let j = start - 1; j >= 0; j--) {
    const trimmed = ls[j].trim();
    if (pending === 0 && (trimmed === '' || trimmed.startsWith('///') || trimmed.startsWith('//!'))) {
      continue; // doc comment / blank line between blocks
    }
    if (pending === 0 && !trimmed.startsWith('#[') && !/^[\])]+$/.test(trimmed)) {
      break; // reached a non-attribute line above the region
    }
    parts.unshift(trimmed); // parts ends up top-down within the block
    for (const c of ls[j]) {
      if (c === ']') pending++;
      else if (c === '[') pending--;
    }
    if (pending < 0) fail(`${file}:${start + 1}: unbalanced attribute block above the definition`);
    if (pending === 0) {
      const text = parts.join(' ').replace(/\s+/g, ' ').trim();
      if (!text.startsWith('#[')) fail(`${file}:${start + 1}: attribute block above the definition does not start with #[`);
      blocks.push(text);
      parts.length = 0;
    }
  }
  if (pending > 0) fail(`${file}:${start + 1}: unterminated attribute block above the definition`);
  return blocks.reverse();
}

// Read a struct's fields or an enum's variants from its definition site.
// Strict: anything that isn't a doc comment, an attribute, or a plain
// `pub name: Type,` line is a hard error, so a shape change fails loudly
// instead of emitting garbage. Attributes are read as whole blocks (they can
// span lines) and serde ones are validated by checkSerde — a rename the
// generator can't apply fails the run instead of drifting silently.
function parseDef(index, name) {
  const def = index.get(name);
  const ls = lines(readRepo(def.file));
  // Find the definition line (1-based → 0-based), then the closing brace.
  let start = def.line - 1;
  if (def.kind === 'alias') return { kind: 'alias', rhs: def.rhs };

  // Struct-/enum-level attributes above the definition line: validate them
  // (and capture the enum's rename_all, the one rename renderType applies).
  const scope = def.kind === 'struct' ? 'struct' : 'enum';
  let renameAll = null;
  for (const attrText of readPreAttrs(ls, start, def.file)) {
    checkSerde(attrText, def.file, def.line, name, scope);
    if (def.kind === 'enum') {
      const ra = /rename_all\s*=\s*"(\w+)"/.exec(attrText);
      if (ra) renameAll = ra[1];
    }
  }

  // Find the closing brace. Doc-comment lines are skipped so a `{`/`}` inside
  // prose can't skew the count; attributes never carry braces.
  let depth = 0;
  let end = start;
  for (let i = start; i < ls.length; i++) {
    const trimmed = ls[i].trim();
    if (trimmed.startsWith('///') || trimmed.startsWith('//!')) continue;
    for (const c of ls[i]) {
      if (c === '{') depth++;
      else if (c === '}') depth--;
    }
    if (depth === 0 && i > start) {
      end = i;
      break;
    }
  }

  if (def.kind === 'struct') {
    const fields = [];
    for (let i = start + 1; i < end; ) {
      const line = ls[i].trim();
      if (!line || line.startsWith('///') || line.startsWith('//!')) {
        i++;
        continue;
      }
      if (line.startsWith('#[')) {
        let attr;
        try {
          attr = readAttrBlock(ls, i, def.file);
        } catch (e) {
          fail(e.message);
        }
        // Attributes inside a struct body attach to the field that follows
        // them (container attributes must sit outside the braces), so they are
        // always field-scoped — including one above the first field.
        checkSerde(attr.text, def.file, i + 1, name, 'field');
        i = attr.next;
        continue;
      }
      const m = /^pub\s+(\w+)\s*:\s*(.+?)\s*,\s*$/.exec(line);
      if (!m) fail(`${def.file}:${i + 1}: unparsable field in ${name}: "${line}"`);
      fields.push({ name: m[1], rustType: m[2] });
      i++;
    }
    return { kind: 'struct', fields };
  }

  // enum — unit variants only (every wire enum is one; a tuple/struct variant
  // would need a real shape, which this generator deliberately doesn't guess).
  // rename_all comes from the attributes above the definition (validated and
  // captured above); attributes inside the body sit on variants, where
  // rename_all is not valid Rust — checkSerde rejects anything there.
  const variants = [];
  for (let i = start + 1; i < end; ) {
    const line = ls[i].trim();
    if (!line || line.startsWith('///') || line.startsWith('//!')) {
      i++;
      continue;
    }
    if (line.startsWith('#[')) {
      let attr;
      try {
        attr = readAttrBlock(ls, i, def.file);
      } catch (e) {
        fail(e.message);
      }
      checkSerde(attr.text, def.file, i + 1, name, 'variant');
      i = attr.next;
      continue;
    }
    const m = /^(\w+)\s*,\s*$/.exec(line);
    if (!m) fail(`${def.file}:${i + 1}: unsupported enum variant in ${name}: "${line}"`);
    variants.push(m[1]);
    i++;
  }
  return { kind: 'enum', variants, renameAll };
}

const PRIMITIVES = {
  String: 'string',
  str: 'string',
  bool: 'boolean',
  f32: 'number',
  f64: 'number',
  u8: 'number',
  u16: 'number',
  u32: 'number',
  u64: 'number',
  i8: 'number',
  i16: 'number',
  i32: 'number',
  i64: 'number',
  usize: 'number',
  isize: 'number',
  PathBuf: 'string', // serde renders PathBuf as a string
  '()': 'void', // serde renders the unit type as null; invoke resolves to void
};

// Resolve one Rust type to TypeScript. Returns { ts, refs }: refs are the
// generated type names that must exist (including the resolved name itself
// when it's a generated struct/enum). Side effect: records external types.
function resolveType(raw, ctx) {
  let t = raw.trim();
  // Strip module prefixes: crate::plugin_install::CompanionPluginStatus →
  // CompanionPluginStatus; std::collections::BTreeMap<...> → BTreeMap<...>.
  t = t.replace(/^(?:crate|std|tauri|super|self)(?:::\w+)*::/, '');

  let mapMatch = /^(?:BTreeMap|HashMap)\s*<([\s\S]+)>$/.exec(t);
  if (mapMatch) {
    // Only a string-keyed map of strings, or of lists of them, renders.
    // Parsing (rather than assuming) both generic args means a future
    // BTreeMap<String, SomeOtherType> fails loudly here instead of silently
    // emitting the wrong TypeScript (the same failure mode the serde-rename
    // guards above exist to prevent for struct/enum attributes).
    const args = splitTopLevel(mapMatch[1]);
    if (args.length !== 2) {
      fail(`unsupported map type "${raw}": expected exactly two generic arguments (key, value), got ${args.length}`);
    }
    const [keyRaw, valueRaw] = args;
    const key = keyRaw.trim();
    if (key !== 'String' && key !== '&str' && key !== "&'static str") {
      fail(
        `unsupported map key type "${key}" in "${raw}" — gen-api.mjs only renders string-keyed ` +
          `maps as Record<string, ...>; extend resolveType before using a non-string key type`,
      );
    }
    const value = resolveType(valueRaw, ctx);
    if (value.ts !== 'string' && value.ts !== 'string[]') {
      fail(
        `unsupported map value type "${valueRaw.trim()}" in "${raw}" — gen-api.mjs only renders ` +
          `Record<string, string> and Record<string, string[]> for BTreeMap/HashMap; extend resolveType before using a ` +
          `non-string value type`,
      );
    }
    return { ts: `Record<string, ${value.ts}>`, refs: value.refs };
  }
  if (t === "&'static [&'static str]" || t === '&[&str]') return { ts: 'string[]', refs: [] };
  if (t === "&'static str" || t === '&str' || t === 'String') return { ts: 'string', refs: [] };
  if (PRIMITIVES[t]) return { ts: PRIMITIVES[t], refs: [] };

  let m = /^Option\s*<([\s\S]+)>$/.exec(t);
  if (m) {
    const inner = resolveType(m[1], ctx);
    return { ts: `${inner.ts} | null`, refs: inner.refs };
  }
  m = /^Vec\s*<([\s\S]+)>$/.exec(t);
  if (m) {
    const inner = resolveType(m[1], ctx);
    return { ts: `${inner.ts}[]`, refs: inner.refs };
  }
  // Arc<T>/Box<T>/Rc<T> are transparent on the wire (serde's "rc" feature
  // serializes Arc/Rc exactly like their inner T; Box always has been
  // transparent), so they resolve to whatever T resolves to — same as
  // Option<T>/Vec<T> above, just without wrapping the TS type.
  m = /^(?:Arc|Box|Rc)\s*<([\s\S]+)>$/.exec(t);
  if (m) return resolveType(m[1], ctx);

  if (ctx.aliases.has(t)) return resolveType(ctx.aliases.get(t), ctx);

  if (RENAMED_EXTERNAL_TYPES[t]) {
    const name = RENAMED_EXTERNAL_TYPES[t];
    ctx.externals.add(name);
    return { ts: name, refs: [] };
  }
  if (EXTERNAL_TYPES.has(t)) {
    ctx.externals.add(t);
    return { ts: t, refs: [] };
  }
  if (ctx.index.has(t)) return { ts: t, refs: [t] };
  fail(`unknown type "${raw}" (not a primitive, alias, external type, or indexed definition)`);
}

// Walk the closure of every signature: resolve each param/return type, then
// pull in everything the generated structs reference, transitively. Struct
// fields are resolved here (with their narrowing overrides applied) so the
// renderer never needs the index again; `ctx` is kept for the wrapper pass,
// which resolves param/return types the same way.
function buildClosure(commands) {
  const index = buildTypeIndex();
  const aliases = new Map();
  for (const [name, def] of index) {
    if (def.kind === 'alias') aliases.set(name, def.rhs);
  }
  const ctx = { index, aliases, externals: new Set() };
  const generated = new Map(); // name -> { kind, fields?[{name, ts}], variants?, renameAll? }

  const queue = [];
  for (const cmd of commands) {
    for (const p of cmd.params) {
      if (!p.injected) queue.push(p.rustType);
    }
    queue.push(cmd.returnRust);
  }

  while (queue.length > 0) {
    const raw = queue.shift();
    const { refs } = resolveType(raw, ctx);
    for (const ref of refs) {
      if (generated.has(ref)) continue;
      const def = parseDef(index, ref);
      if (def.kind === 'struct') {
        const fields = def.fields.map((f) => ({
          name: f.name,
          ts: FIELD_OVERRIDES[`${ref}.${f.name}`] ?? resolveType(f.rustType, ctx).ts,
        }));
        generated.set(ref, { kind: 'struct', fields });
        for (const f of def.fields) queue.push(f.rustType);
      } else {
        generated.set(ref, def);
      }
    }
  }

  return { generated, externals: ctx.externals, ctx };
}

// ---------------------------------------------------------------------------
// Drift guards
// ---------------------------------------------------------------------------

function runGuards(commands, handlerNames, demoNames) {
  const scraped = commands.map((c) => c.name);

  if (scraped.length !== EXPECTED_COMMAND_COUNT) {
    fail(`command count drift: scraped ${scraped.length}, expected ${EXPECTED_COMMAND_COUNT}`);
  }
  const dupes = scraped.filter((n, i) => scraped.indexOf(n) !== i);
  if (dupes.length > 0) fail(`duplicate command names: ${[...new Set(dupes)].join(', ')}`);

  const scrapedSet = new Set(scraped);
  const handlerSet = new Set(handlerNames);
  const missing = handlerNames.filter((n) => !scrapedSet.has(n));
  const extra = scraped.filter((n) => !handlerSet.has(n));
  if (missing.length > 0 || extra.length > 0) {
    const parts = [];
    if (missing.length > 0) parts.push(`in generate_handler! but not #[tauri::command]: ${missing.join(', ')}`);
    if (extra.length > 0) parts.push(`scraped but not in generate_handler!: ${extra.join(', ')}`);
    fail(`handler list drift — ${parts.join('; ')}`);
  }

  checkDemoCoverage(scraped, demoNames);
  return scrapedSet;
}

// Demo-parity guard, both directions a hard failure: the demo must not handle
// a command that doesn't exist, and every real command must have an explicit
// case in demo/ipc.ts. A command with no case used to be an info line only —
// demo mode would silently fall through to the `default:` case (which throws),
// so a new command could ship with the demo quietly unable to run it. Now the
// generator fails until the demo handles it: an inert/throwing case is fine
// (explicit beats implicit), but silence is not. Split out of runGuards so
// gen-api.test.mjs can exercise it without a full 71-command scrape.
function checkDemoCoverage(scraped, demoNames) {
  const scrapedSet = new Set(scraped);
  const demoSet = new Set(demoNames);
  const unknownDemo = demoNames.filter((n) => !scrapedSet.has(n));
  if (unknownDemo.length > 0) {
    fail(`demo IPC handles unknown commands: ${unknownDemo.join(', ')}`);
  }
  const unhandled = scraped.filter((n) => !demoSet.has(n));
  if (unhandled.length > 0) {
    fail(
      `demo IPC has no case for ${unhandled.length} command(s): ${unhandled.join(', ')} — ` +
        `add an explicit case to ${DEMO_IPC} (an inert/throwing one is fine); ` +
        `demo mode must not silently drift from the real app`,
    );
  }
}

// ---------------------------------------------------------------------------
// Output rendering
// ---------------------------------------------------------------------------

function renderType(name, def) {
  if (def.kind === 'enum') {
    const variants = def.variants.map((v) =>
      def.renameAll === 'lowercase' ? `'${v.toLowerCase()}'` : `'${v}'`,
    );
    return `export type ${name} = ${variants.join(' | ')};`;
  }
  const fieldLines = def.fields.map((f) => `  ${f.name}: ${f.ts};`);
  return `export interface ${name} {\n${fieldLines.join('\n')}\n}`;
}

function renderWrapper(cmd, ctx) {
  const args = cmd.params
    .filter((p) => !p.injected)
    .map((p) => ({
      js: camel(p.name),
      ts: PARAM_OVERRIDES[`${cmd.name}.${p.name}`] ?? resolveType(p.rustType, ctx).ts,
    }));
  const ret = resolveType(cmd.returnRust, ctx).ts;
  const method = camel(cmd.name);
  if (args.length === 0) {
    return `  ${method}: () => invoke<${ret}>('${cmd.name}'),`;
  }
  const sig = args.map((a) => `${a.js}: ${a.ts}`).join(', ');
  const payload = args.map((a) => a.js).join(', ');
  return `  ${method}: (${sig}) => invoke<${ret}>('${cmd.name}', { ${payload} }),`;
}

function render(commands, closure) {
  const { generated, externals, ctx } = closure;
  const extNames = [...externals].sort();

  const typeNames = [...generated.keys()].sort();
  const typeBlocks = typeNames.map((name) => renderType(name, generated.get(name)));

  const wrappers = commands.map((cmd) => renderWrapper(cmd, ctx));

  const header = `/**
 * GENERATED FILE — do not edit by hand.
 *
 * Regenerate from the repo root:  node tools/gen-api.mjs
 * CI gate:                        node tools/gen-api.mjs --check
 *
 * Scraped from the ${commands.length} #[tauri::command]s in
 * src-tauri/src/commands/*.rs and the wire structs they reference. Every
 * command returns Result<T, String>; invoke turns that into Promise<T>.
 * Field names match the Rust structs verbatim (serde doesn't rename them);
 * JS method and arg names are camelCase — Tauri maps them back to the
 * snake_case wire keys.
 *
 * serde rendering: PathBuf → string, f32/f64/u32/u64/usize → number,
 * Option<T> → T | null. Enums keep variant names verbatim unless
 * #[serde(rename_all)] says otherwise. 64-bit values that exceed JS
 * safe-integer range stay decimal strings (resolve_vehicle_name); don't
 * "normalize" them to numbers.
 */`;

  const imports = [
    header,
    `import { invoke as tauriInvoke } from '@tauri-apps/api/core';`,
    `import { reportCommandError } from './error-report';`,
    `import { withHistory } from './history-cache';`,
    '',
    '// Every command returns Result<T, String>; Tauri turns an Err into a rejected',
    '// promise. Before it rejects, the error is reported to the backend\'s error log',
    '// (fire-and-forget — see frontend/src/lib/error-report.ts), so a failed command',
    '// leaves a durable trace next to the fading toast. This wrapper is emitted here',
    '// rather than hand-written, so every command — current and future — is covered.',
    '// The saved runs travel by themselves: see frontend/src/lib/history-cache.ts.',
    'async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {',
    '  try {',
    "    const history = () => tauriInvoke<History>('list_history');",
    '    return await withHistory(await tauriInvoke<T>(cmd, args), history);',
    '  } catch (err) {',
    '    reportCommandError(cmd, err);',
    '    throw err;',
    '  }',
    '}',
  ];
  if (extNames.length > 0) {
    imports.push('');
    imports.push(`import type { ${extNames.join(', ')} } from './types';`);
    imports.push('');
    imports.push(`export type { ${extNames.join(', ')} };`);
  }

  const body = [
    imports.join('\n'),
    '',
    '// ── Wire types (mirror the Rust structs) ─────────────────────────────────',
    '',
    typeBlocks.join('\n\n'),
    '',
    '// ── Command wrappers (one per #[tauri::command]) ─────────────────────────',
    '',
    'export const api = {',
    ...wrappers,
    '};',
    '',
  ].join('\n');

  return body;
}

// ---------------------------------------------------------------------------
// Main
// ---------------------------------------------------------------------------

function main() {
  const opts = parseArgs(process.argv.slice(2));

  const commands = scrapeCommands();
  const handlerNames = scrapeHandlerList();
  const demoNames = scrapeDemoCases();
  runGuards(commands, handlerNames, demoNames);

  const closure = buildClosure(commands);

  if (opts.manifest) {
    const manifest = commands.map((c) => ({
      name: c.name,
      async: c.isAsync,
      file: c.file,
      params: c.params.filter((p) => !p.injected).map((p) => ({ name: p.name, rustType: p.rustType })),
      returnType: c.returnRust,
    }));
    console.log(JSON.stringify(manifest, null, 2));
    process.exit(0);
  }

  const outPath = path.resolve(repoRoot, OUT_REL);
  const output = render(commands, closure);

  if (opts.check) {
    if (!fs.existsSync(outPath)) {
      console.error(`error: ${OUT_REL} not found — run \`node tools/gen-api.mjs\` to generate it`);
      process.exit(2);
    }
    const committed = lines(fs.readFileSync(outPath, 'utf8'));
    const regenerated = lines(output);
    if (committed.join('\n') === regenerated.join('\n')) {
      console.log(`${OUT_REL} is up to date (${commands.length} commands, ${closure.generated.size} wire types).`);
      process.exit(0);
    }
    console.log(`DRIFT: ${OUT_REL} differs from the regenerated output.`);
    console.log(`  committed:   ${committed.length} lines`);
    console.log(`  regenerated: ${regenerated.length} lines`);
    console.log('Re-run `node tools/gen-api.mjs` and commit the result.');
    process.exit(1);
  }

  fs.writeFileSync(outPath, output.replace(/\n/g, '\r\n'), 'utf8');
  console.log(
    `Wrote ${OUT_REL} — ${commands.length} commands, ${closure.generated.size} wire types` +
      (closure.externals.size > 0 ? `, ${closure.externals.size} external type imports.` : '.'),
  );
  process.exit(0);
}

// Only run when invoked directly (`node tools/gen-api.mjs ...`) — not when
// imported as a module (e.g. by gen-api.test.mjs), so resolveType can be
// unit-tested without re-running the whole generator.
if (process.argv[1] && fileURLToPath(import.meta.url) === path.resolve(process.argv[1])) {
  main();
}

export { resolveType, fail, checkDemoCoverage };
