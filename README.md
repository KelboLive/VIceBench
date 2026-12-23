# VIceBench

<p align="center">
  <img src="assets/hero.gif" alt="VIceBench animated emblem" width="235" height="234">
</p>

A standalone performance-benchmark companion for the community Xbox Series
compatibility layers that run the game that keeps getting 'next year' —
**VODKA**, **larp-more-better**, and **LARPCity** built in, plus any additional
layer described by data. VIceBench drives a scripted, repeatable scene — the same
driving/walking/fighting input, replayed with identical timing every time —
while it captures CPU, GPU VRAM, system memory, frame time and stutter data,
so two runs (different hardware, different builds, different settings) can
actually be compared like for like instead of eyeballed.

Which layer is benchmarked is picked automatically: whichever layer's install
folder is found first wins (VODKA checked first, so an existing VODKA setup
keeps working untouched), and a manual pick — in **App settings → Runner**
or the top-bar layer picker — always wins and is remembered. The layer set is
open: the three built-ins are compiled-in descriptors in the `LayerId`
registry (`src-tauri/src/runner.rs`), and any other layer is loaded at startup
from `layers.json` — bundled in the app or dropped next to the exe to replace
the bundled list. An entry describes where it installs, where its `settings.ini`
lives, which process runs the title, what its window caption's stats marker
looks like, and its optional upstream registry source, so the rest of the app
never branches on the layer by name and a new port is described by data
instead of patched into code. A layer that ships no settings registry still
gets a raw `settings.ini` editor in **Game settings**.

It's a [Tauri v2](https://v2.tauri.app/) app: the benchmark engine and all
capture logic are Rust (`src-tauri/`, Tauri 2.13), and the UI is React 19.3 +
Tailwind 4.3 (built with Vite 8.4, in `frontend/`) rendered in the system
webview. One resizable window (1180×760, minimum 900×600), six tabs —
Dashboard, Scenes, History, A/B testing, Game settings, App settings. No egui
anywhere.

## Screenshots

![Dashboard](assets/screenshots/dashboard.png)
*Dashboard — the hero band leads with live avg FPS, 1%/0.1% low, frame time and hitches; below it the scene picker, run controls (including the Run Matrix weather × repetition queue), live stat tiles, and the detection/runner metabar. A left icon rail switches views.*

![Scenes](assets/screenshots/scenes.png)
*Scenes — three equal-weight ways to create a scene: drive or walk it by hand, walk the camera through it (a freecam flythrough), or auto-generate a walkthrough. Each reveals its own steps; recording captures starting state (position, weapon via the verified catalog picker, vehicle, weather). Scout mode marks world-space waypoints while recording, and a scouted scene gets a Drive route button that steers it closed-loop with no trainer.*

![History](assets/screenshots/history.png)
*History — every run newest-first with search and scene/date filters, run-to-run repeatability per scene, a regression watch against pinned baselines, and side-by-side Compare.*

![A/B testing](assets/screenshots/ab-testing.png)
*A/B testing — controlled experiments: pin one scene, compare options (builds, settings, or custom), queue the repetitions with Run N×, and get a noise-band verdict.*

![Game settings](assets/screenshots/game-settings.png)
*Game settings — every option the layer in effect understands, with real descriptions; a layer without a registry gets a raw `settings.ini` editor instead.*

![App settings](assets/screenshots/app-settings.png)
*App settings — daily-use cards: hardware, runner, paths, contract check, companion plugins (with one-click Kerosene install), run defaults, and the HUD overlay; frame-timing tuning collapses under Advanced.*

![HUD](assets/screenshots/hud.png)
*The live HUD — a hero FPS headline over the rolling frametime graph, a stat grid with live 1%/0.1% low, and a Freecam status tile while you author a flythrough; always-on-top, so you never alt-tab out of the game mid-run.*

