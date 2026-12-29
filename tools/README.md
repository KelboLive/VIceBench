# VIceBench tools

Scripts for the chores around VIceBench. All are plain Node and run from a clean
clone, except the ones that take pictures.

| To | Run |
| --- | --- |
| See where the repo stands (branch, CI, feed) | [`orient.mjs`](#orientation) |
| Check everything before a commit | [`gate.mjs`](#the-full-gate) |
| Keep a copy of the whole project | [`backup.mjs`](#backup) |
| Take the screenshots again | [`capture.mjs` and friends](#scripts) |
| Raise the version | [`bump-version.mjs`](#version-bump) |
| Update the interface's list of commands | [`gen-api.mjs`](#api-codegen) |
| Compare the layers' settings with ours | [`check-vendor-sync.mjs`, `sync-vendor.mjs`](#vendor-sync) |
| Check the About text and README links | [`check-repo-description.mjs`](#repo-meta-check) |
| Check the workflow files | [the lint checkers](#workflow-lint) |
| Start the built app and see that it stays up | [`smoke-app.mjs`](#app-smoke-test) |
| Run a whole benchmark without the game | [`rehearsal.mjs`](#rehearsal-harness) |

## Backup

`backup.mjs` keeps a full copy of the project somewhere that isn't GitHub: every
branch, tag and pull request, every release with its installers, the issues and the
settings feed.

```powershell
node tools/backup.mjs D:\VIceBench-backup.git
```

It only adds. When GitHub doesn't answer, or doesn't have the project any more,
the copy stays as it is. A run with nothing new takes seconds, so it can run every
hour. The rule that goes with it is in [CONTRIBUTING.md](../CONTRIBUTING.md#the-backup).

## Prerequisites

1. **Google Chrome** installed (default path `C:\Program Files\Google\Chrome\Application\chrome.exe`; override with `CHROME_PATH`).
2. **Dependencies** — run `npm install` inside `tools/` (single dependency: `puppeteer-core`).
3. **Dev server** running at `http://localhost:5173` (`npm run dev` in `frontend/`); override with `BASE_URL`.

Only the capture scripts need the above. The vendor-sync, version-bump, API
codegen, and smoke-test scripts (`check-vendor-sync.mjs`, `sync-vendor.mjs`,
`bump-version.mjs`, `gen-api.mjs`, `smoke-app.mjs`, `rehearsal.mjs`, and the
vendor scripts' shared `vendor-sources.mjs`) are plain Node with no
dependencies — they run straight from a clean clone with no `npm install`.
`tools/`'s single dependency is `puppeteer-core`, used only by the capture
scripts.

## Scripts

| Script | Regenerates | Notes |
| --- | --- | --- |
| `capture.mjs` | `dashboard.png`, `scenes.png`, `history.png`, `tests.png`, `game-settings.png`, `app-settings.png`, `map.png`, `hud.png` | All six app tabs at 1600x900 in demo mode, the map with a drive on it, and the HUD element shot from `hud.html`. |
| `recapture-appsettings.mjs` | `app-settings.png` | Same tab, but scrolled so the "HUD overlay" card is framed at the top — matches the committed shot. |
| `recapture-gamesettings.mjs` | `game-settings.png` | Standalone re-capture of the game-settings tab with the same demo flow. |
| `capture-social.mjs` | `social-preview.png` | Renders `social-preview.html` (the source of the card) at 1280x640, deviceScaleFactor 1. |

Usage:

```powershell
cd tools
npm install
node capture.mjs
node recapture-appsettings.mjs
node recapture-gamesettings.mjs
node capture-social.mjs
```

## Env overrides

Most scripts honour the same three variables (`capture-social.mjs` uses only
`CHROME_PATH` and `OUT_DIR` — it renders the static `social-preview.html`, no
dev server):

- `CHROME_PATH` — Chrome executable (default `C:\Program Files\Google\Chrome\Application\chrome.exe`)
- `BASE_URL` — dev server origin (default `http://localhost:5173`)
- `OUT_DIR` — output directory (default `<repo>/assets/screenshots`)

Example, writing elsewhere without touching the committed assets:

```powershell
$env:OUT_DIR = 'C:\temp\toolcheck'; node capture.mjs
```

## Determinism

Shots are deterministic: demo mode (`?demo=1`) drives a seeded telemetry pump,
the onboarding banner is dismissed before capture, and fixed sleeps let the
frame graph settle. `social-preview.html` draws its sparkline from a fixed
seed, so the card is reproducible byte-for-byte on the same Chrome version.
Minor anti-aliasing differences can still appear across Chrome versions.

## GitHub social preview

`social-preview.png` is the picture on top of the README, but the **live** GitHub
social preview must be uploaded manually: repository **Settings → General →
Social preview**. Re-run `capture-social.mjs` after any tagline/branding change,
then upload the regenerated PNG.

## Vendor sync

The files in `src-tauri/src/vendor/` are copies of the lists of settings that
VODKA Continued, larp-more-better and LARPCity publish. They're copied so that
VIceBench builds, and its settings editor works, without any layer's own code. Darner
describes its settings in its own file, so it needs none.

`check-vendor-sync.mjs` compares the three hand-copied settings registries under
`src-tauri/src/vendor/` against the upstream runner-repo files they were copied
from (`crates/larp-game/src/settings.rs` in VODKA, LARPCity, and
larp-more-better). It fetches the upstream file at a git ref you supply (via
GitHub raw, or the Gitea mirrors for VODKA and LARPCity, using Node's built-in `fetch` —
no dependencies) and diffs it against the local copy, ignoring the VIceBench
provenance note at the top of each file and CRLF/LF line-ending differences.
It reports added/removed lines as diff hunks and exits non-zero if any drift
is found.

The upstream repo slugs live in the `SOURCES` config map in `vendor-sources.mjs`
(shared by this script and `sync-vendor.mjs`); they are best-effort
identification, **not pinned provenance** — no
upstream commit is recorded anywhere in VIceBench, so you supply the repo and
ref (via CLI flags or by editing the map) each time you check.

```powershell
node tools/check-vendor-sync.mjs                       # all three, refs from the config map
node tools/check-vendor-sync.mjs settings_registry     # one file
node tools/check-vendor-sync.mjs --repo mr.undead/vodka-continued --host git.gtahub.st --path crates/larp-game/src/settings.rs --ref main --local src-tauri/src/vendor/settings_registry.rs   # ad-hoc target
node tools/check-vendor-sync.mjs --url https://git.larpcity.xyz/larpcity/larp/raw/commit/<sha>/crates/larp-game/src/settings.rs --local src-tauri/src/vendor/larp_settings_registry.rs   # pin a commit on the Gitea mirror
```

Exit codes: `0` in sync, `1` drift found, `2` error (fetch failure, bad
arguments). Use `--max-hunks 0` to print every hunk; `--help` for the rest.

**This is an on-demand check, not a CI-blocking gate.** Because the upstream
commits aren't pinned, drift against a moving branch like `main` is expected
over time and can't fail a build. Run it manually when you suspect an upstream
registry changed; re-sync with `sync-vendor.mjs` below (or let the scheduled
workflow do it).

Two notes on the sources: the LARPCity copy intentionally drops the upstream
`locale_tests` module; the checker strips that same span from the upstream body
before diffing, so it never counts as drift. And
the `larpcity/larp` GitHub repo is DMCA-blocked (since 2026-12-16); the project
mirrors it on a Gitea host at `git.larpcity.xyz`, which the config map points
at via the `host` field, so that check works there. Gitea's `/raw/branch/` form
only resolves branches — to compare against a tag or commit on that host, pass
a full `--url` (e.g. `.../raw/commit/<sha>/...`).

### Re-sync with `sync-vendor.mjs`

`sync-vendor.mjs` performs the re-sync the check above only detects: it
reconstructs each vendored file as `[existing VIceBench provenance //! note] +
[upstream header block + body]`, applying the known deviations (LARPCity drops
the trailing `locale_tests` module — stripped from the `#[cfg(test)]` line
immediately preceding `mod locale_tests` through EOF). CRLF endings are
preserved.

It is a **dry run by default**: per registry it prints the +/- line counts and
a short unified diff of what would change, and writes nothing. Pass `--apply`
to write the reconstructed files.

```powershell
node tools/sync-vendor.mjs                                   # dry run, all three registries
node tools/sync-vendor.mjs --only larp_settings_registry      # dry run, one registry
node tools/sync-vendor.mjs --apply                            # write in place
node tools/sync-vendor.mjs --apply --only settings_registry --only larp_more_better_settings_registry   # --only is repeatable
node tools/sync-vendor.mjs --apply --out C:\temp\vendor       # write to a dir, not in place
```

Options: `--apply`, `--only NAME` (repeatable), `--out DIR` (with `--apply`,
writes each reconstructed file into DIR by basename instead of overwriting it
in place), `--max-hunks N` (default 5; `0` prints all), `--help`.

Exit codes: `0` when the sync completed (or the dry run printed), `2` on any
error — bad arguments, fetch failure, missing local file, or an aborted
reconstruction. It refuses to write anything (exit 2, before any write) when
the upstream header block isn't present verbatim at the end of the local
leading `//!` block (the provenance/upstream boundary is no longer
trustworthy) or when the `locale_tests` deviation marker is missing,
ambiguous, or not preceded by `#[cfg(test)]` — those need manual review.

### Scheduled workflow

`.github/workflows/vendor-sync.yml` runs weekly (Mondays 12:00 UTC) plus
manual `workflow_dispatch`, with two jobs:

- **`vendor-sync`** — runs `check-vendor-sync.mjs`. A scheduled/visibility job,
  **not a required PR check**: it never blocks merges, and a red run just means
  someone needs to re-sync.
- **`sync`** — runs `sync-vendor.mjs --apply`; if files changed, commits them to
  the `vendor-sync/auto` branch, pushes, and opens (or updates) a PR titled
  "Vendor: sync runner registries from upstream" against the default branch.
  There is no auto-merge — CI on the PR is the gate.

## Version bump

`bump-version.mjs` sets the app version in every spot CI enforces to stay in
sync (`build-app.yml`'s `version-sync` job verifies all six version spots
agree):

```powershell
node tools/bump-version.mjs 0.5.0
```

It updates six spots across five files — `src-tauri/Cargo.toml`,
`src-tauri/Cargo.lock` (the `vicebench` package block), `frontend/package.json`,
`frontend/package-lock.json` (top level **and** `packages[""]`), and
`src-tauri/tauri.conf.json`. The argument is validated as `X.Y.Z` before
anything is read; edits are surgical single-line replacements that preserve
each file's CRLF endings and formatting; spots already at the target are left
alone (idempotent). After writing, all six spots are re-read from disk and
verified, and the script prints a per-spot summary ending with
"All 6 spots in sync at X.Y.Z".

Exit codes: `0` all six spots verified at the target; `1` verification failed
after writing; `2` bad arguments, an invalid version, or a spot that can't be
located (aborts before any write).

`CHANGELOG.md` is deliberately **not** touched — the release date heading is a
separate manual decision.

## API codegen

`gen-api.mjs` regenerates `frontend/src/lib/api.generated.ts` — the frontend's
invoke wrappers and wire types — from the Rust command surface, so the two
can't drift apart. It scrapes every `#[tauri::command]` in
`src-tauri/src/commands/*.rs` plus the wire structs/enums they reference,
cross-checks the scrape against `main.rs`'s `generate_handler!` list and the
demo IPC's handled case labels, and asserts the command count (107). A renamed,
added, or removed command — or a committed file that no longer matches the
scrape — fails the run instead of silently shipping.

```powershell
node tools/gen-api.mjs            # regenerate frontend/src/lib/api.generated.ts
node tools/gen-api.mjs --check    # diff against the committed file; exit 1 on drift (CI gate)
node tools/gen-api.mjs --manifest # print the scraped command manifest as JSON
```

The output file is GENERATED — edit the Rust side (or the override maps at the
top of the script: the external types, the field/param narrowing, the expected
command count), then re-run. `frontend/src/lib/api.ts` is the hand-written
barrel call sites import from: it re-exports everything generated plus the one
event-only payload (`Telemetry`) the generator can't scrape. CI runs `--check`
as a build-app.yml gate, so a drifted committed file fails the build.

Exit codes: `0` written (or `--check`: up to date), `1` drift found (`--check`
only), `2` error (bad arguments, scrape/guard failure, missing files).

## Repo meta check

`check-repo-description.mjs` keeps the repo's public face honest — the two
drift-prone things a compile can't catch:

- The GitHub repo's **About description** must match
  `tools/repo-description.txt` (the canonical text). Editing it on github.com
  without committing the file is exactly the drift this catches.
- Every **local reference in `README.md`** must resolve — markdown links/images
  plus backtick-quoted paths under a known top-level dir (`src-tauri/`,
  `frontend/`, `assets/`, `docs/`, `tools/`, `route-pack/`, `vicehook-plugin/`,
  `kerosene-addon/`, `.github/`). Upstream paths the README quotes (e.g.
  `crates/larp-game/src/settings.rs`) are skipped — they aren't this repo's to
  resolve.

```powershell
node tools/check-repo-description.mjs        # check both
node tools/check-repo-description.mjs --fix  # re-sync the GitHub description from the file (needs gh)
```

It does **not** check whether the README's prose still matches the app (feature
framing, hard-coded counts, screenshot captions) — that's the human docs sweep
in CONTRIBUTING.md's release checklist; this script catches the mechanically
checkable subset.

Exit codes: `0` ok, `1` drift (description mismatch or a dangling README
reference), `2` error (fetch failure, missing files).

CI: `.github/workflows/repo-meta.yml` runs it on **every push to main** (no
path filter — the description can drift with no repo change at all), on PRs
touching the checked files, and weekly (Mondays 12:00 UTC, same slot as
vendor-sync). When it goes red: fix the canonical file or the README, run
`--fix` if the description drifted, and commit. The same workflow's
`workflow-lint` job runs the four workflow checkers documented in the next
section.

## Workflow lint

Four narrow, dependency-free checkers lint the workflow files themselves. Each
pins one GitHub-Actions bug class that has actually recurred in this repo, and
each is a regex/indentation scan — not a general YAML or Actions-expression
engine (see each script's header for the exact bug it catches):

- `check-workflow-path-filters.mjs` — a workflow that gates on `paths:` but
  invokes a `tools/*.mjs` script it doesn't list there silently skips
  re-running when that script changes. Its own regression test,
  `check-workflow-path-filters.test.mjs`, pins the checker's behavior.
- `check-workflow-gating.mjs` — a step whose `if:` names `github.event_name`
  but never calls `success()`/`failure()`/`always()` replaces GitHub's
  implicit "skip after a prior step failed" default and runs anyway.
- `check-workflow-rust-cache.mjs` — a `Swatinem/rust-cache@v2` step using the
  invalid `workdir:` input gets zero Rust caching, silently.
- `check-vendor-sync-trigger.mjs` — vendor-sync.yml's push/PR trigger must
  cover the sync tooling it guards, so a tooling regression is caught on the
  PR that introduced it instead of at the next Monday cron.

The path-filter and vendor-sync-trigger checkers share
`workflow-yaml-lite.mjs`'s `pathsUnder()` extractor. Run them all from a clean
clone (plain Node, no `npm install`):

```powershell
node tools/check-workflow-path-filters.test.mjs
node tools/check-workflow-path-filters.mjs
node tools/check-workflow-gating.mjs
node tools/check-workflow-rust-cache.mjs
node tools/check-vendor-sync-trigger.mjs
```

Exit codes: `0` clean, `1` a violation found. `check-workflow-gating.mjs` also
exits `2` on a multi-line `if:` — a shape it doesn't support, so it fails
loudly rather than silently skipping it — and `check-vendor-sync-trigger.mjs`
exits `2` if vendor-sync.yml is missing. CI: the `workflow-lint` job in
`.github/workflows/repo-meta.yml` runs all four checkers on every push to main, on PRs
touching a workflow file or the checkers, and weekly (Mondays 12:00 UTC).

## Plugin signing

`tools/plugin-sign/` is a small standalone Rust crate that signs the
companion-plugin `.asi` release assets with an ed25519 key, producing the
`<asset>.sig` files the app verifies at install time
(`src-tauri/src/plugin_install.rs`). It's the stronger anchor that lets the
SHA-256 pin degrade to a fallback for older unsigned releases. CI
(`.github/workflows/build-plugins.yml`) builds it and signs both plugins on
release runs and release-attach dispatch; build-only runs skip signing.

The private key comes only from the `PLUGIN_SIGNING_KEY` environment variable
(64 lowercase-hex characters = 32 raw bytes) — CI passes it as a masked step env
var from the repository secret. It's never written to disk or logged, and never
lands in argv (visible in process listings). The signature is written as 128
lowercase-hex characters plus a trailing newline; the app hex-decodes and
verifies it against the public key baked into `plugin_install.rs`. ed25519
signatures are deterministic (RFC 8032), so the toolchain can't change what this
produces — the committed `Cargo.lock` + `--locked` pin the exact dalek version
the app verifies with.

```powershell
# Build + sign locally (key from the environment, never on disk):
cargo build --locked --release --manifest-path tools/plugin-sign/Cargo.toml
$env:PLUGIN_SIGNING_KEY = '<64-hex-chars>'
tools/plugin-sign/target/release/plugin-sign.exe vicehook-plugin/ViceBenchNatives.asi vicehook-plugin/ViceBenchNatives.asi.sig
```

Exit codes: `0` signed; `2` any error (missing/invalid key, missing input, I/O
failure, bad usage). If `PLUGIN_SIGNING_KEY` is absent CI warns and skips — the
release ships unsigned and the app falls back to the SHA-256 pin.

## Orientation

`orient.mjs` prints where the repo stands so an agent (or human) landing in the
checkout knows before touching anything: branch and ahead/behind, what's dirty,
the latest CI run per workflow, and how fresh the public settings feed is. It's
the "what am I walking into" command; [AGENTS.md](../AGENTS.md) is the "how do I
work here" document.

```powershell
node tools/orient.mjs            # git state + CI + feed
node tools/orient.mjs --no-ci    # skip the GitHub Actions section (offline / no gh)
node tools/orient.mjs --no-feed  # skip the settings-feed section (offline)
```

Three sections, each optional and degrading to a note instead of failing: git
state (always, needs `git`), recent CI (latest run per workflow via `gh`, needs
gh + network), and feed freshness (the same `vicebench-feed` index the app reads,
via GitHub raw, needs network). The feed section flags the index as stale past
the age the app trusts. Dependency-free plain Node.

Exit codes: `0` printed (partial info is fine — that's the point); `2` can't run
(not inside a git repository, or git unavailable).

## The full gate

`gate.mjs` runs the entire pre-commit gate in one command — the core checks CI
runs, fail-fast (the first red step stops the run and prints its exit code):

```powershell
node tools/gate.mjs            # full gate, every step
node tools/gate.mjs --quick    # static checks only, no test suites
```

`--quick` runs the fast, static half — `cargo fmt`, `cargo clippy`, `tsc -b`,
ESLint, `gen-api --check`, and the four workflow-lint checkers — with none of the
test suites (`cargo test`, the stub-layer tests, vitest, the regression tests).
It's the "does my change compile and lint" signal for iterating, seconds on a
warm build cache. It is **not** a substitute for the full gate: run the full
`node tools/gate.mjs` before any commit or push.

The steps, in order:

1. From `src-tauri/`: `cargo fmt -- --check`, `cargo clippy --locked
   --all-targets -- -D warnings`, `cargo test --locked`, and the stub-layer
   crate's own tests (`cargo test --locked --manifest-path
   ../tools/stub-layer/Cargo.toml` — mirrors build-app.yml's "Stub layer tests
   and build" step; the harness build + rehearsal run stay CI-only because
   they need the built exe).
2. From `frontend/`: `npx tsc -b`, `npm run lint`, `npm test`.
3. From the repo root: `gen-api.mjs --check` + its regression tests, the
   path-filter checker's regression test, the capture-scripts regression test
   (`capture-scripts.test.mjs` — needs `npm install` in `tools/` and the
   `--experimental-test-module-mocks` flag, which the gate passes), and the four
   workflow-lint checkers documented above.

`tsc -b` is deliberately part of the gate — a type-only regression once slipped
through several commits because the per-commit gate skipped the typecheck the
CI build job runs. Plain Node, no dependencies; needs a Rust toolchain and
`npm ci` in `frontend/`.

Exit codes: `0` every step green; `1` a step failed (named, with its code);
`2` environment error (`src-tauri/` or `frontend/` missing, or a step's binary
couldn't run). Not included: `check-repo-description.mjs` (it hits the GitHub
API — CI's repo-meta job runs it on every push instead) and the smoke/rehearsal
harnesses (they need a built exe — `build-app.yml` runs them).

## App smoke test

`smoke-app.mjs` is a dependency-free end-to-end smoke check for the built app.
It launches the executable, confirms it stays alive through a ~10-second settle
window, opens its visible window with the title `VIceBench`, then verifies the
UI really rendered via Windows UI Automation — a healthy element count, the
Dashboard tab present, and no "Could not load VIceBench state" banner (whose
presence would mean the mount-time bootstrap IPC round-trip failed). It then
kills the whole process tree and confirms it's gone. Given a second argument —
the NSIS setup exe — it also runs the installer end-to-end: silent install into
a temp dir, the binary present, silent uninstall, the binary gone. It's the
quickest way to catch a build that crashes on startup, never opens its window,
or ships a broken frontend bundle — failures unit tests can't see.

```powershell
node tools/smoke-app.mjs                          # default: src-tauri/target/debug/vicebench.exe
node tools/smoke-app.mjs path\to\vicebench.exe    # any build (release, a specific target)
node tools/smoke-app.mjs path\to\vicebench.exe path\to\*-setup.exe   # + installer round-trip
```

Build the app first (`cargo build` in `src-tauri/` for the debug exe, or a full
`cargo tauri build` / CI bundle for release). The harness needs no `npm install`
and no Chrome — it only uses Node plus PowerShell (`Get-Process`,
`UIAutomationClient`) and `taskkill /T` to reap the process tree.

Exit codes: `0` passed (alive + window + UI + IPC, then killed cleanly); `1` a
check failed (crashed before the settle window, never opened a window, wrong
title, UI not rendered, bootstrap error banner, installer problem, or wouldn't
die); `2` bad usage (the executable path is missing or not a file). CI runs it
against the release exe — with the installer — before uploading the installers
(`build-app.yml`), so a broken startup or installer fails the build instead of
shipping.

## Rehearsal harness

`rehearsal.mjs` runs the shipped app against `stub-layer/`, a small standalone
Rust crate that stands in for the game layer: a process under the configured
`target_exe` name, a window whose caption carries the live-stats suffix, and a
file-protocol plugin responder. It builds the stub if needed, stands up a fake
VODKA world in a temp dir, launches both, and checks via Windows UI Automation
that the UI renders "Monitor Attached — Window Found" — the whole chain from
config load to the frontend. The headless half lives in
`src-tauri/tests/rehearsal.rs` (detect → run → save → history → A/B) and runs
with `cargo test`; the stub's own logic is unit-tested in `tools/stub-layer/`.
See `docs/rehearsal.md` for the contracts it pins and the drift table.

```powershell
node tools/rehearsal.mjs                          # default: src-tauri/target/debug/vicebench.exe
node tools/rehearsal.mjs path\to\vicebench.exe    # any build
```

Exit codes: `0` passed (boot + window + attach signal, cleaned up); `1` a check
failed (stub build, launch, crash, no window, no attach); `2` bad usage (the
executable path is missing or not a file). CI runs both halves in
`build-app.yml` — the stub's tests and `--locked` build before the Rust tests,
and the driver against the release exe after the app smoke test.

## Test coverage

- **Frontend (vitest + V8)** — `npm run test:coverage` in `frontend/` runs the
  suite with coverage and writes the report to `frontend/coverage/`. This IS a
  merge gate: `frontend/vite.config.ts`'s `test.coverage.thresholds` sets a
  floor for statements/branches/functions/lines, set at-or-slightly-below the
  measured baseline when the gate was added, so today's suite passes but a
  regression fails the build. CI runs the same command ("Frontend tests +
  coverage (threshold-gated)" in `.github/workflows/build-app.yml` — one step
  replaces a separate plain `npm test` run, since `--coverage` executes the
  full suite) and uploads the report as the `frontend-coverage` artifact
  regardless of outcome. Raise the
  thresholds as coverage improves; never lower them to make a failing PR pass.
- **Rust backend** — CI runs `cargo llvm-cov` as an **informational-only**
  signal in a scheduled nightly workflow (`.github/workflows/nightly-coverage.yml`,
  `continue-on-error: true`), writing the summary table to the job summary. It
  moved out of `build-app.yml` because the instrumented test run measured ~5 min
  and shouldn't run on every push to `main`; nightly keeps the signal fresh
  without that cost, and `workflow_dispatch` triggers it on demand. For a local
  report (including per-PR, before merging):

  ```powershell
  cargo install cargo-llvm-cov
  cd src-tauri
  cargo llvm-cov          # per-function table; add --html for a browsable report
  ```

  `cargo llvm-cov --html` writes an HTML report to
  `src-tauri/target/llvm-cov/html/index.html`.
