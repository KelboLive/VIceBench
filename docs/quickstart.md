# Quick start

The shortest path from install to your first benchmark. For the full
walkthrough — frame-time sources, hitch detection, fair-comparison rules,
trainer-based checkpoints and the optional companion plugins, suite runs,
bulk import/export — see [benchmark.md](benchmark.md).

First run shows a **getting-started strip** — a bounded startup scan looks for
the game exe, and the strip confirms your game folder was found, then walks you
through the four steps below (point at your layer → install the companion
plugins → record or install your first scene → run your first benchmark) with
deep-links to each one, plus an "N of M done" readout. It never blocks the app;
dismiss it any time.

## 1. Install

Grab the latest [release](https://github.com/KelboLive/VIceBench/releases)
and run the Windows installer (`.msi` or `-setup.exe`). Its settings,
scenes and results stay together in **VIceBench's folder**:

- With the `-setup.exe`, or a copy you put somewhere yourself, that's the folder
  the program is in.
- With the `.msi` it's `%LOCALAPPDATA%\VIceBench`, because Windows doesn't let
  a normal account save in Program Files. What an older version left there is
  copied over the first time. The same goes for any other folder VIceBench isn't
  allowed to write in.

The only thing it writes elsewhere is the entry that opens `.vicescene` files in
VIceBench.

Take the `-setup.exe` if you want VIceBench to update itself: when a new version
is out, the sidebar says so and installs it with one click. With the `.msi` it
takes you to the download page instead.

## 2. Point it at your layer

Launch VIceBench and open the **App settings** tab:

- **Layer** — auto-detected on first run (VODKA is checked first, so an
  existing VODKA setup keeps working untouched); a manual pick always wins
  and is remembered. The list includes the three built-ins plus any runtime
  layers described in `layers.json` in VIceBench's folder.
- **VODKA Continued folder** / **larp-more-better folder** / **LARPCity folder** / **Darner folder**
  (under Paths) — wherever that layer's install lives. VIceBench finds your
  `settings.ini` from it. If you don't use VODKA's launcher, leave the folder
  blank and set **settings.ini override** instead. A runtime layer auto-detects
  through its `layers.json` install markers, or you can point
  **settings.ini override** at its file.
- **Target exe** — defaults per layer (`vodka-continued.exe` or `vodka.exe` under
  VODKA, `larp.exe` under larp-more-better and LARPCity); change it if your
  build names the executable differently.
- **Your hardware** — a CPU/GPU/RAM snapshot with the driver auto-read from
  the OS (best-effort), recorded with every run so results stay comparable
  across machines. With more than one adapter, the largest-VRAM one is
  auto-picked for VRAM readings (the pick itself lives under **Frame timing
  & hitches**, collapsed by default).

**Troubleshooting → Check my setup** goes through all of it and says what's
missing, with a button that fixes it. Do it once with the game running too: then
it also checks that the game answers and its frames arrive.

A layer VIceBench has no list of settings for (one from `layers.json`)
opens **Game settings** as its settings file, saved exactly as you type it; applying
an upstream registry from the **New settings from the layer** card switches it
to the typed editor. See [benchmark.md](benchmark.md#describing-another-layer-in-layersjson)
for the `layers.json` fields.

## 3. Make your first scene

A scene is a recorded, replayable keyboard/mouse macro — the same drive or
walk performed identically on every run, so the only thing that changes
between runs is the game build or settings.

The **Scenes** tab opens with **Plan a route on the map** — the way most scenes
are made now: click where the route goes (Drive, Walk or Fly), try it once in
the game, and save it as a scene. The game doesn't have to be open. Recording
yourself, placing camera stops and orbits are underneath, for making your own
by hand:

1. Launch your layer and get to wherever the scene should start.
2. Under **Or make your own by hand**, click **Record yourself** (or use the
   recording hotkey — `/` by default, editable in App settings), then drive or
   walk the route you want benchmarked.
3. Click **Stop**, give it a name, and save. **Preview** replays the take
   once into the game before you commit to saving it.

Did someone send you a scene? Double-click the `.vicescene` file, or drop it on
the VIceBench window: you see where it goes and what it needs, and can add it or
try it first. To send one of yours, pick **Share…** in its … menu and paste the
copied file into Discord or an email.

Leading idle time (alt-tabbing back into the game, repositioning the mouse)
is trimmed automatically. The macro replays literal input, not physics — so
for a fair comparison, always start the replay from the same checkpoint and
keep mouse sensitivity/FOV unchanged.

## 4. Run a benchmark

On the **Dashboard** tab: pick a scene, set a duration, and click **Start
benchmark**. The build tag and driver version are stamped onto every run's
record — the driver auto-detects from your GPU, and both can be overridden
under the run card's **Advanced** disclosure (the status strip shows the values in
effect). VIceBench brings the game window to the foreground, waits out the
pre-roll, plays the macro, and samples CPU/VRAM/RAM/frame time several times
a second for the whole run.

Toggle **HUD** for a small always-on-top window with live
FPS/frame-time/CPU/VRAM/hitch counts (plus a **Gpu** tile on NVIDIA cards:
utilization, power, clocks, temperature), so you don't have to alt-tab back
mid-run. Scenes that captured their starting state can skip the manual "in
position?" gate entirely with the **auto-confirm checkpoints** toggle (App
settings) — the run begins on its own once the captured state settles.