Every screenshot above was captured with the app's built-in demo mode: run
the frontend dev server (`npm run dev` in `frontend/`) and open
`http://localhost:5173/?demo=1` — the whole UI then runs against a
self-contained fake backend (no game, no Rust process, reproducible seeded
data), so you can preview it, take your own screenshots, or UI-test it
without launching the game.

## Why a scripted replay instead of "just play and watch the numbers"

Frame time and stutter are extremely sensitive to exactly what's on screen — how much
traffic, which direction the camera's facing, whether a cutscene just loaded. Two runs
that aren't driving the same route, at the same speed, past the same NPCs, aren't
comparable no matter how carefully the hardware is held constant. VIceBench records real
keyboard/mouse input once, by hand, then replays it frame-for-frame on every later run —
so the *content* stays fixed and only the thing you're actually trying to measure (CPU,
GPU, driver, settings) varies.

## Features

**Guided setup**
- A **getting-started wizard** — a bounded startup scan finds the game exe,
  then the strip confirms the game folder was found, walks you through
  pointing at your layer, installing the companion plugins, recording or
  installing your first scene, and running your first benchmark — with an
  "N of M done" progress readout. Every step deep-links to the exact card or
  row it needs, and the strip never blocks the app.
- A **contract-drift probe** (App settings → Contract check) — the install
  folder is probed against the pinned layer contracts (process name, caption
  marker, settings.ini location), so a layer that has drifted surfaces as
  visible rows instead of silent misbehaviour.
- Every plain-text "in App settings" reference in the UI is a working
  **deep-link**: it jumps to the App settings tab, scrolls to the card,
  flashes it once, and focuses the row's input.
- A **keyboard shortcuts** button at the bottom of the nav rail (or the `?`
  key, skipped while typing in a field) opens a panel listing every global
  hotkey, grouped into Scene recording, Freecam camera
  path, and HUD overlay — bindings are read live, so a remap in App settings
  shows up immediately.

**Recording and replay**
- Record a scene by playing it once; every key press, mouse move and click is captured
  with its timing and replayed exactly the same way later.
- A global hotkey starts/stops recording (`Insert` by default) without needing this window
  focused, so you can record from inside the game.
- Mid-recording idle trimming: collapse a long pause with no new input (e.g. time spent
  navigating a trainer's menu) out of the recording, without touching genuine quiet
  stretches of driving.
- Loop a scene to fill a target benchmark duration, so one short recording can still
  produce a long, statistically useful run.
- Byte-identical scene verification via a content hash, so a scene shared by one
  contributor plays back identically for everyone else.
- **Import Scene…** drops in a scene file someone shared (`.vmacro.json`) — it's validated
  and ready to replay, no recording needed. **Export** (beside each saved scene) is the
  mirror: it writes the scene's full macro, waypoints, and camera waypoints to the same
  format, round-trip tested (export, then import into a fresh folder, yields an equivalent
  scene with a matching content hash).

**Free camera (flythroughs)**
- **Start Freecam Scene** detaches the rendered camera into a scripted one: fly or walk
  to a spot, then mark it as a camera waypoint with a global hotkey (`Home` by default) —
  no timed input is recorded, just an ordered list of places. The pending scene's card is
  a **waypoint editor**: every stop lists, so you can remove or reorder them, type or nudge
  the last leg's travel time (`PageUp`/`PageDown`), and undo the last stop (`End`) without
  alt-tabbing out. The HUD grows a Freecam tile (`Delete` expands it) showing the stop
  count, the last leg's duration, and the full hotkey legend. Every hotkey is editable in
  App settings.
- On playback the camera glides between the stops with a **configurable ease** — lower is
  smoother but laggier, higher is snappier — paced by the per-leg travel times you set while
  authoring; a per-scene ease override rides along with the saved scene. The world keeps
  simulating throughout (only the player ped is frozen/hidden; AI and traffic are
  untouched). Saved freecam scenes get a **Fly** button on the Scenes tab.
- An in-game toast confirms each action, and an F10 failsafe restores the player if the
  app hangs mid-session.
- **Generate Orbit Here** is a one-click built-in generator: it computes a geometric
  orbit around wherever you're standing (12 stops by default, radius/height/point-count
  overridable) entirely in-app — no manual waypoint capture. A waypoint list can also be
  handed straight to a scene from a script or agent, bypassing the recorder.

