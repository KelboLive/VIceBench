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
keeps working untouched), and a manual pick — in **App settings → Layer**
or the top-bar layer picker — always wins and is remembered. The layer set is
open: VODKA, larp-more-better and LARPCity are built in, VIctory, foxhound, Ocean
Drive and darner come described in `layers.json`, and any other layer is added by describing it in `layers.json` — bundled in the app or dropped next to
the exe to replace the bundled list. Each entry just says where the layer
installs, where its `settings.ini` lives, which process runs the game, and how
to read its on-screen stats — so supporting a new layer means describing it, not
patching the app. A layer that ships no settings registry still gets a raw
`settings.ini` editor in **Game settings**.

It's a [Tauri](https://v2.tauri.app/) desktop app: the benchmark engine and
capture logic are written in Rust, and the interface is React + Tailwind,
rendered in the system webview. One resizable window with six tabs — Dashboard,
Scenes, History, A/B testing, Game settings, App settings.

## Screenshots

![Dashboard](assets/screenshots/dashboard.png)
*Dashboard — tiered by what a glance should land on: the hero band leads with the scene, duration, live avg FPS, 1%/0.1% low and the one Start button; below it a status strip and live stat tiles (CPU, VRAM, RAM, GPU), then the frame-time graph and hitch timeline, and finally a collapsed "Automation" panel with everything that runs unattended: Repeat, Weather, Setting sweep, Weather × setting and the reference scenes. A left icon sidebar switches views.*

![Scenes](assets/screenshots/scenes.png)
*Scenes — three equal ways to create a scene: drive or walk it by hand, walk the camera through it (a freecam flythrough), or orbit a spot. Each reveals its own steps; recording captures starting state (position — by hand or from the bundled 1,899-place location catalog — weapon via the verified catalog picker, vehicle, weather). Scout mode marks waypoints while recording, and a scouted scene gets a Drive the route item that drives it by itself with no trainer. You can also plan a route on the map and have the game drive, walk or fly the camera along it - nothing to record, and the game doesn't have to be open.*

![History](assets/screenshots/history.png)
*History — every run newest-first in a table with search and scene/date filters; below it one analysis panel switches between Repeated runs, per-scene Repeatability, a Regression watch against pinned baselines, and side-by-side Compare.*

![A/B testing](assets/screenshots/ab-testing.png)
*A/B testing — controlled experiments: pin one scene, compare options (builds, settings, or custom), queue the repetitions with Run N×, and get a noise-band verdict.*

![Game settings](assets/screenshots/game-settings.png)
*Game settings — every option the layer in effect understands, with real descriptions; a layer without a registry gets a raw `settings.ini` editor instead.*

![App settings](assets/screenshots/app-settings.png)
*App settings — grouped into three tiers: Day to day (run defaults, HUD overlay, your hardware) stays open; Set up once (paths, companion plugins with one-click Kerosene install, runner) and Advanced (frame timing, contract check, error log) start collapsed, and a jump from another tab expands the right tier automatically.*

![HUD](assets/screenshots/hud.png)
*The live HUD — a big FPS headline over the frame-time graph, a stat grid with live 1%/0.1% low, and a Freecam status tile while you author a flythrough; always-on-top, so you never alt-tab out of the game mid-run.*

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
- A **getting-started wizard** — a quick startup scan finds the game exe,
  then a strip confirms the game folder was found and walks you through
  pointing at your layer, installing the companion plugins, recording or
  installing your first scene, and running your first benchmark — with an
  "N of M done" progress readout. Every step jumps straight to the exact card
  or row it needs, and the strip never blocks the app.
- A **Layer check** (App settings → Layer check) — VIceBench checks your
  install folder against what it expects for your layer (the folder marker, the
  launcher it would spawn, and where `settings.ini` resolves), so a layer that has
  changed shows up as visible warnings instead of silently misbehaving. The
  runtime contracts — the process name and the on-screen stats marker — can only
  be verified with the game running and are deliberately not claimed here.
