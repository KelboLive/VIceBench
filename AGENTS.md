# AGENTS.md

Operational guidance for AI coding agents working on VIceBench. It is the quick
reference: commands, where the pieces live, the rules, and the tests that need
more than a clean machine. It deliberately carries **no counts or version
numbers** — those drift (this repo has seen it), so point at the command that
computes them instead.

Human-facing docs, read these when you need the *why*:

- [CONTRIBUTING.md](CONTRIBUTING.md) — building, making a change, cutting a release, the backup.
- [tools/README.md](tools/README.md) — what each script does, and "The full gate".
- [docs/tradeoffs.md](docs/tradeoffs.md) — decisions that look odd until you know why. Read this before changing something that seems strange.

## Orientation

VIceBench is a **Windows-only** Tauri v2 app:

- **Rust backend** — `src-tauri/`, crate `vicebench`. Talks to DXGI/Win32 directly, so there is no Linux/macOS target.
- **React + Tailwind frontend** — `frontend/`. Tauri bundles whatever is already in `frontend/dist`, so that build must exist before `cargo check` / `cargo tauri build`.
- **Two C++ game plugins** — `vicehook-plugin/` and `kerosene-addon/`, separate builds (see each folder's README). You don't need a C++ toolchain to work on the app.

There is **no root `Cargo.toml`**: every cargo command runs from `src-tauri/`.

## Directory map

Top-level layout; the [Architecture map](#architecture-map) below goes deeper on
`src-tauri/src` and `frontend/src`.

- `src-tauri/` — the Rust backend (crate `vicebench`): `src/` the app, `tests/`
  integration tests, `examples/` the CI feed publisher, `src/vendor/` the
  vendored baselines, `data/` bundled data, `gen/` / `hud-assets/` / `icons/`
  build inputs.
- `frontend/` — the React + Tailwind UI: `src/tabs/` one folder per tab,
  `src/components/` shared UI, `src/lib/` (incl. the generated command surface),
  `src/demo/` the demo mode, `src/sharing/` scene sharing, `src/test-vectors/`
  frozen fixtures.
- `tools/` — the Node scripts (gate, orient, vendor sync, api codegen, capture,
  backup, ...); see [tools/README.md](tools/README.md).
- `vicehook-plugin/`, `kerosene-addon/` — the C++ game plugins (separate builds;
  no C++ toolchain needed to work on the app).
- `docs/` — human-facing design and decision docs.
- `assets/`, `mockups/`, `route-pack/`, `reference-scenes/` — screenshots/fonts,
  HTML mockups, bundled route and scene content.

## Commands

From the repo root unless noted.

| Task | Command | Where |
| --- | --- | --- |
| Repo orientation (branch, CI, feed) | `node tools/orient.mjs` | root |
| Full pre-commit gate | `node tools/gate.mjs` | root |
| Fast gate (static checks, no tests) | `node tools/gate.mjs --quick` | root |
| Rust format check | `cargo fmt -- --check` | `src-tauri/` |
| Rust lints | `cargo clippy --locked --all-targets -- -D warnings` | `src-tauri/` |
| Rust tests | `cargo test --locked` | `src-tauri/` |
| Frontend types | `npx tsc -b` | `frontend/` |
| Frontend lint | `npm run lint` | `frontend/` |
| Frontend tests | `npm test` | `frontend/` |
| Build frontend | `npm ci && npm run build` | `frontend/` |
| Run the app | `cargo tauri dev` | `src-tauri/` |
| Build the app | `cargo tauri build` | `src-tauri/` |

`tools/gate.mjs` runs the core checks CI runs, fail-fast, exit `0` (green) /
`1` (a step failed) / `2` (environment error). **Run it before committing** — a
green local run means CI passes, short of the rehearsal harness (CI-only).

Escape hatch if you're not on Windows: `cargo check --target
x86_64-pc-windows-gnu` from `src-tauri/` (after `rustup target add
x86_64-pc-windows-gnu`) type-checks against the real Windows API surface.

## Fast iteration (before the full gate)

- `node tools/gate.mjs --quick` — the static checks only (format, clippy, types,
  lint, generated-file drift, workflow lint), no test suites. A warm-cache signal
  in seconds; use it while iterating, then the full gate before committing.
- One Rust test: `cargo test --locked <name-filter>` from `src-tauri/`.
- Frontend types: `npx tsc -b` from `frontend/`. One test file: `npx vitest run <file>`.
- The full gate is the source of truth — use it before any commit or push.

## Scratch artifacts

Throwaway files — debug dumps, scratch notes, fixtures you don't mean to ship —
go in `.scratch/` at the repo root. It is gitignored, so nothing there can be
committed by accident, and the whole directory is safe to delete anytime. Never
leave anything you want to keep in `.scratch/`; promote it to a real path and
commit that instead.

## Tests that need more than a clean machine

- **`src-tauri/tests/freshness_live.rs`** — `#[ignore]`, hits the network (the live
  feed repo and upstream hosts). Not in CI. Run:
  `cargo test --test freshness_live -- --ignored --nocapture` from `src-tauri/`.
- **`src-tauri/tests/rehearsal.rs`** — end-to-end benchmark pipeline against the
  stub layer (`tools/stub-layer/`), no game installed. Builds the stub itself if
  needed. `cargo test --test rehearsal` from `src-tauri/`. Windows-only; CI runs
  it against a built exe.
- **`write_wire_vectors_fixture`** (in `src-tauri/src/app/tests/wire_vectors.rs`) — `#[ignore]`,
  writes a committed fixture. Run deliberately:
  `cargo test write_wire_vectors_fixture -- --ignored` from `src-tauri/`.
- **Known flaky:** `vicehook_plugin::send_command_timeout_with_ack_quotes_consumed_at`
  — a 500 ms timeout window a background ack-thread must hit; under parallel load
  it can miss the window and fail. It passes in isolation. Don't chase it — re-run
  it alone to confirm.

## Architecture map

Where the pieces live (paths relative to the repo root).

- **App shell / state machine** — `src-tauri/src/main.rs` (window, plugins, command
  wiring), `src-tauri/src/app.rs` + `src-tauri/src/app/` (the `App` state machine),
  `src-tauri/src/commands.rs` + `src-tauri/src/commands/` (the Tauri command surface
  the frontend invokes).
- **Settings registry pipeline** (the automatic updater) — the chain a change to one
  layer's source flows through:
  - `src-tauri/src/runner.rs` — layer descriptors: each layer's registry repo/ref/host,
    exe names, markers. The single source of truth for a layer's provenance.
  - `src-tauri/src/registry_update.rs` — fetch + strict parse of an upstream
    `settings.rs`; `upstream_url()` builds the source URL; `SETTINGS_PATH` is the
    shared path.
  - `src-tauri/src/registry_feed.rs` — the feed consumer: fetches the pre-parsed
    snapshot from the public feed repo, checks freshness / provenance / filename
    before trusting it.
  - `src-tauri/src/layer_freshness.rs` — the background updater: spawn loop,
    feed-first + direct-fetch fallback, override-aware diff, opt-in auto-apply.
  - `src-tauri/examples/feed_publish.rs` — the CI publisher: fetches each registered
    layer and writes the feed. Exit codes: `0` = all published, `2` = one or more
    left out, `1` = none readable.
  - `.github/workflows/publish-feed.yml` — publishes the feed; pushes a partial feed
    then fails the run when a layer is dropped, so a silent drop can't pass as green.
  - `src-tauri/src/vendor/` — the vendored baselines each layer diffs against.
    **Never hand-edit** (see Rules).
- **Benchmark capture** — `src-tauri/src/collector.rs`, `metrics.rs`,
  `frame_access.rs`, `presentmon.rs`, `bottleneck.rs`, `repeatability.rs`,
  `run_record.rs`; scenes in `scene_plan.rs`, `scene_files.rs`, `scene_templates.rs`.
- **Layer detection / launch** — `src-tauri/src/layer_finder.rs`, `runner.rs`,
  `launch.rs`, `contract_check.rs`, `process_util.rs`.
- **Plugins / IPC** — `src-tauri/src/vicehook_plugin.rs`,
  `kerosene_addon_plugin.rs`, `plugin_install.rs`, `plugin_need.rs`, `hud_bridge.rs`.
  The plugins themselves live in `vicehook-plugin/` and `kerosene-addon/`.
- **Config / state on disk** — `src-tauri/src/app_config.rs`, `config_snapshot.rs`,
  `data_home.rs`, `store_util.rs`.
- **Frontend** — `frontend/src/tabs/` (one folder per tab: dashboard, gamesettings,
  scenes, history, appsettings, abtest), `frontend/src/state.tsx` (shared state),
  `frontend/src/hud.tsx` (the overlay). The game-settings registry UI is
  `frontend/src/tabs/gamesettings/`.

## Token hygiene — don't read these whole

A few committed files are large; opening them whole spends a lot of context for
little return. Grep for the symbol or behavior you need instead:

- `src-tauri/src/vendor/*.rs` — verbatim upstream snapshots. Not ViceBench's own
  code and never hand-edit (see Rules); don't open them, and if you must compare,
  diff against upstream rather than reading.
- `src-tauri/src/commands/tests/`, `src-tauri/src/app/tests/` — the test suites,
  split into one file per theme; grep for the test name / behavior to find the
  theme file rather than reading the whole suite.
- `src-tauri/data/locations.txt`, `frontend/src/demo/` — bundled data and the
  demo mode's fixtures; grep, don't read.
- Lockfiles (`src-tauri/Cargo.lock`, `frontend/package-lock.json`) and
  `mockups/*.html` — never need reading.

Before opening a file you haven't seen, if it's large or in the list above, grep
it first.

## Rules

- **Never hand-edit generated files.** `src-tauri/src/vendor/` regenerates via
  `node tools/sync-vendor.mjs --apply`; `frontend/src/lib/api.generated.ts`
  regenerates via `node tools/gen-api.mjs`. Each file's header says which tool owns
  it. Change the source, then regenerate.
- **Never commit or delete the findings/handoff docs** — `*FINDINGS.md` at the repo
  root and `docs/port-agnostic-phase*-handoff.md` / `*-design.md` — unless explicitly
  asked. They are working documents, not part of the shipped tree.
- **User-facing text** (toasts, warnings, labels) reads like a settings panel: say
  what happened and what to do about it, not which file or struct was involved.
- **Keep changes scoped.** One bug or one small thing per change; don't reformat
  unrelated code.
- **Dead code:** delete it, or leave `#[allow(dead_code)]` with a one-line reason —
  don't just silence the warning.
- **Run the full gate before committing.**
- **No volatile numbers in docs.** Counts and versions drift; link the command that
  computes them instead.

## Pointers

- [CONTRIBUTING.md](CONTRIBUTING.md) — building, making a change, cutting a release, the backup.
- [tools/README.md](tools/README.md) — what each script does, and "The full gate".
- [docs/tradeoffs.md](docs/tradeoffs.md) — decisions that look odd until you know why.
- [docs/rehearsal.md](docs/rehearsal.md) — the rehearsal harness.