**Capturing starting state automatically (optional, see Companion plugins below)**
- Capture position, the currently-equipped weapon, and a vehicle spawned through
  Kerosene's own Vehicle Spawner, plus weather and wanted level — then have all of it
  reapplied automatically before every later run of that scene, instead of a manual
  "are you in position?" confirmation or redoing trainer setup by hand each time.
- A scene that carries a vehicle but has no Kerosene addon folder configured is
  flagged on the Scenes tab before a run — the gap is visible upfront instead of
  failing at checkpoint-apply time; only the vehicle step is affected.
- When a pending scene's vehicle needs Kerosene to spawn and the Requires field
  doesn't already mention it, the card offers a one-click **"Add Kerosene"** suggestion
  so the scene declares its dependency instead of silently failing on a machine without
  the addon.
- A **weapon catalog + picker** on the Scenes tab: type any weapon's name and it's
  resolved against a verified catalog (Kerosene's own list, every row carrying its
  in-game item-catalog hash), so the checkpoint arms the exact weapon you named —
  all 130 weapons resolve, no capture fallback needed.
- God mode is a plain checkbox (it can't be read back from the game, so it can only ever
  be set, never captured).
- Works without either plugin too — stage a scene by hand via your trainer's own menu
  during recording instead, and it's just more recorded input.

**Benchmarking**
- CPU, GPU VRAM, system memory, frame time and stutter capture via system/DXGI
  probes, with optional PresentMon for per-present frame time. CPU and RAM come from
  sysinfo, VRAM from DXGI, and frame time from the game's own window caption by
  default — point VIceBench at Intel's PresentMon if you want true per-present times.
- **NVIDIA GPU telemetry** — utilization %, power draw, core/memory clock speeds, and
  temperature ride along with every sample via NVML (bundled with every NVIDIA
  driver). Each field degrades independently to "n/a" when unavailable rather than
  reporting a misleading zero; the wire shape is vendor-agnostic for a future
  AMD/Intel backend.
- **Auto-detection fills in the boring parts**: the largest-VRAM graphics adapter is
  picked automatically when you have more than one (App settings → Runner), the driver
  version is read from the OS (best-effort, via WMI), and PresentMon is located on its
  own when no path is configured — or let **App settings → Companion plugins**
  download, SHA-256-verify, and install the pinned PresentMon build for you.
- **Run queue** — queue an ordered list of (scene, repetitions) pairs on the Dashboard
  and they run back-to-back unattended, auto-advancing after each save until the
  queue empties or you cancel — an overnight sweep across a driver update, say.
- **Settings sweep** — pick one scene and one setting that applies live, choose a set of
  that setting's values, and VIceBench auto-runs the scene under each one back-to-back
  (applying each value before it starts, the same way the Settings UI does for an
  immediate change). The checked runs land in History and roll up into a shareable
  sweep report sorted by the setting's value — a clean "what does this setting actually
  cost" comparison without hand-editing `settings.ini` between runs.
- **CPU/GPU-bound bottleneck verdict** — each tick is classified CPU-bound or GPU-bound
  on a rolling window (so a single noisy tick can't flip it), giving a spike-resistant
  verdict on what limited the run. It rides the Dashboard stat tiles as a live badge and
  every run's summary; only meaningful when GPU utilization has real data (NVIDIA + NVML
  + a correctly reconciled GPU), and it honestly reports "Unknown" rather than guessing
  from CPU percentage alone on AMD/Intel or when telemetry degrades mid-run.
