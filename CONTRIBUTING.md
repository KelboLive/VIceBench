# Contributing to VIceBench

Thanks for considering it — bug reports, native-call corrections, and small
PRs are all genuinely useful here.

## Ways to help

- **Bug reports.** In VIceBench, use **App settings → Troubleshooting → Make a
  report**, then [open an issue](https://github.com/KelboLive/VIceBench/issues/new/choose)
  and paste it in. The report has your versions, your layer, a check of your setup
  and the last errors, with your name taken out. Say what you did and what you
  expected instead.
- **Confirming or correcting a native call.** `vicehook-plugin/README.md`
  flags which calls are confirmed working in-game versus an educated guess.
  If you've tested one yourself, a PR (or even just an issue) updating that
  table is genuinely valuable — nobody has access to every build of the game.
- **Code.** See below.
- **Docs.** `docs/` and the per-folder READMEs are fair game too; if
  something was confusing to figure out, it'll confuse the next person.

## Building

**The app** (`cargo tauri build` from `src-tauri/`, Rust 1.88+) only builds
and runs on Windows — it talks to DXGI and other Win32 APIs directly, so
there's no Linux/macOS target. There's no root `Cargo.toml`, so every cargo
command runs from `src-tauri/`. The frontend (`frontend/`, React +
Tailwind) is built separately — run `npm ci && npm run build` in `frontend/`
before `cargo tauri build`, since Tauri bundles whatever is already in
`frontend/dist` (CI does this automatically). Node/npm are required; if
`cargo check` complains about a missing `frontend/dist`, that build is the
fix. For development, `cargo tauri dev` runs the app with the Vite dev
server (it starts the dev server for you via `beforeDevCommand`). If you're on another OS and just want a quick sanity
check that your change compiles before opening a PR, `cargo check --target
x86_64-pc-windows-gnu` from `src-tauri/` (after `rustup target add
x86_64-pc-windows-gnu`) type-checks against the real Windows API surface
without needing Windows itself — it won't catch everything a full build
would, but it's close.

**The two companion plugins** (`vicehook-plugin/`, `kerosene-addon/`) are
separate C++ builds — see each folder's own README. Both need headers from
an [ACDevkit/kerosene](https://github.com/ACDevkit/kerosene) checkout (set
`VICEHOOK_SDK` / `KEROSENE_INCLUDE` and run `build.bat`); CI builds them the
same way on every push, so if your change builds there, it'll build for
anyone else too. You don't need a C++ toolchain at all just to use the
plugins — every [release](https://github.com/KelboLive/VIceBench/releases)
ships prebuilt `.asi` downloads.

**The repo's public face** is checked on every push:
`.github/workflows/repo-meta.yml` runs `tools/check-repo-description.mjs`,
which fails if the GitHub About description drifts from
`tools/repo-description.txt` or if `README.md` references a file that doesn't
exist. If you change the description on github.com, update that file in the
same change (or edit the file and run
`node tools/check-repo-description.mjs --fix` to push it to GitHub).

`cargo test` from `src-tauri/` runs the Rust tests (currently 968 unit tests,
plus 3 ignored and a 3-test end-to-end rehearsal), and `npm test` from
`frontend/` those of the interface. What they can't cover is the
hardware-in-the-loop side: this is a Windows app that talks to real hardware and a real game process, which
doesn't lend itself to unit tests. A PR that touches benchmark capture, the
input macro recorder, or either plugin is easiest to review with a short
note on how you tested it (even "ran a 30s scene before/after, numbers
matched").

## Making a change

1. Fork, branch off `main`, make the change.
2. Keep it scoped — a PR that fixes one bug or adds one small thing is much
   easier to review (and merge) than one that also reformats unrelated code.
3. If you remove something that looks unused, either delete it outright or
   leave a short comment on why it's kept (`#[allow(dead_code)]` plus a
   one-line reason) — don't just silence the warning. That's the standard
   this codebase already tries to hold itself to.
4. User-facing text (toasts, warnings, labels) should read like a settings
   panel, not an internals dump — say what happened and what to do about
   it, not which file or struct was involved.
5. Run the full gate before committing — `node tools/gate.mjs` from the repo
   root (what it runs, and why, is in `tools/README.md`'s "The full gate"
   section). A green local run means the CI build's checks pass too, short of
   the rehearsal harness, which needs a built exe and runs CI-only.
6. Open the PR against `main` and describe what changed and why; link an
   issue if there is one.

## Cutting a release

Releases are annotated tags (`vX.Y.Z`) published on
[GitHub Releases](https://github.com/KelboLive/VIceBench/releases); publishing
a release triggers CI to build the Windows installers and both companion
plugins and attach them to the release. The checklist below is the standard for
**every** release — the docs sweep and the screenshot refresh are not optional.
UI text, card layouts, and hard-coded counts drift silently between releases,
and the screenshots are the first thing a new user sees.

1. **Gates green.** Run `node tools/gate.mjs` from the repo root — one command,
   fail-fast, the core checks CI runs: cargo fmt/clippy/test + the stub-layer
   crate's own tests from `src-tauri/`,
   `npx tsc -b` + lint + test from `frontend/`, and the root tooling checks
   (gen-api drift + regression tests, the path-filter checker's regression
   test, the capture-scripts regression test, and the four workflow-lint
   checkers). A green local run means the CI build's checks pass too, short of
   the rehearsal harness, which needs a built exe and runs CI-only. (The
   individual commands live in `tools/README.md`'s "The full
   gate" section.)
2. **Pick the version.** Minor bump for new features, patch for fixes only.
3. **Bump all six version spots**: `node tools/bump-version.mjs X.Y.Z` (the
   `version-sync` CI job enforces the six spots stay in sync; the script
   verifies them itself after writing).
4. **Write the CHANGELOG entry** — `## [X.Y.Z] - YYYY-MM-DD` with a
   one-paragraph summary plus Added / Fixed / Changed, matching the house
   style of the existing entries. The CHANGELOG is written at release time,
   not during incremental work.
5. **Docs sweep.** Audit `README.md`, `docs/quickstart.md`, `docs/benchmark.md`,
   `CONTRIBUTING.md`, and `tools/README.md` against the release's commits. The
   README says what VIceBench is and stays short; how things work goes in
   `docs/benchmark.md`, once. Then
   update feature descriptions, screenshot captions, settings-card names, and
   any hard-coded counts (command counts, test counts) that have drifted. If
   the release changes what the app is, update the repo's About description
   too: edit `tools/repo-description.txt`, run
   `node tools/check-repo-description.mjs --fix`, and commit the file — the
   every-push `repo-meta` check fails otherwise.
6. **Refresh the screenshots.** Regenerate every shot under
   `assets/screenshots/` against the current UI: `npm install` in `tools/`,
   `npm run dev` in `frontend/`, then `node tools/capture.mjs` plus the
   recapture scripts (see [tools/README.md](tools/README.md) for the full
   workflow). If the tagline or branding changed, re-run `capture-social.mjs`
   and re-upload the GitHub social preview (Settings → General → Social
   preview) — that upload is manual.
7. **Commit, tag, publish.** Commit the version bump, CHANGELOG, docs, and
   refreshed screenshots; push `main`; create and push the annotated tag
   `vX.Y.Z`; then publish the GitHub release — CI builds and attaches the
   installers and plugin downloads to it. If the attach fails, the release
   body gets marked automatically; the fix lives in
   `.github/workflows/build-app.yml`.
8. **Back it up.** When CI has attached everything, run the backup below, so that
   the installers are in it too.

## The backup

GitHub isn't the only place VIceBench lives. **Everything pushed here is also kept
in a full copy on a maintainer's own computer**, so the project carries on if the
page ever goes down. That's a rule, for people and for coding agents alike:

- After a push, a merge or a release, run

  ```
  node tools/backup.mjs <backup folder>
  ```

  or be sure that the scheduled one does it.
- It isn't done until it says `Backed up to`. If it doesn't, say so.
- Never prune, clean up or rewrite the backup. The script only adds: what's deleted
  or rewritten on GitHub stays in it.
- Nothing secret goes in it. Signing keys and tokens are kept elsewhere, and they
  need a safe copy of their own.

What it holds, and how to bring the project back from it, is at the top of
[`tools/backup.mjs`](tools/backup.mjs).

## License

VIceBench is GPL-3.0-or-later (see `LICENSE`). By submitting a change, you're
agreeing it's contributed under the same license.
