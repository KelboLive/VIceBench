# Benchmarking any layer: the plan

> **Kept as history.** All of it is built, and since then VODKA became VODKA Continued and Darner was built in.
> For how layers work today, see [Describing another layer](benchmark.md#describing-another-layer-in-layersjson).
> The "untracked" design notes it mentions were never published.

A roadmap for making VIceBench benchmark **any port / compatibility layer that
runs the game**, instead of a hard-coded set — and for folding in the ideas
worth borrowing from [VIrage](https://github.com/VIrage-bench/VIrage), a
port-agnostic benchmark harness for the same title.

## Status

- **Phase 1 — shipped** (PRs #4–#8): the closed `Runner` enum is replaced by a
  `LayerId` registry plus per-layer descriptors; the three built-ins behave
  exactly as before.
- **Phase 1b — shipped**: the layer set is data-driven too — a bundled
  `src-tauri/layers.json` plus an optional `layers.json` next to the exe load
  runtime `LayerDescriptor`s for layers beyond the three built-ins, with a
  `Generic` settings layout (`<root>\settings.ini`) for shapes the app doesn't
  know. A layer with no settings registry gets a raw `settings.ini` editor in
  Game settings (byte-for-byte atomic save) and the upstream registry check
  starts from an empty baseline when no vendored registry exists.
- **Phase 2 — shipped** (PR #11): scene-setup dependencies are flagged upfront.
  The two-swappable-providers premise below didn't match the code —
  VIceBenchNatives is already the trainer-free path, and the Kerosene addon is
  complementary, not interchangeable — so Phase 2 landed as the concrete
  dependency the app enforces: a scene carrying a vehicle with no Kerosene
  addon folder configured is flagged in the Scenes tab before a run, instead of
  failing at checkpoint-apply time. `docs/port-agnostic-phase2-design.md`
  (untracked) carries the premise correction and the deferred `SceneProvider`
  trait.
- **Phase 3 — shipped** (PR #9): the trainer-free route path landed — scout mode
  (waypoint sampling, route format, compiler), the closed-loop drive, route
  sources (bundled pack + waypoint generator), and the run matrix + unattended
  suite orchestration. `docs/port-agnostic-phase3-design.md` (untracked) carries
  the detail and records where the implementation deviated from it.
- **Phase 4 — shipped** (reproducibility discipline): scene fingerprinting
  (`Macro::scene_fingerprint`, a blake3 over input + route + start state, kept
  separate from `content_hash`) as the comparability gate, contaminated-run
  detection from background load (a self-throttling sampler, VIceBench and the
  game excluded from the sum, a `contaminated` flag that drops a run from A/B,
  drift and repeatability comparisons), and per-pass measurement windows (the
  sample series split into four timestamp-quartile segments with per-segment
  stats, computed on demand). `docs/port-agnostic-phase4b-design.md` (untracked)
  carries the detail.
- **Phase 5 — shipped** (collector contract, optional): a third-party probe
  writes `metrics/*.jsonl` (one `{metric, value, qpc_ns}` object per line) into a
  staging directory created at run start, validated on read (malformed lines are
  skipped, not fatal, and counted), merged into the run folder at save, and
  surfaced per metric in the run detail. `docs/port-agnostic-phase5-design.md`
  (untracked) carries the detail.

## Goal

Invert the current relationship between VIceBench and the game's layers:

- **Originally:** VIceBench knew three specific layers (VODKA, larp-more-better,
  LARPCity) and its scene setup rode Kerosene specifically. Adding a layer
  meant editing code in several places.
- **Aim:** the **measurement core is the product**; the layer and the scene
  setup are pluggable details. A new port should work by describing it, not by
  patching VIceBench.

## What is already port-agnostic

The measurement core does not care which port runs the game. These modules are
the foundation to build on and should not change:

- `presentmon.rs` — frame timing from DXGI `Present` / `Present1` on the swap
  chain, whatever presents the frames.
- `metrics.rs`, `hardware.rs`, `dxgi_vram.rs`, `wmi.rs` — counters and the
  hardware snapshot recorded with every run.
- `input_macro.rs` — timed WASD / arrow replay. It needs **no trainer and no
  script hook**, so it already works on any port.
- `run_record.rs`, `ab_test.rs`, `watch.rs`, `repeatability.rs` — the run
  store and the analysis built on it.

## What is coupled today

1. **Layer data lives in `runner.rs` for the built-ins and `runtime_registry.rs`
   for data layers** (Phases 1 and 1b shipped). The closed `Runner` enum is
   gone — replaced by a `LayerId` registry (`LAYERS`) plus per-layer
   `LayerDescriptor`s, and any additional layer is loaded at startup from
   `layers.json` (bundled in the binary, or an override next to the exe) into
   runtime descriptors. The built-in descriptors still carry vendored settings
   registries (`vendor/*_registry.rs`) and registry-update sources; a runtime
   layer has no vendored registry, so its settings surface falls back to the
   raw `settings.ini` editor until an upstream registry is applied. The
   measurement core is already layer-agnostic, so a runtime layer benchmarks
   with its descriptor alone.

2. **Kerosene-tied scene setup.**
   - `weapon_catalog.rs` embeds Kerosene's `data/weapons.txt` verbatim.
   - `kerosene_addon_plugin.rs` rides Kerosene's Vehicle Spawner for vehicle
     capture / respawn.
   - `kerosene_install.rs` one-click-installs Kerosene.
   Scene capture and respawn assume Kerosene is loaded. A port without
   Kerosene cannot capture vehicles or arm weapon variants.

3. **Layer-specific caption and contract probes** (`window_util.rs`,
   `contract_check.rs`) — resolved. Caption parsing takes the marker as a
   parameter and the contract check reads the `LayerDescriptor`; neither
   branches on layer identity, so a new layer's marker and settings layout
   come from its descriptor with no new probe code.

## VIrage's reference approach

VIrage is port-agnostic by construction, and it is the closest existing work to
the direction here:

- It **enumerates no ports**. It loads `virage.dll` into *any* port that runs
  the game's Xbox 1.0.2.1 files — via the port's DLL-load environment variable
  (`VICTORY_LOAD_DLLS`, `KELVAROQ_LOAD_DLLS`, or `--load-dlls-env`), via
  `--mods-dir`, or by bringing the DLL into the process itself.
- **Measurement is the core:** `frames.csv`, `presents.csv`, per-pass QPC
  windows, quarter phases. The camera/route control is a detail on top.
- **No save:** every run starts a new game; `virage.dll` skips the startup
  screens and prologue in memory and keeps the game from writing saves.
- **Extensible probes:** a collector is any program, in any language, writing
  `metrics/<name>.jsonl` (`metric`, `value`, `qpc_ns`) into the run's metrics
  directory. Probes have no dependency on the title, save, launcher or track.
- **Reproducibility gate:** compare runs only when `track.sha256` matches;
  `contaminated` marks a run with excessive background load; failed runs keep
  the passes that finished.
- **Caveat:** VIrage says *"do not load another script hook or trainer in the
  same run."* Its DLL and a Kerosene-style trainer are both in-process hooks,
  so they conflict. Any VIrage interop has to respect that.

## Proposed decoupling, in phases

Each phase is independently useful and keeps the three built-in layers working.

**Phase 1 — Open the layer abstraction.** Replace the closed `Runner` enum with
a *layer descriptor*: each layer supplies (a) install-folder detection,
(b) a settings registry or "none", (c) a caption marker, (d) contract-probe
rules. Ship VODKA / larp-more-better / LARPCity as three built-in descriptors,
but make the set extensible — a descriptor file, or a "generic" descriptor that
needs only the game folder and a caption marker. This removes "add a layer =
edit the enum." The three built-ins must behave exactly as they do now.

**Phase 2 — Scene-setup dependencies, flagged where they bite.** The original
plan here — two swappable `SceneProvider`s (Kerosene vs trainer-free) — didn't
match the code: VIceBenchNatives is already the trainer-free path (standalone
ViceHook plugin), and the Kerosene addon is complementary (vehicle capture /
respawn only). They compose in a fixed order at checkpoint apply, not
interchangeably, so a trait with one composition would be speculative — it stays
deferred (`docs/tradeoffs.md`). What landed instead is the one setup dependency
the app actually enforces: spawning a scene's vehicle needs the Kerosene addon
folder. The scene row carries that fact (`vehicle_needs_kerosene`) and the
Scenes tab flags it before a run, rather than letting the vehicle step fail at
checkpoint-apply time. Declared `requires_mods` stays informational — author
intent like riot mode can't be enforced and would false-alarm.

**Phase 3 — A Kerosene-free scene / route path.** This is where the paused
freecam work lands, re-scoped: an open-loop route compiler feeding timed input
replay through `input_macro.rs`, with **no trainer**. That is the VIrage-style
"camera/route without a trainer" path, minus VIrage's DLL — so there is no
trainer conflict and it works on any port. VIrage's authoring tooling is worth
borrowing here: a scout mode that marks positions and records a camera path,
then a cleaner that smooths the recording into a replayable route (its
`path_tool.py` `walk` / `fly` smoothing is a good model).

**Phase 4 — Reproducibility discipline from VIrage.** Add scene / track
fingerprinting (a SHA-256 over the scene's route + start state) as the
comparability gate, contaminated-run detection from background load, and
per-pass measurement windows. This strengthens the existing regression watch
and noise-band work rather than replacing it.

**Phase 5 — Collector contract (optional).** Adopt VIrage's `metrics/*.jsonl`
contract so a third-party probe can attach to a run without touching VIceBench
code: one JSON object per line, a producer-defined metric name, a finite value,
and monotonic nanosecond timestamps.

## Tradeoffs to accept

- **Port-agnostic scene setup loses Kerosene conveniences** (the Vehicle
  Spawner, the verified weapon catalog) unless a provider supplies them. A
  "generic" layer can measure frames, but it cannot capture vehicles or arm
  variants. That is a real capability difference, not a bug.
- **VIrage-DLL interop conflicts with Kerosene** — both are in-process hooks.
  Pick one per run, or pursue Kerosene compatibility upstream with VIrage.
- **The `Runner` enum is load-bearing** in settings.ini handling, registry
  updates and run records. Phase 1 is a genuine refactor, not a rename; it has
  to keep the three built-ins byte-identical in behaviour.

## Non-goals (for now)

- **Not dropping Kerosene.** It stays the richest scene provider; the goal is
  to make it optional, not gone.
- **Not requiring VIrage's DLL.** VIceBench's input-macro path is already
  trainer-free, so the trainer-free route does not need VIrage's injection.
- **Not changing the measurement core.** PresentMon frame timing is already
  port-agnostic and stays as it is.

## Relationship to the existing docs

- `docs/port-agnostic-phase1a-handoff.md` / `docs/port-agnostic-phase1b-handoff.md`
  (untracked) — the Phase 1 handoffs behind the descriptor refactor.
- `docs/kerosene-integration-proposal.md` — the design history behind the
  companion plugins; Kerosene remains one scene provider under this plan.
- `docs/tradeoffs.md` — deliberate design decisions; the phase-1 refactor must
  respect them (single AppState snapshot, single global lock).
- `docs/rehearsal.md` — the contract-drift rehearsal harness; phase 1's layer
  descriptors should keep the contracts the rehearsal checks.