Want to know what a setting costs, or run several scenes unattended? The **Tests**
tab asks what you want to find out and makes the runs for you. Forgot a hotkey? The **keyboard shortcuts** button at
the bottom of the nav rail — or the `?` key — lists every global hotkey
currently bound.

## 5. Read and compare results

Every run lands in its own folder under the output dir (`run.json` +
per-tick CSVs). The **History** tab lists them newest-first with scene,
build, date, driver and key stats (Avg FPS, 1% low, hitch count):

- **Graph** — a run's full frame-time plot and stats (Time series /
  Distribution toggle).
- **Compare** — check two or more runs; the first checked is the baseline,
  every other column shows percent deltas colored green/red by whether
  they're an improvement for that metric. Scenes you've run more than once
  also get a one-click **Compare** button in the Repeated runs panel that
  checks their last two runs and jumps to the panel.
- **Copy Summary** — a few paste-ready lines for release notes or a
  community post.
- **Watch** — pin a run as its scene's regression baseline; later runs of
  that scene get a drift verdict against it in the Regression watch card,
  so regressions read against a pinned reference instead of by feel.
- **Share report** — export any run (or a test's result) as a
  shareable PNG or standalone HTML report.
- **Import run…** / **Import folder of runs…** / **Export all as CSV…** —
  share runs with other people or pull whole batches in. **Export CSV** /
  **Export JSON** on a run's own detail panel write just that run's raw
  samples and summary instead.

## 6. Companion plugins (optional)

Two small `.asi` files add **automatic scene setup**: capture a scene's
starting state once — position, weather, wanted level, weapon, god mode,
and a spawned vehicle — and have VIceBench reapply it automatically on
every later run, instead of you (or anyone loading the scene) redoing it by
hand. The app works fully without them; scenes without captured state just
show a manual "in position?" gate before Start.

The **App settings → Companion plugins** card installs both for you: it
finds the game folder (from the running game process, or VODKA's launcher
config), shows whether each plugin is already in place, and its **Download &
install** button fetches the latest release's `.asi` and copies it into the
right spot — filling in the matching Paths field on the way. The same card
installs **Kerosene** itself in one click: the pinned release is verified
against its SHA-256 and dropped beside the layer. Launch
the game through the layer first so the folder can be found.

The same card also has a **PresentMon** row, for true per-present frame
times (see [benchmark.md § Frame-time source](benchmark.md#frame-time-source)):
one click downloads the pinned v2.6.0 build, verifies it against a SHA-256
pin, and fills in the exe path for you.

With the plugins in place, the Scenes tab's **vehicle/weapon catalog picker**
resolves vehicle and weapon names against verified catalogs (every entry
carries its in-game ID), so a scene can start with exactly the item you name —
or **Give now**/**Spawn now** drops it in-game to confirm it's right before you
build the rest of the scene — no capture-and-hope.

ViceBenchNatives also adds the **in-game menu**: **\\** opens VIceBench's own
menu over the game — record a scene, travel to any of 1,899 mapped Leonida
places (teleport to the ground there, or be driven), and set up vehicle,
weapon, weather, wanted level and god mode — without ever alt-tabbing out.
While a benchmark runs the menu stays out of the picture entirely. See
[benchmark.md § The in-game menu](benchmark.md#the-in-game-menu-optional-record-travel-and-set-up-without-leaving-the-game).

For the manual steps, building from source, the capture controls while
recording, and the per-call confidence grades (test each action once
somewhere safe before baking it into a scene you trust), see
[benchmark.md](benchmark.md)'s "Automatic scene setup" section and the
plugin READMEs.

## Where to go next

- [benchmark.md](benchmark.md) — the full user-facing walkthrough.
- [benchmark.md § Describing another layer in `layers.json`](benchmark.md#describing-another-layer-in-layersjson) —
  the data-driven layer registry for layers beyond the built-in ones.
- [scene-pack.md](scene-pack.md) — building and sharing reference scene packs.
- [route-pack/README.md](../route-pack/README.md) — bundled route files.
- The plugin READMEs — command protocols and per-call confidence grades.
- Stuck or seeing odd behaviour? **App settings → Troubleshooting → Check my
  setup** says what's wrong. If that doesn't help, **Make a report** below it puts
  together what somebody needs to help you.