- Every "in App settings" mention in the interface is a working link: it jumps
  to the App settings tab, scrolls to the card, flashes it once, and focuses
  the row's input.
- A **keyboard shortcuts** button at the bottom of the sidebar (or the `?`
  key, skipped while typing in a field) opens a panel listing every global
  hotkey, grouped into Scene recording, Freecam camera path, In the game, and
  HUD overlay — bindings are read live, so a remap in App settings shows up
  immediately.

**Recording and replay**
- Record a scene by playing it once; every key press, mouse move and click is captured
  with its timing and replayed exactly the same way later.
- A global hotkey starts/stops recording (`/` by default) without needing this window
  focused, so you can record from inside the game.
- Mid-recording idle trimming: collapse a long pause with no new input (e.g. time spent
  navigating a trainer's menu) out of the recording, without touching genuine quiet
  stretches of driving.
- Loop a scene to fill a target benchmark duration, so one short recording can still
  produce a long, statistically useful run.
- Every scene is checked with a fingerprint, so a scene shared by one contributor
  plays back identically for everyone else.
- **Add scenes, One from a file** drops in a scene file someone shared (`.vmacro.json`) — it's
  validated and ready to replay, no recording needed. **Share as a file…** (beside each
  saved scene) is the mirror: it writes the scene's full macro, waypoints, and
  camera waypoints to the same format, and re-importing an exported scene gives
  back an identical one.

**In-game menu (with ViceBenchNatives)**
- **\\** (changeable in App settings) opens VIceBench's own menu over the
  game, drawn by the `ViceBenchNatives` plugin — so building a scene never
  needs an alt-tab. **Record** walkthroughs, drives, camera routes and orbits,
  each with preview, save-as-scene and discard, and a camera route's timeline
  stays on screen while you build it. **Travel** to any mapped place (see
  below). **Setup** sets vehicle, weapon, weather, wanted level and
  invincibility — applied at once and carried onto the scenes you save.
- Arrows move, Enter chooses, `Q`/`E` change tab, Space opens a searchable
  vehicle/weapon list, and Esc goes back; a pad works too (d-pad, A, B and the
  shoulder buttons once the menu is open).
- The mouse works too: opening the menu frees the pointer, so click tabs and
  rows, scroll the lists, and hold an arrow to run through values. On the map,
  scroll to zoom at the pointer, drag to pan, and click a place - or any spot at
  all - to go there. Closing the menu gives the mouse back.
- While a benchmark runs the menu draws nothing and answers to nothing, so it
  can't cost frames or show up in the picture; the menu key's press is
  swallowed, so it never lands in a recording either.

**Travel and the location catalog (with ViceBenchNatives)**
- A bundled catalog of **1,899 named Leonida locations** (imported from GTADB /
  Map GTA via `navanem/gta6-leonida-atlas`, CC BY 4.0) a scene's starting
  position can be picked from — on the Scenes tab's **"Browse locations…"**
  picker next to Capture Position (a two-level Region → Category list), and in
  the in-game menu's **Travel** tab (a zoomable map with a region filter). Every row is honestly
  labeled **Approximate** or **Confirmed**: a place is promoted to Confirmed
  only once a run lands on it and passes the manual "in position?" gate, so
  VIceBench earns its own confidence over time instead of claiming it upfront.
  Unpositioned entries are muted and non-pickable — never an invented
  coordinate. Attribution lives in a "Third-party data credits" card and
  `THIRD_PARTY_LICENSES.md`.
- **Teleport to a mapped place** — land on the ground there. The map data has
  no heights, so the plugin holds you over the spot until the ground loads,
  then puts you on top of it — on water you land on the surface, and a place
  under a bridge or inside a building lands you on the bridge or roof. Your
  car comes along, and the scene's start becomes where you really landed.
- **Drive there** — next to Teleport on the map, the game's own AI driver takes
  the car you're in by road to the spot, in one of three styles: **Calm** (obeys
  the lights), **Fast** (weaves around traffic) or **Getaway** (no rules - it
  keeps going as long as the police are after you). The destination is snapped to
  the nearest road node, the car slows for the last 80 m, and any driving key
  gives you the wheel back at once. Adapted from Kerosene's Auto Drive under its
  MIT license.