- **Auto-confirm checkpoints** (App settings toggle) skips the manual "in position?"
  gate once a scene's starting state is captured — the run begins on its own after the
  captured state settles, so a suite of captured scenes runs unattended.
- Configurable hitch detection (a floor in ms, and a multiplier over a rolling median).
- A live, small, always-on-top HUD window led by a **hero FPS headline over a rolling
  frametime bar graph** — stutters flagged in warn-orange — so you don't have to alt-tab
  out of the game to check progress. It's customizable from App settings: pick the
  screen corner, opacity, scale, and which tiles show — and their order. A configurable
  global hotkey shows or hides it from anywhere; the press is swallowed, so it never lands
  in a scene recording.
- **Graphics pills** on the HUD show the configured graphics the game launches with —
  the upscaler + its mode (DLSS/FSR/XeSS + quality tier; DLSS at native reads DLAA) and
  frame generation + its generator — read from the cached settings.ini overrides. A
  "Graphics pills" checkbox hides the row. These reflect configured state, not
  runtime-verified values.
- Run the whole reference suite — every reference scene, back to back — in one
  click.

**Run history and comparison**
- Every run is saved with its build identity (a content hash of the engine binary, plus
  git describe/commit when the layer folder is a source checkout, so you always know
  exactly which build a result came from), driver version, scene, and full sample data.
- The History list stays navigable as it grows — search by scene, runner,
  build, driver, or GPU name, filter to one scene, or narrow to the last 7 or
  30 days; the list itself is
  virtualized, so render cost stays flat into the thousands of runs.
- Compare runs side by side — Avg FPS, 1% low, hitches, duration and driver
  version, each shown against a baseline (green/red deltas on the numeric metrics) —
  or flip to an overlay that plots their frame-time curves on one chart to compare
  shape, not just the summary numbers.
- Open any run's graph for a time-series frame-time plot and a frame-time-distribution
  (histogram) view — per-run detail toggles, so you can see how janky one run was before
  comparing it to another.
