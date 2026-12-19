# Contributing to VIceBench

Thanks for considering it — bug reports, native-call corrections, and small
PRs are all genuinely useful here.

## Ways to help

- **Bug reports.** Open an issue. Include what you expected, what happened,
  and the toast/warning text if VIceBench showed one — it's usually specific
  about what went wrong. Even better, attach the exported error log
  (**App settings → Error log → Export…**): every warning, error and panic the
  app hit lands in it. If it's about a benchmark run, mention your runner
  (VODKA, larp-more-better, or LARPCity) and game version; frame-time capture
  depends on both.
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

There are `#[cfg(test)]` unit tests in the Rust backend — window_util,
settings_ini, presentmon, app, input_macro, run_record, ab_test, error_log,
registry_update, launch, settings_apply and the vendored settings registries —
and `cargo test` from `src-tauri/` runs them (currently 419 unit tests, plus
2 ignored and a 3-test end-to-end rehearsal). What they can't cover is the
hardware-in-the-loop side: this is a
Windows app that talks to real hardware and a real game process, which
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
5. Open the PR against `main` and describe what changed and why; link an
   issue if there is one.

## License

VIceBench is GPL-3.0-or-later (see `LICENSE`). By submitting a change, you're
agreeing it's contributed under the same license.