**Free camera (flythroughs)**
- **Start Freecam Scene** takes over the camera: fly or walk to a spot, then mark it as
  a camera waypoint with a global hotkey (`.` by default) — no timed input is recorded,
  just an ordered list of places. The pending scene's card is a **waypoint editor**: every
  stop lists, so you can remove or reorder them, type or nudge the last leg's travel time
  (`PageUp`/`PageDown`), and undo the last stop (`End`) without alt-tabbing out. The HUD
  grows a Freecam tile (`Delete` expands it) showing the stop count, the last leg's
  duration, and the full hotkey legend. Every hotkey is editable in App settings.
- On playback the camera glides between the stops with a **configurable ease** — lower is
  smoother but laggier, higher is snappier — paced by the travel times you set while
  authoring; a per-scene ease override rides along with the saved scene. The world keeps
  simulating throughout (only your character is frozen/hidden; AI and traffic are
  untouched). Saved freecam scenes get a **Try it in the game** action (behind the row's
  **"…"** menu) on the Scenes tab.
- An on-screen message confirms each action, and an F10 failsafe restores the player if
  the app hangs mid-session.
- **Generate Orbit Here** is a one-click built-in generator: it computes an orbit around
  wherever you're standing (12 stops by default, radius/height/point-count overridable)
  entirely in-app — no manual waypoint capture. A scene can also be planned straight
  from a script or agent (map points and a speed, with the waypoints derived),
  bypassing the recorder.

**Capturing starting state automatically (optional, see Companion plugins below)**
- Capture position, the currently-equipped weapon, and a vehicle spawned through
  Kerosene's own Vehicle Spawner, plus weather and wanted level — then have all of it
  reapplied automatically before every later run of that scene, instead of a manual
  "are you in position?" confirmation or redoing trainer setup by hand each time.
- A scene that carries a vehicle but has no Kerosene addon folder configured is
  flagged on the Scenes tab before a run — the gap is visible upfront instead of
  failing when the run tries to set things up; only the vehicle step is affected.
- When a pending scene's vehicle needs Kerosene to spawn and the Requires field
  doesn't already mention it, the card offers a one-click **Add "Kerosene"** suggestion
  so the scene declares its dependency instead of silently failing on a machine without
  the addon.
