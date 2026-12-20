# Quick start

The shortest path from install to your first benchmark, plus how to wire in
the two optional companion plugins. For the full walkthrough — frame-time
sources, hitch detection, fair-comparison rules, trainer-based checkpoints,
suite runs, bulk import/export — see [benchmark.md](benchmark.md).

First run shows a **getting-started strip** — it confirms your game folder was
found, then walks you through the four steps below (point at your layer →
install the companion plugins → record or install your first scene → run your
first benchmark) with deep-links to each one, plus an "N of M done" readout. It
never blocks the app; dismiss it any time.

## 1. Install

Grab the latest [release](https://github.com/KelboLive/VIceBench/releases)
and run the Windows installer (`.msi` or `-setup.exe`). VIceBench is
portable: it keeps its config, scenes and run history next to the exe —
nothing is written to the registry or `%APPDATA%`.

## 2. Point it at your layer

Launch VIceBench and open the **App settings** tab:

- **Runner** — auto-detected on first run (VODKA is checked first, so an
  existing VODKA setup keeps working untouched); a manual pick always wins
  and is remembered.
- **VODKA folder** / **larp-more-better folder** / **LARPCity folder**
  (under Paths) — wherever that layer's install lives. VIceBench finds your
  `settings.ini` from it. If you don't use VODKA's launcher, leave the folder
  blank and set **settings.ini override** instead.
- **Target exe** — defaults per runner (`game_scarlett_master.exe` under
  VODKA, `larp.exe` under larp-more-better and LARPCity); change it if your
  build names the executable differently.
- **GPU for VRAM readings** — auto-picks the largest-VRAM adapter when you
  have more than one; the driver version is read from the OS (best-effort),
  so you rarely need to type either.

## 3. Record your first scene

A scene is a recorded, replayable keyboard/mouse macro — the same drive or
walk performed identically on every run, so the only thing that changes
between runs is the game build or settings.

1. Launch your layer and get to wherever the scene should start.
2. On the **Scenes** tab, click **Start recording** (or use the recording
   hotkey — `F10` by default, editable in App settings), then drive or walk
   the route you want benchmarked.
3. Click **Stop**, give it a name, and save. **Preview** replays the take
   once into the game before you commit to saving it.

Already have a scene file someone shared? **Import Scene…** on the Scenes tab
drops it straight into your list, ready to replay — no recording needed.

Leading idle time (alt-tabbing back into the game, repositioning the mouse)
is trimmed automatically. The macro replays literal input, not physics — so
for a fair comparison, always start the replay from the same checkpoint and
keep mouse sensitivity/FOV unchanged.

## 4. Run a benchmark

On the **Dashboard** tab: pick a scene, set a duration, and click **Start
benchmark**. The build tag and driver version are stamped onto every run's
record — the driver auto-detects from your GPU, and both can be overridden
under the run card's **Advanced** disclosure (the metabar shows the values in
effect). VIceBench brings the game window to the foreground, waits out the
pre-roll, plays the macro, and samples CPU/VRAM/RAM/frame time several times
a second for the whole run.

Toggle **HUD** for a small always-on-top window with live
FPS/frame-time/CPU/VRAM/hitch counts, so you don't have to alt-tab back
mid-run. Scenes that captured their starting state can skip the manual "in
position?" gate entirely with the **auto-confirm checkpoints** toggle (App
settings) — the run begins on its own once the captured state settles.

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
- **Import run…** / **Import folder of runs…** / **Export all as CSV…** —
  share runs with other people or pull whole batches in.

## 6. Companion plugins (optional)

Two small `.asi` files add **automatic scene setup**: capture a scene's
starting state once — position, weather, wanted level, weapon, god mode,
and a spawned vehicle — and have VIceBench reapply it automatically on
every later run, instead of you (or anyone loading the scene) redoing it by
hand. The app works fully without them; scenes without captured state just
show a manual "in position?" gate before Start.

They are **not part of the app**: they load into the *game* process, and
VIceBench talks to them over small JSON files in their folders. Both are
attached to every release as ready-built downloads (CI builds them from
source and signs them with ed25519; the app verifies the signature at
install), so no C++ toolchain is needed.

### Installing them

The **App settings → Companion plugins** card does it for you: it finds the game
folder (from the running game process, or VODKA's launcher config),
shows whether each plugin is already in place, and its **Download & install**
button fetches the latest release's `.asi` and copies it into the right spot —
filling in the matching Paths field on the way. Launch the game through the
layer first so the folder can be found.

What the button does, by hand:

1. **`ViceBenchNatives.asi`** — goes into the game's `mods` folder, and
   **ViceBenchNatives plugin dir** (App settings → Paths) is set to that
   folder. This unlocks teleport, weather, wanted level, weapon
   capture/re-equip, god mode, and the in-game position overlay. Works with
   or without Kerosene.
2. **`ViceBenchControl.asi`** — only needed for vehicle capture. Goes into the
   same `mods` folder, next to `Kerosene.asi` (Kerosene must be installed),
   and **Kerosene addon dir** (App settings → Paths) is set to its data
   folder. This unlocks capturing and respawning a vehicle you spawned with
   Kerosene's Vehicle Spawner. Everything else works without it.

Download failed, or no release handy? Grab the `.asi` files from the
[releases page](https://github.com/KelboLive/VIceBench/releases) and drop
them where the list above says.

Prefer building from source? See [`vicehook-plugin/README.md`](../vicehook-plugin/README.md)
and [`kerosene-addon/README.md`](../kerosene-addon/README.md).

### Using them while recording

With a plugin dir set, the **Scenes** tab gains capture controls:

- Turn on **Show position overlay in-game** to see your live coordinates
  while you walk/drive to the spot.
- **Capture Position** — stand where the scene should start.
- **Capture Weapon** — equip what the scene should start with (captures the
  one currently-equipped weapon, not a full loadout or ammo count).
- **Capture Vehicle** — reads back whatever you just spawned with
  Kerosene's Vehicle Spawner (needs ViceBenchControl). Alternatively, type
  the vehicle's name into the **Vehicle name** field — but only the 25
  catalog entries with a verified model key resolve automatically; the
  other 336 names need a manual spawn and capture first.
- **God mode** — a checkbox you tick yourself; it can't be read back from
  the game, only set.
- Optionally set a weather id and clear the wanted level.

Save the scene as usual. From then on, that scene's "in position?" gate
auto-applies everything captured — teleport, weather, wanted level, weapon,
god mode, then the vehicle — and tells you whether it worked, before the
final visual check and Start.

### One caveat

Some native calls the plugin uses are corroborated rather than verified
against current builds of the game. Test each action once somewhere safe before
baking it into a scene you trust — [`vicehook-plugin/README.md`](../vicehook-plugin/README.md)
grades every call.

## Where to go next

- [benchmark.md](benchmark.md) — the full user-facing walkthrough.
- [scene-pack.md](scene-pack.md) — building and sharing reference scene packs.
- The plugin READMEs — command protocols and per-call confidence grades.
- Stuck or seeing odd behaviour? **App settings → Error log → Export…**
  writes everything the app has logged (warnings, errors, panics) to a file
  you can attach to a bug report.