- Copy a run's plain-text summary, delete runs you don't want, import a run folder from
  someone else, or bulk import/export the whole history as CSV, for sharing results or
  analyzing them elsewhere. **Export CSV**/**Export JSON** on a single run's detail
  panel write just that run's raw samples and summary, for a spreadsheet or script
  that only wants one run's numbers.
- **Regression watch** — pin any run as its scene's baseline (**Watch** on the run
  row); later runs of that scene get a drift verdict against the pinned baseline in
  the History tab's watch card, so regressions read against a pinned reference
  instead of being judged by feel.
- **Repeatability panel** — a History card that reads run-to-run noise for every scene
  run two or more times: each scene's coefficient of variation (std-dev over mean) per
  metric, toned good/warn so a noisy scene stands out. It's the same noise assessment
  the A/B verdict uses, surfaced per scene so you can see which scenes are stable enough
  to trust and which need more repetitions.
- **Shareable reports** — any run, A/B session, or hand-picked run comparison
  exports as a shareable PNG or a standalone HTML report, laid out like the app
  itself, ready to paste into Discord or a forum post. Each report card carries a
  collapsible **"Settings used"** section — the effective settings the run actually
  measured under (every registry value resolved, or the editor's non-default overrides
  when the full picture isn't available) — so a shared result says exactly what it was
  run with, not just the headline numbers.

**A/B testing**
- Pit two builds against each other head-to-head: persisted sessions, capture-time fairness
  (both sides measured in the same window, so neither drifts), and a verdict card that names
  the winning build and the margin — or says there's not enough data to call it.
- **Run N×** queues a session's remaining repetitions as a tracked suite: when an arm finishes
  short of runs the tag moves to the next option that needs them, so between arms you only
  change the environment (build, driver, settings) and restart the game — and the verdict
  notifies itself once every arm has its runs.
- The verdict card leads with a **headline banner** derived from the per-arm calls: a
  LikelyReal finding outranks "needs more runs", which outranks all-within-noise.
- Every delta also carries a **Welch's t-test** p-value and 95% confidence interval,
  computed from the arms' raw samples — shown as a shaded band on each delta bar plus
  a fine-print range, alongside (not replacing) the existing noise-band pass/fail call.

**Creator settings and scene-dictated runs**
- Every scene records the layer it was created on, and captures the creator's whole
  graphical-settings picture at save — so a different runner can reproduce the creator's
  run 1:1.
- Starting such a scene drives the whole run: close the game, apply the creator's picture,
  relaunch the layer under it, wait for the game to attach, and put your own `settings.ini`
  back the moment the game exits — your settings are never permanently changed, and the run
  records which settings it actually measured under.
- Every run also records the **effective settings** (every registry value resolved — not
  just your non-default overrides) plus registry provenance, so a run is reproducible down
  to the exact values the layer used.

**Settings.ini editor**
- Every option the layer in effect actually understands, grouped, with its real
  description, a dropdown of only the values it accepts, and a badge when a change
  needs a restart — nothing here is guessed or hand-documented twice; see
  [Vendored code](#vendored-code) below for how this stays accurate without a live
  dependency on any layer's repo.
- **Raw fallback for registry-less layers** — a layer with no settings registry
  (a runtime layer from `layers.json` that ships no vendored copy and has no
  applied override) gets a raw `settings.ini` editor instead: the file's text in
  a monospace textarea, saved back byte-for-byte (atomic write, BOM and line
  endings preserved). The upstream registry card stays available, so applying an
  upstream registry switches the tab to the typed editor.
- **Runtime registry updates** (Game settings → **Advanced — runtime registry**):
  check the layer's upstream registry, review the full diff (added/removed/changed
  settings, renamed keys, before/after about text), and Apply only what you
  reviewed — nothing fetched ever changes what the app writes without that explicit
  action. The vendored copy stays the offline baseline; a runtime layer with no
  vendored baseline starts from an empty one, so its first check lists every
  upstream setting as added.
- **Automatic freshness checks** — a background pass re-checks every layer's upstream
  registry every 30 minutes (feed-first, direct-fetch fallback) and surfaces a per-layer
  badge on the runtime-registry card, with a toast when the active runner newly reports
  an update. It never writes on its own; the only exception is the opt-in **additive-only
  auto-apply** (App settings → Run defaults, default off), which applies a built-in
  layer's upstream registry without review only when the diff is purely additive (new
  settings only) — never runtime layers, never mid-run, never while off.

**Error log**
- Every warning and error the app hits is written to `vicebench-error-log.txt` next to
  the exe (panics included, plus command-level errors the UI reports), and the
  **Error log** card in App settings exports a copy with a version/time header —
  attach it to a bug report instead of hunting through console output.

**Scene packs**
- A shared, standard set of reference benchmark scenes for a like-for-like comparison,
  installed alongside your own custom scenes and never overwriting them. The repo's
  `reference-scenes/` folder ships empty: each scene has to be recorded once by playing
  (a scene is a literal recording of real input, so it can't be generated), then it can be
  committed and installed by everyone else via **Install Reference Scene Pack**.

**Trainer-free route path**
- **Scout mode** — while a recording runs, the companion plugin's `get_position` is polled
  and the player's world-space position is buffered as route waypoints. Waypoints are pure
  metadata (they never change the scene's content hash, and a recording without them is
  still valid), so a scene carries the shape of its route; the Scenes tab shows each scene's
  waypoint count.
- **Route path diagram** — a scouted scene's waypoints render as a small top-down path
  diagram right on the scene row (the same component the freecam waypoint editor uses),
  so you can see the route's shape at a glance instead of just a waypoint count. The
  diagram is shared between route waypoints and camera waypoints, and every point carries
  its heading so the path reads as a direction, not just a scatter of dots.
- **Drive route** — a scouted scene gets a **Drive route** button that runs a closed-loop
  drive instead of replaying the input stream: it reads where the player actually is, steers
  toward the next waypoint (deadbanded left/right/straight, throttle released through sharp
  turns), and advances once the waypoint is reached. Feedback corrects drift, so the route is
  traversed rather than replayed blindly — no trainer, no DLL.
- **Route sources** — **Install Route Pack** copies bundled route files into your scene list
  alongside your own recordings, and a waypoint generator turns a known map waypoint list
  into a route scene. See `route-pack/README.md`.
- **Run matrix** — **Run Matrix** on the Dashboard queues one scene across weather ×
  repetitions as a single tracked suite: each pass applies its weather through the checkpoint
  path and the suite machinery runs every pass unattended, each pass recorded in History.

## Companion plugins (optional)

VIceBench works fully without either of these — they only add the automatic
"capture starting state, reapply it on every later run" feature described above. Both
talk to VIceBench over a small JSON file-based protocol; neither is a Cargo dependency of
the Rust app, and both are built completely separately (they compile into the game
process, VIceBench doesn't).

- **[`vicehook-plugin/`](vicehook-plugin/)** — `ViceBenchNatives`, a standalone
  [ViceHook](https://github.com/ACDevkit/Kerosene) plugin. Calls the game's own script
  natives directly by hash id (the same mechanism Script Hook V uses for GTA V) — no
  memory offsets, no dependency on Kerosene. Handles teleport, weather, wanted level,
  reading/re-equipping the currently-held weapon, and god mode.
- **[`kerosene-addon/`](kerosene-addon/)** — `ViceBenchControl`, a small
  [Kerosene](https://github.com/ACDevkit/Kerosene) addon (built against its public,
  documented addon API only). Handles the one thing that genuinely needs Kerosene rather
  than a bare native call: turning a vehicle you spawned with Kerosene's own Vehicle
  Spawner into something VIceBench can capture and later respawn by itself.

See each folder's own README for exactly what's implemented, build instructions, and —
important for anything calling an undocumented game native — which calls are confirmed
working in-game versus an educated guess worth testing once yourself before trusting it
in a recorded scene.

Don't want a C++ toolchain just for two optional `.asi` files? Every
[release](https://github.com/KelboLive/VIceBench/releases) has both prebuilt and attached
as downloads — CI builds them from source on every release (see
[`.github/workflows/build-plugins.yml`](.github/workflows/build-plugins.yml)), so what you
download is exactly what's in this repo. Each download is signed (ed25519), and the
app verifies that signature before installing it — falling back to a pinned
SHA-256 only for releases published before signing landed. The app can fetch them for you too:
**App settings → Companion plugins** finds the game folder, shows whether each plugin
is already in place, and installs either one straight from the latest release with a single
click — filling in the matching Paths field on the way. The same card installs
**Kerosene** itself in one click: the pinned release is downloaded, verified against its
SHA-256, and dropped beside the layer.

## Getting started

Installing a release instead of building? [docs/quickstart.md](docs/quickstart.md)
covers install, first run, first benchmark, and the optional companion
plugins. Building from source:

1. Build the frontend first (`npm ci && npm run build` in `frontend/`), then
   `cargo tauri build` from `src-tauri/` (Rust 1.88+, plus the
   [Tauri CLI](https://v2.tauri.app/start/prerequisites/)). The resulting
   binary is `vicebench`.
2. Run it once. The **getting-started strip** walks you through the setup
   steps below with deep-links; dismiss it any time. It auto-detects
   whichever layer's folder it can find (VODKA first); if it guesses wrong or
   finds nothing, point **App settings → Runner** at the layer you use and set
   its folder (VODKA's, larp-more-better's, or LARPCity's) so it can find
   `settings.ini` automatically. For any other layer, add an entry to
   `layers.json` next to the exe (install markers let it auto-detect, or set
   **settings.ini override** under Advanced paths). See
   [docs/benchmark.md](docs/benchmark.md#describing-another-layer-in-layersjson).
3. Record a scene on the **Scenes** tab, import one someone shared with you, or install
   the reference pack if this build ships one.
4. Set a benchmark duration and hit Start on the **Dashboard** tab.
5. Compare runs on the **History** tab.

Building either companion plugin is a separate, later step — see their own READMEs.

## Documentation

- [`docs/quickstart.md`](docs/quickstart.md) — install, first run, first benchmark, and
  wiring in the companion plugins, start to finish.
- [`docs/benchmark.md`](docs/benchmark.md) — the full user-facing walkthrough: recording,
  running, reading a comparison, the live HUD, trimming pauses, bulk import/export,
  verifying a comparison is fair, regression watch, shareable reports, running A/B tests,
  and the companion plugins' automatic scene setup.
- [`docs/scene-pack.md`](docs/scene-pack.md) — building and sharing a reference scene
  pack.
- [`docs/kerosene-integration-proposal.md`](docs/kerosene-integration-proposal.md) — the
  design history behind the companion plugins: what was tried, what turned out to be
  unnecessary, and what's still an open proposal upstream.

Engineering docs:

- [`docs/rehearsal.md`](docs/rehearsal.md) — the contract-drift rehearsal harness: a stub
  world that satisfies every external contract, so a contract change shows up as a loud
  test failure instead of a mystery on the first real run.
- [`docs/tradeoffs.md`](docs/tradeoffs.md) — deliberate design decisions a code review
  might flag as "should be refactored", with the reasoning for each.

## Vendored code

`src-tauri/src/vendor/settings_registry.rs`, `src-tauri/src/vendor/larp_more_better_settings_registry.rs`
and `src-tauri/src/vendor/larp_settings_registry.rs` are manually-synced, point-in-time copies of
VODKA's, larp-more-better's and LARPCity's own `crates/larp-game/src/settings.rs` — the registry of
every settings.ini option each layer understands, including internal detail about exactly where each
setting lives in the game's own settings memory block. They're included so the settings.ini editor keeps
working with zero build dependency on any layer's engine tree, at the cost of needing a manual re-copy
if that layer's own registry changes. See each file's own header before relying on it being current; to
check whether an upstream registry has drifted since the copy, run
`node tools/check-vendor-sync.mjs` (see [tools/README.md](tools/README.md)).

## Privacy

**Your data stays on your machine.** VIceBench has no account, no telemetry, and
no analytics — your scenes, settings, run history, and benchmark results are
written to local files on your machine and are never uploaded anywhere. Nothing
you record or configure is sent off your machine.

The app makes network calls in two situations, and both are plain downloads of
public files that send nothing of yours:

- **A background registry-freshness check.** Every 30 minutes a background pass
  fetches each layer's upstream settings registry — from the public
  `vicebench-feed` JSON when it's fresh, otherwise the layer's own upstream file —
  to see whether it has drifted, and surfaces a badge on the runtime-registry
  card. It never changes your settings on its own: review-then-apply stays the
  only path that writes, unless you opt in to additive-only auto-apply (App
  settings → Run defaults), which applies only brand-new settings, never runtime
  layers, and never mid-run.
- **Downloads you trigger.** The **Companion plugins** and **Kerosene addon**
  (fetched from GitHub releases when you click install — each verified against
  its pinned SHA-256, the plugins also against an ed25519 signature), and the
  manual **"check for updates"** settings-registry fetch.

Everything else is local: the filesystem auto-detection that locates your layer's
install folder, the frame-time and hardware capture, and the input recording and
replay never leave your machine.

## Contributing

Bug reports, native-call corrections, and small PRs are welcome — see
[CONTRIBUTING.md](CONTRIBUTING.md).

## License

GPL-3.0-or-later — see [LICENSE](LICENSE).