- A **vehicle/weapon catalog picker** on the Scenes tab: the Vehicle/Weapon name fields
  open a searchable, category-filterable browse list over the verified catalog (Kerosene's
  own list, every entry carrying its in-game ID) instead of typing a name blind. Each
  resolvable row stamps the exact item onto the scene, or **Give now**/**Spawn now** fires
  it in-game straight away so you can confirm it's right before building the rest of the
  scene; a row that needs Kerosene's own Capture flow shows muted with an explanation
  instead of a dead-end click.
- God mode is a plain checkbox (it can't be read back from the game, so it can only ever
  be set, never captured).
- Works without either plugin too — stage a scene by hand via your trainer's own menu
  during recording instead, and it's just more recorded input.

**Benchmarking**
- VIceBench records CPU, GPU memory, system memory, frame time and stutter for every
  run. CPU and RAM come from the system, GPU memory from Windows' own graphics
  counters, and frame time from the game's window — unless you point it at Intel's
  PresentMon for more precise, per-frame timing.
- **NVIDIA cards report extra detail** — GPU usage %, power draw, clock speeds and
  temperature are captured with every sample, straight from the NVIDIA driver that
  ships with every game. When a reading isn't available it shows "n/a" instead of a
  misleading zero. (AMD and Intel support is planned.)
- **The boring setup is automatic**: with more than one graphics card, VIceBench picks
  the one with the most memory; the driver version is read from Windows; and
  PresentMon is found on its own. You can also let **App settings → Companion plugins**
  download and install PresentMon for you.
- **Auto-launch on Start** — hitting Start when nothing is running, on a scene
  whose layer matches the one in effect, now launches the game itself (the same
  relaunch machinery the layer-mismatch path already used) and starts the run
  as soon as the game is detected, instead of stopping with "launch the game
  first." A Dashboard banner tracks the launch and can be cancelled before the
  run starts.
- **Run queue** — the Dashboard's "Automation" panel (Repeat mode) lines up a list of
  scenes and how many times to run each, and VIceBench plays them back-to-back while
  you're away, saving each result as it goes. Good for testing a new driver overnight.
- **Settings sweep** — the "Automation" panel's Setting sweep mode picks one scene and
  one setting, chooses a handful of values for it, and VIceBench runs the scene under
  each value automatically, in a game started with it, then puts yours back. The results land in
  History as a shareable report sorted by value, so you can see "what does this setting
  actually cost" without editing `settings.ini` by hand between runs.
- **CPU- or GPU-bound verdict** — VIceBench works out whether each run was held back
  by your CPU or your GPU, using a short rolling average so one noisy moment can't
  flip the answer. It shows as a live badge on the Dashboard and in every run's
  summary. It's only reliable when GPU usage is being reported (NVIDIA cards); on
  AMD/Intel, or if GPU readings drop out mid-run, it honestly says "Unknown" rather
  than guessing from CPU usage alone.
- **Start without asking “In position?”** (App settings toggle) skips the manual "in position?"
  step once a scene's starting state is captured, so a whole batch of scenes runs
  unattended.
- Stutter ("hitch") detection is configurable — set a minimum length in milliseconds
  and how far above the recent average counts as a hitch.
- A small **always-on-top HUD** shows live FPS over a frame-time graph, with stutters
  highlighted, so you don't have to alt-tab out of the game to check progress.
  Customize it from App settings — screen corner, opacity, size, and which tiles to
  show. A global hotkey shows or hides it from anywhere, and the keypress is swallowed
  so it never lands in a recording.
- **Graphics pills** on the HUD show the graphics settings the game launches with —
  the upscaler (DLSS/FSR/XeSS and its quality tier) and frame generation — read from
  your saved settings. A checkbox hides the row. These reflect what's configured, not
  what's verified while the game runs.
- Run the whole reference suite — every reference scene, back to back — from the
  Dashboard's Automation panel.

**Run history and comparison**
- Every run is saved with its build identity (a fingerprint of the engine binary, plus
  the version/commit when the layer folder is a source checkout, so you always know
  exactly which build a result came from), driver version, scene, and full sample data.
- The History list stays navigable as it grows — search by scene, runner,
  build, driver, or GPU name, filter to one scene, or narrow to the last 7 or
  30 days; the list stays fast even with thousands of runs.
- Compare runs side by side — Avg FPS, 1% low, hitches, duration and driver
  version, each shown against a baseline (green/red deltas on the numeric metrics) —
  or flip to an overlay that plots their frame-time curves on one chart to compare
  shape, not just the summary numbers.
- Open any run's graph for a time-series frame-time plot and a frame-time-distribution
  (histogram) view — per-run detail toggles, so you can see how janky one run was before
  comparing it to another.
- **Contaminated-run attribution** — Compare and every shareable report surface when a
  checked run was contaminated (measured under heavy background load): a Background
  fairness item and a per-run Contaminated pill, so a skewed comparison is explained
  rather than silently trusted. The numbers aren't dropped — Compare and exports stay
  "whatever you checked" — the unreliable data is just made visible.
- Copy a run's plain-text summary, delete runs you don't want, import a run folder from
  someone else, or bulk import/export the whole history as CSV, for sharing results or
  analyzing them elsewhere. **Export CSV**/**Export JSON** on a single run's detail
  panel write just that run's raw samples and summary, for a spreadsheet or script
  that only wants one run's numbers.
- **Regression watch** — pin any run as its scene's baseline (**Watch** on the run
  row); later runs of that scene get a verdict against the pinned baseline in
  the History tab's watch card, so regressions read against a pinned reference
  instead of being judged by feel.
