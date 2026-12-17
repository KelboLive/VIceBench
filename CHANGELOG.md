# Changelog

All notable changes to VIceBench are documented here, newest first. The
format loosely follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/);
every release is tagged `vX.Y.Z` and published on
[GitHub Releases](https://github.com/KelboLive/VIceBench/releases).

## [Unreleased]

The VIceBench rebrand, plus two headline features — **A/B testing** and
**HUD overlay customization** — and a quality pass that grew the test
harness and put CI gates behind it.

### Added

- **A/B testing** — pit two builds against each other with persisted
  sessions, capture-time fairness (both sides measured in the same window
  so neither drifts), and a verdict card that names the winning build and
  the margin, down to "insufficient data" when there isn't enough to call.
- **HUD overlay customization** — choose the screen corner, opacity,
  scale, and which tiles appear (and in what order) from App settings.
- **HUD toggle hotkey** — a configurable global key shows/hides the
  overlay from anywhere, without switching focus; the press is swallowed,
  so it never lands in a scene recording. Off by default — pick a key the
  title's own F9/F10 overlays don't use.
- **A RAM tile in the HUD** — system memory joins the live overlay.
- **Topbar layer switcher** — a compact picker in the glass top bar switches
  the compatibility layer (Auto-detect, VODKA, larp-more-better, LARPCity)
  from any tab, without opening App settings; it stays inert while a
  benchmark or replay is running.

### Fixed

- Scene playback is panic-free: a failed vehicle spawn surfaces as an
  error, and degenerate timing can't crash the run.
- A plugin-command timeout now says whether the plugin never loaded or
  loaded but got stuck, so a hang is diagnosable instead of silent.
- Auto-confirming a checkpointed start waits a settle window before the
  run begins, so the first samples aren't taken mid-teleport.
- The Scenes tab tells you how to open the trainer's menu when staging a
  scene by hand.
- The frame-source label no longer mislabels where frame time comes from.
- The settings search field keeps its icon clearance on wide screens: the
  ≥1500px scale pass no longer clobbers the input's left padding, so the
  magnifier stops sitting under the placeholder.

### Changed

- Renamed and rebranded to **VIceBench**: the new name runs through the
  app, README, and docs, with a bold VI masthead and a matching
  social-preview banner.
- The test harness grew well past 200 assertions: shared vectors now pin
  the Rust↔TS verdict and wire shapes so a rename can't drift silently,
  frontend pure logic is covered, and CI gates on fmt, clippy, and tests.
- Screenshot tooling lives in the repo (`tools/`): every committed image
  regenerates from a clean clone with one `npm install`, so assets never
  depend on temp-dir leftovers.
- Production code can no longer `unwrap()`: a crate-level lint turns any
  future unwrap outside a test module into a compile error, so a panic
  can't reach users.
- Demo mode can't drift from the backend: the runner options, settings
  registries, and command guards the fake backend serves are pinned to the
  real ones by shared vectors.
- The A/B testing tab speaks plain language: **Options**, **Baseline**,
  and **Runs each** replace the experimental-design jargon (arms, control
  arm, axis, repetitions) across the form, tables, and error messages.
- The copy jokes about the target: **'coming soon'** and "the game that
  keeps getting 'next year'" replace "the game" across UI strings, error
  toasts, the settings registry, README, and repo description — alluding to
  the forever-delayed blockbuster without naming it.
- The social card's tagline names the work plainly: scripted benchmarking
  for **custom runners**, with the layers listed after the dash.
- The Game settings restart banner names the process plainly — a **Runner**
  restart — so the joke stand-in doesn't read like "a restart that's
  coming soon".

## [0.3.1] - 2026-12-17

A polish release: **Import Scene**, plus a full audit pass over the backend,
frontend, and docs — everything tightened up, no new engines.

### Added

- **Import Scene…** on the Scenes tab: drop in a `.vmacro.json` someone shared
  and it's validated and ready to replay — no recording needed.

### Fixed

- A suite run tracks its scenes by name, so refreshing the scene list mid-suite
  can't re-sort the queue and run the wrong scene; a scene deleted mid-suite is
  skipped with a notice instead of stalling the batch.
- Plugin commands are serialized: a weapon capture racing a checkpoint teleport
  used to interleave their command files; they now run one at a time.
- Saving app settings reports failures instead of silently dropping them, and a
  corrupt config file is flagged on load instead of silently resetting to
  defaults.
- Deleting a run asks for confirmation and reports when it's done.
- The Scenes tab's capture buttons (position/weapon/vehicle) and state saves
  report failures instead of failing silently.
- Copy in History actually copies to the clipboard and says so.
- Editing a setting and clicking away no longer loses the edit.
- Game settings search is case-insensitive.
- CSV exports include the extra hitch total.
- Recorded macro timestamps sort chronologically.

### Changed

- Docs corrected to match what ships: the run-folder privacy note names the one
  path it can carry; the vehicle catalog is described as 25 verified model keys
  out of 361 names (not "no manual spawn needed"); the Kerosene proposal
  reflects that scene landing verification ships through ViceBenchNatives.
- App and docs copy refers to the target game generically instead of by name.

## [0.3.0] - 2026-12-17

### Added

- **larp-more-better** as a third benchmark runner, alongside VODKA and
  LARPCity. Auto-detection checks VODKA first, then larp-more-better before
  LARPCity — the two share `bin\larp.exe` as a root marker, and
  larp-more-better's marker is the stricter of the two (it also requires
  `bin\settings-template.ini`, which LARPCity never ships), so an
  larp-more-better folder is never mistaken for LARPCity's.
