# Changelog

All notable changes to ViceBench are documented here, newest first. The
format loosely follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/);
every release is tagged `vX.Y.Z` and published on
[GitHub Releases](https://github.com/KelboLive/ViceBench/releases).

## [Unreleased]

Work since v0.2.0, not yet in a release.

### Added

- **larp-more-better** as a third benchmark runner, alongside VODKA and
  LARPCity. Auto-detection checks VODKA first, then larp-more-better before
  LARPCity — the two share `bin\larp.exe` as a root marker, and
  larp-more-better's marker is the stricter of the two (it also requires
  `bin\settings-template.ini`, which LARPCity never ships), so an
  larp-more-better folder is never mistaken for LARPCity's.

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
- **LARPCity support** — ViceBench now runs against both compatibility layers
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
  finds GTA VI's game folder and installs either `.asi` straight from the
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