- **Repeatability panel** — a History card that measures how much run-to-run noise
  there is for every scene run two or more times: each scene's spread (how far its
  numbers vary from run to run), toned good/warn so a noisy scene stands out. It's the
  same noise check the A/B verdict uses, surfaced per scene so you can see which scenes
  are stable enough to trust and which need more repetitions.
- **Shareable reports** — any run, A/B session, or hand-picked run comparison
  exports as a shareable PNG or a standalone HTML report, laid out like the app
  itself, ready to paste into Discord or a forum post. Each report card carries a
  collapsible **"Settings used"** section — the settings the run actually measured
  under — so a shared result says exactly what it was run with, not just the headline
  numbers. The exported HTML's frame-time chart stays interactive: a Flow/Bars/Dots
  view toggle and a hover tooltip, with no React runtime needed.

**A/B testing**
- Pit two builds against each other head-to-head: saved sessions, fair measurement
  (both arms measured in the same window, so neither drifts), and a verdict card that
  names the winning build and the margin — or says there's not enough data to call it.
- **Run N×** queues a session's repetitions as a tracked suite: when an arm
  finishes short of runs the tag moves to the next option that needs them, so between
  arms you only change the environment (build, driver, settings) and restart the game —
  and the verdict notifies itself once every arm has its runs.
- The verdict card leads with a **headline banner** summarizing the per-arm results: a
  likely-real difference outranks "needs more runs", which outranks "all within noise".
- Every difference also carries a **confidence check** — a p-value and 95% confidence
  interval computed from the raw samples — shown as a shaded band on each bar plus a
  fine-print range, alongside (not replacing) the existing noise-band pass/fail call.

**Creator settings and scene-dictated runs**
- Every scene records the layer it was created on, and captures your full graphics
  settings at save — so someone you share it with can reproduce your run 1:1. Your own
  scenes always run under the settings you have now.
- Starting a scene someone shared with you drives the whole run: close the game, apply the creator's
  settings, relaunch the layer under them, wait for the game to attach, and put your own
  `settings.ini` back the moment the game exits — your settings are never permanently
  changed, and the run records which settings it actually measured under.
- Every run also records the **settings it actually used** — the full resolved picture,
  not just your non-default changes — so a run is reproducible down to the exact values
  the layer used.

**Settings.ini editor**
- Every option the layer in effect actually understands, grouped, with its real
  description and a dropdown of only the values it accepts — nothing here is
  guessed or written down by hand; see [Vendored code](#vendored-code) below for how
  this stays accurate without a live dependency on any layer's repo. When the game is
  open and you stage changes, a banner says it reads them on its next start, so
  restart after saving to use them.
- **Raw editor for layers with no settings list** — a layer that ships no built-in
  settings list gets a raw `settings.ini` editor instead: the file's text in a
  monospace box, saved back exactly as-is (formatting and line endings preserved).
  The upstream settings list stays available, so applying one switches the tab to the
  typed editor.
- **Checking for settings updates** (Game settings → **New settings from the layer**):
  check the layer's upstream settings list, review the full diff (added/removed/changed
  settings, renamed keys, before/after descriptions), and Apply only what you reviewed —
  nothing fetched ever changes what the app writes without that explicit action. The
  built-in copy stays the offline baseline; a layer with no built-in baseline starts from
  an empty one, so its first check lists every upstream setting as added.
- **Automatic freshness checks** — a background pass re-checks every layer's upstream
  settings list every 30 minutes and surfaces a per-layer badge on the card, with a
  notification when the active layer newly reports an update. It never writes on its
  own; the only exception is the opt-in **auto-apply new settings** (App settings → Layer,
  default off), which applies a built-in layer's upstream list without review
  only when the change is purely additive (new settings only) — never mid-run, never
  while off.

**Error log**
- Every warning and error the app hits is written to `vicebench-error-log.txt` next to
  the exe (panics included, plus command-level errors the UI reports), and a new entry
  toasts in the moment with a jump-to-the-log action, so nothing waits to be discovered
  by exporting. The **Error log** card in App settings exports a copy with a
  version/time header — attach it to a bug report instead of hunting through console
  output.

