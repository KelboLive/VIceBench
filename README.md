# ViceBench

A standalone performance-benchmark companion for VODKA, a community Xbox Series
compatibility layer for running GTA VI's story mode. ViceBench
drives a scripted, repeatable scene — the same driving/walking/fighting input, replayed
with identical timing every time — while it captures CPU, GPU VRAM, system memory, frame
time and stutter data, so two runs (different hardware, different builds, different
settings) can actually be compared like for like instead of eyeballed.

It's a plain native GUI (no browser/webview), written in Rust with [egui](https://github.com/emilk/egui).

## Why a scripted replay instead of "just play and watch the numbers"

Frame time and stutter are extremely sensitive to exactly what's on screen — how much
traffic, which direction the camera's facing, whether a cutscene just loaded. Two runs
that aren't driving the same route, at the same speed, past the same NPCs, aren't
comparable no matter how carefully the hardware is held constant. ViceBench records real
keyboard/mouse input once, by hand, then replays it frame-for-frame on every later run —
so the *content* stays fixed and only the thing you're actually trying to measure (CPU,
GPU, driver, settings) varies.

## Features

**Recording and replay**
- Record a scene by playing it once; every key press, mouse move and click is captured
  with its timing and replayed exactly the same way later.
- A global hotkey starts/stops recording without needing this window focused, so you can
  record from inside the game.
- Mid-recording idle trimming: collapse a long pause with no new input (e.g. time spent
  navigating a trainer's menu) out of the recording, without touching genuine quiet
  stretches of driving.
- Loop a scene to fill a target benchmark duration, so one short recording can still
  produce a long, statistically useful run.
- Byte-identical scene verification via a content hash, so a scene shared by one
  contributor plays back identically for everyone else.

**Capturing starting state automatically (optional, see Companion plugins below)**
- Capture position, the currently-equipped weapon, and a vehicle spawned through
  Kerosene's own Vehicle Spawner, plus weather and wanted level — then have all of it
  reapplied automatically before every later run of that scene, instead of a manual
  "are you in position?" confirmation or redoing trainer setup by hand each time.
- God mode is a plain checkbox (it can't be read back from the game, so it can only ever
  be set, never captured).
- Works without either plugin too — stage a scene by hand via your trainer's own menu
  during recording instead, and it's just more recorded input.

**Benchmarking**
- CPU, GPU VRAM, system memory, frame time and stutter capture via PresentMon.
- Configurable hitch detection (a floor in ms, and a multiplier over the recent average).
- A live, small, always-on-top HUD window with the numbers that matter mid-run, so you
  don't have to alt-tab out of the game to check progress.
- Run the whole bundled reference suite — every reference scene, back to back — in one
  click.

**Run history and comparison**
- Every run is saved with its build identity (a content hash of the engine binary, so you
  always know exactly which build a result came from, plus a `git shortlog` of what
  changed between two builds), driver version, scene, and full sample data.
- Compare any two runs side by side, with time-series and frame-time-distribution
  (histogram) views.
- A settings-parity warning flags when the two runs being compared had different
  settings.ini values, so an unfair comparison doesn't get mistaken for a fair one.
- A scene-macro-hash mismatch warning flags when the two runs weren't actually driving the
  same recorded input.
- Repeat a past run (same scene, duration, build/driver tags) in one click.
- Bulk import/export of run history as CSV, for sharing results or analyzing them
  elsewhere.

**Settings.ini editor**
- Every option VODKA's engine actually understands, grouped, with its real description, a
  dropdown of only the values it accepts, and a badge when a change needs a restart —
  nothing here is guessed or hand-documented twice; see
  [Vendored code](#vendored-code) below for how this stays accurate without a live
  dependency on the main VODKA repo.

**Scene packs**
- Ship premade, reference benchmark scenes with a build so people can run a standard
  comparison without recording anything themselves — installed alongside your own custom
  scenes, never overwriting them.

## Companion plugins (optional)

ViceBench works fully without either of these — they only add the automatic
"capture starting state, reapply it on every later run" feature described above. Both
talk to ViceBench over a small JSON file-based protocol; neither is a Cargo dependency of
the Rust app, and both are built completely separately (they compile into the game
process, ViceBench doesn't).

- **[`vicehook-plugin/`](vicehook-plugin/)** — `ViceBenchNatives`, a standalone
  [ViceHook](https://github.com/ACDevkit/Kerosene) plugin. Calls GTA VI's own script
  natives directly by hash id (the same mechanism Script Hook V uses for GTA V) — no
  memory offsets, no dependency on Kerosene. Handles teleport, weather, wanted level,
  reading/re-equipping the currently-held weapon, and god mode.
- **[`kerosene-addon/`](kerosene-addon/)** — `ViceBenchControl`, a small
  [Kerosene](https://github.com/ACDevkit/Kerosene) addon (built against its public,
  documented addon API only). Handles the one thing that genuinely needs Kerosene rather
  than a bare native call: turning a vehicle you spawned with Kerosene's own Vehicle
  Spawner into something ViceBench can capture and later respawn by itself.

See each folder's own README for exactly what's implemented, build instructions, and —
important for anything calling an undocumented game native — which calls are confirmed
working in-game versus an educated guess worth testing once yourself before trusting it
in a recorded scene.

Don't want a C++ toolchain just for two optional `.asi` files? Every
[release](https://github.com/KelboLive/ViceBench/releases) has both prebuilt and attached
as downloads — CI builds them from source on every release (see
[`.github/workflows/build-plugins.yml`](.github/workflows/build-plugins.yml)), so what you
download is exactly what's in this repo.

## Getting started

1. `cargo build --release` (Rust 1.88+). The binary is `vicebench`.
2. Run it once; point **App settings → VODKA folder** at your VODKA install so it can
   find `launcher-config.json` and `settings.ini` automatically.
3. Record a scene on the **Scenes** tab, or install the bundled reference pack if this
   build ships one.
4. Set a benchmark duration and hit Start on the **Dashboard** tab.
5. Compare runs on the **History** tab.

Building either companion plugin is a separate, later step — see their own READMEs.

## Documentation

- [`docs/benchmark.md`](docs/benchmark.md) — the full user-facing walkthrough: recording,
  running, reading a comparison, the live HUD, trimming pauses, bulk import/export,
  verifying a comparison is fair, and the companion plugins' automatic scene setup.
- [`docs/scene-pack.md`](docs/scene-pack.md) — building and sharing a reference scene
  pack.
- [`docs/kerosene-integration-proposal.md`](docs/kerosene-integration-proposal.md) — the
  design history behind the companion plugins: what was tried, what turned out to be
  unnecessary, and what's still an open proposal upstream.

## Vendored code

`src/vendor/settings_registry.rs` is a manually-synced, point-in-time copy of VODKA's own
`crates/larp-game/src/settings.rs` — the registry of every settings.ini option the engine
understands, including internal detail about exactly where each setting lives in the
game's own settings memory block. It's included so the settings.ini editor keeps working
with zero build dependency on the rest of VODKA's engine tree, at the cost of needing a
manual re-copy if VODKA's own registry changes. See that file's own header before relying
on it being current.

## Contributing

Bug reports, native-call corrections, and small PRs are welcome — see
[CONTRIBUTING.md](CONTRIBUTING.md).

## License

GPL-3.0-or-later — see [LICENSE](LICENSE).