- **Built-in demo mode** — open the frontend dev server with `?demo=1` and the
  whole UI runs against a self-contained fake backend (no game, no Rust
  process, seeded reproducible data), so you can preview it, take screenshots,
  or UI-test it without launching the game.

### Fixed

- Compare now warns when the checked runs disagree on scene, settings, build,
  hardware, or driver version, and History aggregates repeated runs of the
  same scene (median + spread) so one noisy run doesn't mislead.
- Launch summaries are recorded for every run: VODKA's from its
  `launcher-config.json` (console, resolution, DLSS, ray tracing); the other
  layers' — and VODKA's when that config is missing or holds nothing
  recognizable — from the resolved `settings.ini` (its path plus how many
  settings it holds).
- Scenes can name their starting vehicle instead of capturing one: the scene
  stores only the name, and the backend re-resolves it to its 64-bit model key
  at apply time. The key crosses the wire as a decimal string, so it survives
  JavaScript untouched.
- Scene setup is verified before the run starts — the player's position is read
  back after the teleport — and a scene whose vehicle can't be spawned says so
  explicitly instead of silently skipping it.

### Changed

- Docs note that a scene's vehicle spawns beside the player, not seated.

## [0.2.0] - 2026-12-17

The Tauri GUI rebuild: the old egui UI is gone, replaced by a native window
hosting a React/Tailwind frontend, with the same Rust backend — telemetry,
scripted scenes, history — wired to the new UI.

### Added

- **New interface** — five tabs (Dashboard, Scenes, History, Game settings,
  App settings) plus a separate always-on-top HUD window with live stats
  during a run, in a neon-dark Vice City look.
- **LARPCity support** — VIceBench now runs against both compatibility layers
  (VODKA and LARPCity). Auto-detect picks whichever folder it finds (VODKA
  checked first); you can pin either one in App settings.
- **Frame-time analysis** — live frame-time graph with a hitch timeline,
  sparklines on every stat tile, and per-run graphs in History.
- **Scene templates and suite runner** — built-in templates for the three
  reference scenes (Fast Highway Driving, Mayhem, Crowded City Walkthrough)
  guide recording, and the suite runner plays them back to back.
- **settings.ini editor** — mirrors the layers' real option registries, with
  dropdowns that write the raw tokens the game expects.
- **Windows installers** — first release to ship the app itself (MSI + NSIS
  setup), built in CI from this repo.
- **One-click companion plugin install** — App settings → Companion plugins
  finds the game folder and installs either `.asi` straight from the
  latest release, filling in the matching Paths field on the way.
- **Quick start guide** (`docs/quickstart.md`) and **CONTRIBUTING.md**.

### Fixed

- The CI Windows build — the app itself now builds and ships on real Windows.
- The hero GIF's aspect ratio, so it renders correctly on GitHub.

### Changed

- The topbar carries the VI-shield logo with a silhouette-tracing glow.
- The benchmark guide points at the one-click plugin install first.

## [0.1.0] - 2026-12-16

Initial release: the benchmark app for VODKA (egui-era interface), with the
two optional companion plugins (`ViceBenchNatives.asi`,
`ViceBenchControl.asi`) built in CI and attached to the release.