**Scene packs**
- A shared, standard set of reference benchmark scenes for a like-for-like comparison,
  installed alongside your own custom scenes and never overwriting them. The repo's
  `reference-scenes/` folder ships empty: each scene has to be recorded once by playing
  (a scene is a literal recording of real input, so it can't be generated), then it can be
  committed and installed by everyone else via **Add scenes, The reference scenes**.

**Trainer-free route path**
- **Scout mode** — while a recording runs, the companion plugin reports the player's
  position in the game world, and those positions are saved as route waypoints. Waypoints
  are pure extra info (they never change the scene's fingerprint, and a recording without
  them is still valid), so a scene carries the shape of its route; the pending-recording
  card shows a **Drivable route · N waypoints** pill with the count.
- **Route path diagram** — a scouted scene's waypoints draw as a small top-down map of the
  route on the pending-recording card (the same drawing the freecam waypoint editor uses),
  so you can see the route's shape at a glance instead of just a waypoint count. Every
  point keeps its heading, so the path reads as a direction, not just a scatter of dots.
- **Drive route** — a scouted scene gets a **Drive the route** item in its **…** menu
  (**Walk the route** when it's on foot): the game's own driver takes your car along the
  route, by road, at roughly the speed it was recorded at (clamped to a sane range, with a
  default when the route carries no timings). Routes from a pack or planned on the map are
  driven like that in a benchmark too.
- **Route sources** — **Add scenes, Ready-made routes** copies bundled route files into your scene list
  alongside your own recordings. See `route-pack/README.md`.
- **Weather runs** — the Dashboard's "Automation" panel queues a scene across weather ×
  repetitions as a single tracked suite: each pass sets its weather and the suite runs every
  pass unattended, each pass recorded in History.
- **Weather × setting matrix** — the same panel crosses one setting's
  values with a set of weather conditions (and a run count per combination) as a single
  tracked suite: each pass sets its weather and the suite runs every pass unattended, each
  pass recorded in History.

## Companion plugins (optional)

VIceBench works fully without either of these — they add the automatic
"capture starting state, reapply it on every later run" feature, plus (from
ViceBenchNatives) the in-game menu and the travel features described above. Both
talk to VIceBench through a small JSON file; neither is part of the main app, and both
are built completely separately (they run inside the game, VIceBench doesn't).

- **[`vicehook-plugin/`](vicehook-plugin/)** — `ViceBenchNatives`, a standalone
  [ViceHook](https://github.com/ACDevkit/Kerosene) plugin. It calls the game's own
  built-in functions directly (the same mechanism Script Hook V uses for GTA V) — no
  memory offsets, no dependency on Kerosene. Handles the in-game menu (record,
  travel, setup), teleport-to-ground at any mapped location, AI-driven travel,
  weather, wanted level, reading/re-equipping the currently-held weapon, and god mode.
- **[`kerosene-addon/`](kerosene-addon/)** — `ViceBenchControl`, a small
  [Kerosene](https://github.com/ACDevkit/Kerosene) addon (built against its public,
  documented addon API only). Handles the one thing that genuinely needs Kerosene rather
  than a bare function call: turning a vehicle you spawned with Kerosene's own Vehicle
  Spawner into something VIceBench can capture and later respawn by itself.

See each folder's own README for exactly what's implemented, build instructions, and —
important for anything calling an undocumented game function — which calls are confirmed
working in-game versus an educated guess worth testing once yourself before trusting it
in a recorded scene.

Don't want a C++ toolchain just for two optional `.asi` files? Every
[release](https://github.com/KelboLive/VIceBench/releases) has both prebuilt and attached
as downloads — they're built from source on every release (see
[`.github/workflows/build-plugins.yml`](.github/workflows/build-plugins.yml)), so what you
download is exactly what's in this repo. Each download is digitally signed, and the app
verifies that signature before installing it. The app can fetch them for you too:
**App settings → Companion plugins** finds the game folder, shows whether each plugin is
already in place, and installs either one straight from the latest release with a single
click — filling in the matching Paths field on the way. The same card installs
**Kerosene** itself in one click: the release is downloaded, verified, and dropped beside
the layer.

## Getting started

Installing a release instead of building? [docs/quickstart.md](docs/quickstart.md)
covers install, first run, first benchmark, and the optional companion
plugins. Building from source:

1. Build the frontend first (`npm ci && npm run build` in `frontend/`), then
   `cargo tauri build` from `src-tauri/` (Rust 1.88+, plus the
   [Tauri CLI](https://v2.tauri.app/start/prerequisites/)). The resulting
   binary is `vicebench`.
2. Run it once. The **getting-started strip** walks you through the setup
   steps below with links that jump straight to each step; dismiss it any time. It auto-detects
   whichever layer's folder it can find (VODKA first); if it guesses wrong or
   finds nothing, point **App settings → Layer** at the layer you use and set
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
  the companion plugins' automatic scene setup, and the in-game menu.
- [`docs/scene-pack.md`](docs/scene-pack.md) — building and sharing a reference scene
  pack.
- [`docs/kerosene-integration-proposal.md`](docs/kerosene-integration-proposal.md) — the
  design history behind the companion plugins: what was tried, what turned out to be
  unnecessary, and what's still an open proposal upstream.

Engineering docs:

- [`docs/rehearsal.md`](docs/rehearsal.md) — the contract-change rehearsal harness: a stub
  world that satisfies everything the app expects from a layer, so a change shows up as a
  loud test failure instead of a mystery on the first real run.
- [`docs/tradeoffs.md`](docs/tradeoffs.md) — deliberate design decisions a code review
  might flag as "should be refactored", with the reasoning for each.

## Vendored code

`src-tauri/src/vendor/settings_registry.rs`, `src-tauri/src/vendor/larp_more_better_settings_registry.rs`
and `src-tauri/src/vendor/larp_settings_registry.rs` are manually-synced snapshots of
VODKA's, larp-more-better's and LARPCity's own `crates/larp-game/src/settings.rs` — the list of
every settings.ini option each layer understands, including where each setting lives in the
game's own settings data. They're included so the settings.ini editor keeps working without
needing any layer's engine tree at build time, at the cost of a manual re-copy if that
layer's own list changes. See each file's own header before relying on it being current; to
check whether an upstream list has changed since the copy, run
`node tools/check-vendor-sync.mjs` (see [tools/README.md](tools/README.md)).

## Privacy

**Your data stays on your machine.** VIceBench has no account, no telemetry, and
no analytics — your scenes, settings, run history, and benchmark results are
written to local files on your machine and are never uploaded anywhere. Nothing
you record or configure is sent off your machine.

The app makes network calls in three situations, and all are plain downloads of
public files that send nothing of yours:

- **A background settings-update check.** Every 30 minutes a background pass
  fetches each layer's upstream settings list — from the public `vicebench-feed`
  JSON when it's fresh, otherwise the layer's own upstream file — to see whether
  it has changed, and surfaces a badge on the settings card. It never changes your
  settings on its own: review-then-apply stays the only path that writes, unless you
  opt in to auto-apply new settings (App settings → Layer), which applies only
  brand-new settings and never mid-run.
- **A look for a new VIceBench.** Once at startup it asks GitHub for the latest release.
  Nothing is downloaded or installed until you click **Update and restart**, and then only
  if it's signed with VIceBench's own key. Turn it off under App settings → Updates.
- **Downloads you trigger.** The **Companion plugins**, **Kerosene addon**, and
  **PresentMon** (fetched from GitHub releases when you click install — each verified
  against its pinned checksum, the plugins also against a digital signature), and the
  manual **"check for updates"** settings fetch.

Everything else is local: the filesystem auto-detection that locates your layer's
install folder, the frame-time and hardware capture, and the input recording and
replay never leave your machine.

## Contributing

Bug reports, native-call corrections, and small PRs are welcome — see
[CONTRIBUTING.md](CONTRIBUTING.md).

## License

GPL-3.0-or-later — see [LICENSE](LICENSE).