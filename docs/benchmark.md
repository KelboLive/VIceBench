# VIceBench

A standalone benchmark companion for the community Xbox Series compatibility
layers that run the game — VODKA Continued, larp-more-better, LARPCity and Darner built in, plus
any additional layer described in `layers.json`. It never touches the engine or
the title — it attaches to an already-running game process from the outside, the
same way a screen-recorder or overlay would, drives a scripted input macro so
every run repeats the same drive/walk, and records CPU, GPU VRAM, system memory,
GPU telemetry (NVIDIA only), frame time and hitches to a folder you can open,
compare, or hand to someone else.

Binary: `vicebench`, built from this repo. It is additive — building or
running it never changes anything about how any layer itself launches
or plays.

```
cd frontend
npm ci
npm run build
cd ../src-tauri
cargo tauri build
```

The resulting `vicebench.exe` is portable: drop it anywhere and it
keeps its own config, scenes and run history next to itself. Where it isn't
allowed to write, as in Program Files, it keeps them in
`%LOCALAPPDATA%\VIceBench` instead. Below, that's "VIceBench's folder".

## First run: point it at your layer

First run shows a **getting-started strip** — a quick startup scan looks for
the game exe, and a checklist confirms the game folder was found, then walks
you through pointing at your layer, installing the companion plugins,
recording or installing your first scene, and running your first benchmark,
with an "N of M done" readout. Every step jumps straight to the exact card or
row it needs; the strip never blocks the app, and every "in App settings"
mention anywhere in the interface is a working link too.

Open the **App settings** tab and set:

- **Layer** — auto-detect picks whichever layer's folder is
  found first (VODKA checked first, so an existing VODKA setup keeps
  working untouched); a manual pick always wins and is remembered. The options
  are the three integrated layers, then the additional ones from `layers.json`.
  An additional layer is only used when you pick it, or when none of the three
  is installed.
- **VODKA folder** / **larp-more-better folder** / **LARPCity folder** —
  wherever that layer's install lives. From this, VIceBench finds your
  `settings.ini` (VODKA via its `launcher-config.json`'s data folder;
  larp-more-better and LARPCity via their `data` folder) and builds a
  one-line "launch summary" for every run — VODKA's from its
  `launcher-config.json` (console preset, resolution, DLSS, ray tracing);
  larp-more-better's and LARPCity's, and VODKA's when that config is
  missing or holds nothing recognizable, from the resolved `settings.ini`
  (its path plus how many settings it holds). If you don't use the
  launcher, leave the folder blank and set **settings.ini override**
  directly instead. A layer added from `layers.json` auto-detects through
  its entry's `install_folders` / `local_appdata_folders` markers, or you can
  point **settings.ini override** at its file.
- **Target exe** — defaults to `vodka-continued.exe` (or `vodka.exe`) under
  VODKA and `larp.exe` under larp-more-better and LARPCity (each maps the title
  in-process, so there is no separate title process to watch); an added layer uses its entry's
  `target_exe`. Change it if your build names the executable differently.
The **Your hardware** card is a snapshot, not a setting: CPU/GPU/RAM tiles
plus the driver version, read from the OS (best-effort, matched against the
detected GPU name — a failed read is logged, never fatal), recorded with
every run so results stay comparable across machines.
Which adapter VRAM readings come from lives under **Frame timing & hitches**
(collapsed by default): auto-detect picks the largest-VRAM adapter, and
choosing one there pins it across restarts.

On an NVIDIA card, every sample also carries **GPU telemetry** — utilization
%, power draw (W), core/memory clock speeds (MHz), and temperature (°C) —
read straight from the driver (bundled with every NVIDIA driver, nothing
extra to install). Each field falls back to "n/a" on its own when the driver
doesn't expose it, so a card that doesn't report power draw still shows the
rest; no plausible-looking zero is ever recorded in its place. The Dashboard
and the HUD's Gpu tile show the live values, and the fields ride through
every CSV/JSON export. AMD and Intel cards don't have a telemetry source yet
— the format is generic, so one can be added later without a format change.

**Check my setup**, under Troubleshooting, tries out everything a benchmark
needs and has a button for what doesn't work. One of those needs explaining:
Windows only lets administrators and one group of users (Performance Log Users)
record every frame, so on most PCs it's refused at first. **Allow it** puts your
account in that group. Windows asks before it does, and it counts once you've
signed out and in again. Until then frame times come from the game's window title.

### VODKA Continued

VODKA was shut down, and VODKA Continued carries it on. It goes over the same
folder with names of its own (`vodka-continued.exe`,
`vodka-continued-launcher.exe`), and VIceBench takes either: the folder, scenes
and past runs you had under VODKA carry on as they are.

### Darner

Put `darner.exe` in the game's own folder, the one with `shaders.rpf` in it. It
has no launcher: VIceBench starts it as a double-click would, and it's the console
you picked in its own settings. If you start it some other way, do that once while
VIceBench is open: it remembers how, and starts it the same way for a run. Things you set only for that one window, like `DARNER_UPSCALER`, aren't
remembered; put them in Darner's own settings.

**Game settings** has the settings Darner describes in its own file,
`%LOCALAPPDATA%\darner\data\7952987A\settings.ini`. Darner makes that file the
first time the game starts. Its F1 menu in the game has more, and what you set there
stays as it is. Frame times need PresentMon.

## Describing another layer in `layers.json`

VODKA Continued, larp-more-better, LARPCity and Darner are built in. VIctory,
foxhound and Ocean Drive ship as data: VIceBench finds them, watches the right program
and puts the plugins in the folder they load mods from, but it can't start them
or edit their settings. Any other compatibility layer is described the same way. Put a `layers.json` next to `vicebench.exe` (or edit the bundled
`src-tauri/layers.json` when building) as a JSON array of entries:

```json
[
  {
    "id": "my-layer",
    "display_name": "My Layer",
    "target_exe": "game_scarlett_master.exe",
    "blurb": "One line shown in the layer picker.",
    "caption_marker": "| larp ",
    "install_folders": ["MyLayer", "Games\\MyLayer"],
    "local_appdata_folders": ["my-layer"],
    "marker": {
      "required": [["bin", "larp.exe"]],
      "any_of": [],
      "forbidden": []
    },
    "launch": {
      "launcher": null,
      "script": ["bin", "launch.ps1"],
      "launcher_args": [],
      "data_root": false
    },
    "registry_repo": "owner/repo",
    "registry_ref": "main",
    "registry_host": null,
    "settings_layout": "generic",
    "output_size_is_file_setting": false,
    "mods_folder": null,
    "mods_switch": null
  }
]
```

Only `id`, `display_name`, and `target_exe` are required; every other field
defaults. `id` must be unique and must not reuse a built-in (`vodka`,
`larpmorebetter`, `larpcity`). `settings_layout` is one of `generic` (the
default: `settings.ini` resolves at the install root), `launcher_config_json`,
`title_id_scan`, or `bundled_or_local_appdata`. `caption_marker` is the stats
suffix the layer appends to its window title (empty means no caption frame
source). `registry_repo` / `registry_ref` (plus optional `registry_host` for a
non-GitHub host) enable the upstream registry check.

`mods_folder` is for a layer that loads native mods by itself from a fixed
folder, such as `%LOCALAPPDATA%\\my-layer\\mods`; without it they go beside the
layer's program, with Kerosene's loader. `mods_switch` is a settings file and the
`KEY=value` line the layer needs in it before it loads any.

The override file replaces the bundled layer list when present and parseable
(it is not merged); a corrupt or invalid file falls back to the bundled list
and shows a startup warning. An added layer is a full runner everywhere —
picker, auto-detect, game scan, settings, and run records — with no code
change. Because it has no built-in settings list, **Game settings** opens in
the raw `settings.ini` editor described below; applying an upstream settings
list switches it to the typed editor.

## Recording a scene

A "scene" here is a recorded, replayable input macro — the driving loop
or cityscape walkthrough you want every benchmark run to perform
identically, so the only thing that changes between runs is the game
build or settings.

The **Scenes** tab opens with **Plan a route on the map** (click a drive, a
walk or a drone flight on the map, try it once, save it — the game doesn't
have to be open). Recording is underneath, under **Or make your own by hand**:

1. Launch your layer and get the camera/character to wherever the scene
   should start — the same in-game checkpoint every time.
2. Click **Record yourself**, then drive or walk the route you want
   benchmarked, keyboard and mouse both captured.
3. Click **Stop**, give it a name, and save it.

The macro replays by sleeping between the exact relative timestamps it
recorded and resending the same key/mouse events — not a physics replay,
just literal input played back, so frame-perfect determinism isn't
guaranteed, but the *scripted workload* (what's drawn, what's loaded,
how hard the camera and traffic AI work) is the same every time.

### Making this less fiddly

A few things exist specifically to cut down on recording mistakes:

- **A global hotkey** (App settings, Hotkeys, "Record a scene"; `/` by default)
  starts or stops recording from anywhere, without
  switching focus back to VIceBench. You never have to alt-tab out of
  a drive, or out of a fight in a Mayhem recording, just to hit Stop.
  The hotkey press itself is swallowed and never ends up in the scene.
- **The in-game menu** (ViceBenchNatives, `\` by default) records from
  inside the game too: its **Record** tab starts a walkthrough, drive,
  camera route or orbit, previews it, and saves it as a scene — no alt-tab
  at any point. See "The in-game menu" below.
- **Leading idle time is trimmed automatically.** Whatever gap there is
  between hitting Start (or the hotkey) and your first actual key/mouse
  input — alt-tabbing back into the game, repositioning the mouse — is
  cut from the saved recording, so it doesn't pad out every later replay
  (and every loop iteration, if the scene repeats to fill a longer run).
- **Built-in templates** for the three reference scenes in
  `docs/scene-pack.md` show up right on the Scenes tab: pick one before
  recording and it shows that scene's setup checklist inline, then
  stamps the right category/requires onto the recording automatically
  once you stop — no need to retype any of that, or keep this doc open
  in another window.
- **Preview** on a just-stopped recording replays it once into the game
  immediately, before you commit to saving it — catches a bad take
  (missed a teleport, drove off the road) right away instead of only
  discovering it was broken the first time someone tries to benchmark
  with it.
- **Share…** (in a scene's … menu) copies a scene as a `.vicescene` file, to
  paste into a chat, or saves it wherever you like. It carries the scene's
  timed input events, scouted waypoints, camera waypoints, metadata and the
  settings it was made with, so adding it gives back an identical scene with a
  matching fingerprint. To add one, double-click it, drop it on the window, or
  use **Add scenes, From files**. Older `.vmacro.json` files work too.

**⚠️ A scene is only a fair comparison if everyone starts from the same
place.** A macro that works from checkpoint A will drive off the road,
miss a turn, or idle into a wall if replayed from checkpoint B, and
mouse-look macros are sensitive to each player's own look-sensitivity
and FOV settings. Before comparing results with someone else (or with
your own past runs after changing a sensitivity setting), make sure:

- You both started the macro from the same saved location/checkpoint.
- Your in-game mouse sensitivity and FOV match, or at least that neither
  of you has changed them since the scene was recorded.
- You're both using the **same scene file** — don't re-record "the same
  route" and assume it plays out identically; share the actual file:
  **Share…** in the scene's … menu copies it as a `.vicescene` file
  (older `.vmacro.json` files still open).

If a cross-user comparison's camera clearly goes off-script partway
through (visible in the frame-time graph as a sudden flatline or a
drastically different duration), treat its numbers as unreliable rather
than as a real performance difference.

## Running a benchmark

On the **Dashboard** tab: pick a scene and a length. The build and driver are
kept with every run. The driver is read from the graphics card; both are under
**App settings → Benchmarks**. The build is worth filling in, since it affects
performance as much as the GPU itself does.
Click **Start benchmark**. VIceBench brings
the game window to the foreground, waits out the pre-roll, and then performs
the scene while it polls CPU/VRAM/RAM/frame-time several times a second:
recorded input is replayed, a camera route or an orbit is flown, and a route
with nothing recorded on it is driven by the game. Nothing is measured during
the pre-roll. Stopping early keeps the run if frame data was already captured.
If the game closes, or the scene breaks off, the run is stopped and not saved.

### Cold-launch auto-start: Start when the game isn't open yet

VIceBench always gets the game ready first: it launches it if it's closed,
waits for it to load, puts the scene in place in it, and only then measures. A
suite does the same, and if the game closes partway it launches it again for
the next scene.

If nothing is attached when you click **Start benchmark** and the scene's
layer matches your configured active layer, VIceBench doesn't just warn you
to go launch it — it launches that layer itself, the same way it relaunches
a layer for a scene recorded elsewhere (see "Creator settings" below), then
proceeds straight into the run once the game is detected. A persistent
Dashboard banner tracks it ("Launching ⟨layer⟩ for ⟨scene⟩ — the run starts
as soon as the game is detected"), and **Cancel** on that banner aborts it
before the run starts.

This is the *no-mismatch* case of the same relaunch machinery: when the
scene instead names a different layer than the one in effect (or is an imported
one with settings of its own), VIceBench still has to ask you to close
whatever's currently running first, since it can't swap layers out from
under an attached game — that existing close-then-relaunch flow is unchanged
and is covered in full under "Creator settings" below. Cold-launch auto-start
only fires on the simpler case — your layer, nothing running yet — where
there's nothing to close, so it skips straight to launching.

A cold boot gets a longer settle window than a checkpoint teleport does
before the measured run actually starts, once the game is detected: a fresh
engine still has shader/asset/engine init to finish that a checkpoint apply
(already inside a warm, running game) doesn't need to wait out. This is
**Wait after launching the game** (App settings → Troubleshooting → Frame timing and stutters,
`cold_launch_settle_s`, default **20 s** — compare **Wait at the starting spot**'s
default of 5 s), and it's measured from the moment the launched game is
first detected, not from when you clicked Start. `0` skips the wait and
starts right away.

### Frame-time source

Two options, selected in **App settings → Troubleshooting → Frame timing and stutters** (the
PresentMon exe and command template themselves live under Paths →
**Advanced paths**):

- **Window caption (default, zero setup)** — the layer already appends
  `fps`/`ms-per-frame` to its own window title several times a second;
  VIceBench reads that. Coarse (a few updates/second) but needs
  nothing extra installed.
- **PresentMon (optional, higher accuracy)** — point VIceBench at
  Intel's PresentMon executable and it captures true per-frame times
  straight from the system. The command template is editable because
  PresentMon's CLI flags differ between its 1.x and 2.x releases — check
  the version you've installed against its own `--help` if no frames arrive.
  It has to write its CSV to standard output (`--output_stdout`): the file 2.x
  writes itself can't be read until the game closes. If PresentMon runs but
  reports nothing, VIceBench goes back to the window caption and says so. **App settings → Companion plugins** can
  install it for you: a PresentMon row downloads the pinned v2.6.0 console
  build, verifies it against a pinned checksum before writing anything, and
  fills in the exe path automatically — no more hand-installing it yourself.

### Hitch detection

A frame counts as a hitch if it's slower than both a fixed floor (default
≈33 ms, i.e. a frame at or below 30 fps) *and* a multiple (default 2×) of
the typical frame time right around it — so a scene that's naturally heavier
throughout doesn't get flagged as one long hitch, only a frame that spikes
relative to what's immediately around it. Both numbers are editable in App
settings.

## Reading a run

Every run is saved to its own folder under `benchmark-runs/` (configurable):
`run.json` (summary stats, hardware, build identity, the runner layer,
settings snapshot), `samples.csv` (every per-tick reading), `hitches.csv`
(every detected hitch). `run.json` alone is enough for the History list and
Compare; the CSVs load only when you open a run's graph.

The **History** tab lists every run newest-first with its scene, build,
runner layer, date, driver and key stats (Avg FPS, 1% low, hitch count). A
filter bar above the table narrows the list by free-text search (scene,
runner, build, driver, or GPU name), a chosen scene, or a date range (all
time, last 7 or 30 days);
the strip above the table reads "N of M" while a filter is active. The list
stays fast as history grows into the thousands of runs, and Compare
selections survive filtering and scrolling.
Each row's actions are **Graph**, **Watch** and **Delete** — click **Graph**
for its full frame-time plot and stats, **Watch** to pin it as its scene's
regression baseline, or check two or more rows to open **Compare**. When
you've run the same scene more than once, a **Repeated runs** panel below
the table aggregates them (median and spread of Avg FPS, 1% low and hitches)
so a single noisy run doesn't mislead you — and each row's **Compare** button
checks that scene's last two runs and jumps straight to the comparison panel,
no checkbox hunting required. Below that, a **Repeatability** card reads
run-to-run noise for every scene run two or more times: each scene's spread
(how far its numbers vary from run to run) per metric, toned good/warn so a
noisy scene stands out. It's the same noise check a test uses,
surfaced per scene so you can see which scenes are stable enough to trust and
which need more repetitions before their numbers mean anything.

### Comparing builds

The earliest of the checked runs is the baseline, so a later one reads as
better or worse than what came before it; the
**Baseline** pill on its column is informational only, there's no
click-to-change. Every other run's numeric metrics (Avg FPS, 1% low,
hitches, duration) show as a value plus a percent delta, colored green
when it's an improvement for that metric and red when it's a regression —
hitches and duration improve by going down, fps improves by going up, so
the coloring accounts for that rather than just the sign of the delta;
the driver version is shown per column for reference, with no delta. When
the checked runs disagree on the scene replay, settings, build, hardware or
driver version, a warning banner appears above the table so a settings or
hardware difference isn't misread as a build win. A checked run flagged as
contaminated by background load gets the same treatment — see "Contaminated
runs" below.

A **Table** / **Overlay graph** toggle in the card's header switches between
that summary table and an overlay that plots the checked runs' frame-time
series on one chart, each run in its own color — so you can compare curve
shape (where a run dips, hitches, or recovers), not just the summary numbers.
It plots up to four runs (the first four checked), on an elapsed-time axis
from each run's own start, so equal-length replays of the same scene line up
tick-for-tick and a run that ends early simply stops short.

Each run's detail view also has a plain-text **Copy Summary** — scene,
runner, date, driver, Avg FPS, 1% low, hitches and duration in a few lines,
ready to paste into release notes, a PR, or a community post.

### Regression watch

**Watch** on a run's row pins it as its scene's regression baseline. Later
runs of that scene are verdicted against the pinned baseline — the History
tab's **Regression watch** card lists each watch with its baseline and drift
verdict, using the same noise-band math as a test's with one arm
pinned: within noise, or a likely-real drop (a regression) / gain
(improvement), or "not enough runs yet" — so regressions read against a
pinned reference instead of being judged by feel. A baseline whose run was
deleted says so and waits to be re-pinned; a corrupt watch file is reported
on the card rather than silently dropped.

### Contaminated runs: when background load throws off a result

Every run also samples CPU/RAM from every *other* process on the machine
(ViceBench's own helper processes — the WebView2 UI host, PresentMon — don't
count), at a slower rate than the main telemetry poll since this is a
slow-moving signal. A run is flagged **contaminated** when that background
load crosses a threshold (sustained average CPU usage, or a high peak) —
something else was competing hard enough for CPU/RAM that the run's own
numbers can't be trusted as a clean measurement of the game alone.

That flag is used differently depending on where you're looking:

- **Repeatability** and **Regression watch** exclude a contaminated run from
  their math outright — it's dropped from the noise-floor/drift comparison
  set entirely, with a count of how many were excluded so you know the
  comparison is still happening, just on fewer runs.
- **Tests** exclude a contaminated run from its arm's aggregation the
  same way, and calls it out in the fairness checklist.
- **Compare** and **shareable reports** are different on purpose: a
  contaminated run checked into Compare, or included in a **Share report** /
  **Share this comparison** export, shows a **Contaminated** pill next to
  that run instead of being dropped. Compare is explicitly "whatever runs you
  checked" — unlike the other three, it never silently removes a run you
  picked — so a fairness warning banner above the table says as much (that
  this comparison, unlike Repeatability/Watch/Tests, doesn't exclude the flagged
  run, and its numbers may not be reliable), and the pill carries the same
  explanation on hover. The weather-matrix report marks a contaminated cell
  with an asterisk instead of a pill, for the same reason.

### Sharing runs with other people

Since builds and hardware vary across everyone running any layer, a
run folder is meant to be portable:

- **Export CSV** / **Export JSON** on a run's detail panel write just that
  run: CSV writes a samples file (one row per sample) and a summary file
  (run identity, hardware, every stat, standard CSV quoting), JSON writes
  the complete run detail (record, samples, hitches, segments, probes) as
  one file — for a spreadsheet or script that only wants one run's raw
  numbers rather than a shared folder or the whole-history CSV below.
- **Import run…** at the top of History copies someone else's run folder
  (`run.json` + its CSVs) into your own history — no account, server or
  zip step involved, just files — so it shows up in your run list and can
  be checked into Compare alongside your own runs.
- **Share report** on a run's detail view (and **Share** on a test's
  verdict card) opens a shareable report laid out like the app itself —
  **Save as image** writes a PNG, **Save as HTML** writes a standalone HTML
  file whose frame-time chart stays interactive (a Flow/Bars/Dots view toggle
  and a hover tooltip, driven by a small vanilla-JS snippet — no React runtime
  needed) — ready to paste into Discord or a forum post without a screenshot.
  Every report card carries a collapsible **"Settings used"** section: the
  effective settings the run actually measured under (the full resolved
  picture — every registry value — or the editor's non-default overrides when
  the full picture isn't available), so a shared result says exactly what it
  was run with, not just the headline numbers.
- **Share this comparison** in the Compare card's header (once two or more
  runs are checked) shares that hand-picked set as one report — a table with
  a column per run, each run's Avg FPS bar scaled against the set's best —
  with the same **Save as image** / **Save as HTML** options.

A run folder carries hardware (CPU/GPU/RAM), build identity (git
describe/commit or an exe hash), and the settings.ini overrides that were
actually in effect for that run — nothing else about the machine it came
from. One caveat: for layers with no launcher-config.json, the launch
summary records the path to the resolved settings.ini, and that path can
include your Windows username — trim that line before posting a run folder
somewhere public. Still, remember the scene caveat above: an imported run
is only a fair comparison if it used the *same scene file*, starting from
the *same checkpoint*.

## Tests: finding something out

Compare answers "how did these runs differ?" after the fact. The **Tests** tab
is the prospective version: you say what you want to find out before anything
runs, and the app keeps it fair.

### The ones VIceBench does by itself

- **What does a setting cost?** Pick a setting, two or more of its values and a
  scene. The layers read `settings.ini` when they start and not again, so each
  run gets its own launch: VIceBench writes the one value, starts the game, runs
  the scene, closes the game and puts your file back. It goes through all the
  values once before it does them again, so a PC that warms up is no harder on
  the last one. If the game is open when you start, you're asked to close it
  once. So is a game that doesn't close when it's asked to. Pick weather as well
  and each kind gets a test of its own.
- **How much does the weather matter?** The same scene in two or more kinds of
  weather. Changing it needs the companion plugin and a scene that was saved with
  where it starts. The plugin can't set the time of day or the traffic, so those
  aren't offered.
- **How steady are my results?** Any of your scenes, 3, 5 or 10 times each.
- **How does my PC do?** Every reference scene once (see below).

A test shows how far it is on the Dashboard. Cancel it, and what's done is kept:
**Continue** makes only the runs that are missing. A result is a sentence, and
**See it** has it in full.

### The ones where you make the change

**Did an update change anything?** and **Something I change myself** can't be done
for you, so you make the change between runs and VIceBench keeps count. For a layer
without a list of its settings, that goes for a setting too.

A session pins one scene — by name, fingerprint, and starting checkpoint,
not just the name — plus the machine's current settings, hardware, and
driver version. It has an **axis** (what varies between arms):
**Build** (two builds, everything else pinned), **Weather**, **Settings** (one target
setting differs, everything else pinned), or **Custom** (a driver, a mod,
a config tweak — no settings check). You label each arm and set how many
runs per arm you intend to take.

Creating a session tags the next run you start with its control arm, so
the first repetition is one click away. Every run started while the
session is active is stamped with it — switch arms from the tab, or clear
the tag, and repetitions accumulate without re-picking.

Fairness is enforced at capture time, not just reported after: starting a
different scene than the pinned one — or, on the Settings axis, changing
any setting outside the target — blocks the start with an explanation.
Warn-level drift (hardware, driver, Build-axis settings) is flagged but
allowed through, and the verdict re-checks it anyway.

The **verdict** for a session aggregates each arm's eligible runs (median
Avg FPS, 1% low, 95% frame time, hitches, plus the arm's Avg-FPS spread),
deltas every arm against the control, and calls a delta beyond run-to-run
noise when the arms' Avg-FPS spreads don't overlap — a noise-band call,
not a significance test. The verdict card leads with a **headline banner**
derived from those per-arm calls: a likely-real difference outranks "needs
more runs", which outranks all-within-noise; a control-only session skips it
(nothing compared yet). A fairness checklist (scene, settings, hardware,
driver) sits above the numbers, and **Copy Summary** puts the whole call
on the clipboard for release notes or a community post. Sessions persist
in an `ab-tests` folder inside your output directory; deleting a session
leaves its runs' tags dangling but never touches the runs themselves.

Every arm's delta also carries a confidence check alongside that noise-band
call, not replacing it: a p-value and a 95% confidence interval on the mean
Avg-FPS difference, computed from the arms' raw samples (gated by the same
≥3-reps floor as the noise-band call). The verdict card shows the confidence
interval as a shaded band on each delta bar, plus a fine-print range — the
existing pass/fail noise-band call is still what drives the headline.

### Run N×: queue the repetitions as a tracked suite

Starting runs one at a time is fine for a handful, but a real session wants
several runs per arm — and between arms you change the environment (a build,
a driver, a settings value) and restart the game. **Run N×** on the
active-tagging card queues the session's remaining repetitions as a tracked
suite in one click: the Dashboard heading names the queued option
("Comparison, ⟨arm⟩"), the tagging card shows live suite progress
with a button to cancel, and the suite's completion notifies the
session's verdict — or which arms are still short of runs — instead of the
reference-suite line. When a suite finishes with an arm still short of runs,
the tag moves to the next option that needs runs, so between arms the user
only changes the environment and restarts the game, then clicks **Run N×**
again; the verdict auto-notifies once every arm has its repetitions.

## Using a trainer for deterministic checkpoints (e.g. Kerosene)

Plain input replay (above) is blind — it has no idea where the car
actually ends up, so a long scene can drift off the recorded route if
anything lands even slightly differently than it did when you recorded
it. A trainer that can teleport you to a saved position fixes this,
without VIceBench needing to touch the game's memory at all.

**Why this needs no new code in VIceBench.** A trainer like
[Kerosene](https://github.com/ACDevkit/Kerosene) is entirely keyboard-
driven — its menu opens on a hotkey (F7 under VIctory/foxhound, F6 under
darner) and is navigated with ordinary key presses, with no command line,
scripting API, or messaging of its own. VIceBench's scene recorder already
captures and replays *any* keyboard/mouse input identically — it can't
tell a trainer's menu keystrokes apart from the game's own driving
controls. So "teleport mid-scene" isn't a new feature to build; it's a
recording technique:

1. Start recording on the **Scenes** tab as usual.
2. Open the trainer's menu, teleport to (or load) your first checkpoint,
   close the menu.
3. Drive/walk that leg.
4. Open the menu again, teleport to the next checkpoint (resetting any
   drift from the leg you just drove), close the menu, drive the next
   leg. Repeat as many legs as you want.
5. Stop recording. When saving, fill in:
   - **Starting checkpoint** — e.g. `Kerosene bookmark: Highway Loop
     Start`, so anyone else loading this scene (including an imported
     community run) knows exactly where it must begin.
   - **Requires** — e.g. `Kerosene`, so it's clear a scene can't just be
     replayed on a vanilla install.

This also works for Kerosene's other capabilities, the same way — all
just keyboard input during recording:

- **Freecam/no-clip flythrough** (Kerosene's detached freecam, with its
  "clean recording mode" that hides its own overlay) gives you a scene
  with no vehicle physics or AI driving at all — pure camera movement
  through the world. Useful as a *second, separate scene category* that
  isolates GPU/rendering cost from CPU-side driving/AI cost; don't mix
  these runs with normal driving-scene runs in Compare, since they
  stress different things.
- **Time-of-day and weather presets**, set once at the start of a
  recording, remove one more source of run-to-run visual variance.
- **Traffic/pedestrian density** (Kerosene's NPC spawner/freeze/riot
  controls) can be set to a fixed state at the start of a recording for
  a more repeatable CPU-side load, instead of relying on whatever
  traffic happens to be nearby when you start driving.

**Staging a vehicle, a weapon loadout, or god mode before you start
recording.** Kerosene already has its own polished menus for all of
this — a categorized vehicle spawner, a Weapons menu, and the usual
trainer toggles. There's nothing to build here, and nothing to click
through from VIceBench: do the setup *before* pressing Start, not
during. The sequence is:

1. On the **Scenes** tab, don't press Start recording yet.
2. Open Kerosene's menu and set the scene up however you want it —
   spawn a vehicle, equip a weapon loadout, flip on god mode, whatever
   this particular benchmark scene calls for.
3. Close Kerosene's menu once you're happy with it, *then* press Start
   recording.
4. Drive, walk, fight — whatever the scene actually benchmarks — and
   stop recording when you're done.

Because nothing is captured until step 3, none of the menu navigation
from staging ends up in the macro — the recording is pure benchmark
content. The tradeoff: staging isn't recorded or replayed, so without
anything more it's on whoever runs this scene later (you on a repeat
run, someone else entirely, or the suite runner) to have the same
vehicle/weapon/god mode already in place first, by hand, every time.

**That's the manual fallback.** If you'd rather not redo staging by
hand on every run, "Automatic scene setup" below covers capturing
exactly what you just staged — the vehicle you spawned, the weapon you
equipped, whether god mode is on — and reapplying it automatically on
every later run instead, the same way position/weather already auto-
apply. Either way, write a short recipe into **Starting checkpoint**
and **Requires** too (e.g. `Kerosene bookmark: Highway Loop Start,
spawn a Banshee, equip the shotgun, god mode on`), since that's what
tells a human what this scene expects, whether or not the capture also
ends up automating it.

**For community consistency**, the single most valuable thing to
standardize is Kerosene's own `bookmarks.txt` — a plain-text list of
named coordinates. If everyone in the community drops in the *same*
`bookmarks.txt`, then a scene that teleports to `"Highway Loop Start"`
resolves to the identical world coordinate for every contributor,
regardless of how each person's save file or playthrough got them
there. Publishing one or two canonical bookmark sets alongside this
repo's scenes is worth doing before treating cross-user Compare results
as fully apples-to-apples.

## Automatic scene setup (optional): ViceBenchNatives and ViceBenchControl

Normally, a scene with a starting checkpoint shows a manual "in
position?" gate before Start — you walk/teleport there, equip
whatever you staged with Kerosene's menu, set the weather, clear your
stars, then confirm. Two small companion plugins can capture what you
set up once and reapply it automatically on every later run, so
nobody — you on a repeat run, someone else loading your scene, or the
suite runner doing ten runs back-to-back — has to redo it by hand:

- **ViceBenchNatives** (`vicehook-plugin/`) calls
  the game's own built-in functions directly (no memory offsets, no
  dependency on Kerosene) for position, weather, wanted level, the
  currently-equipped weapon, and god mode.
- **ViceBenchControl** (`kerosene-addon/`) is a
  Kerosene addon, needed only for vehicles: it watches for
  `KEROSENE_EVENT_ENTITY_SPAWNED` and remembers whatever model you
  last spawned with Kerosene's own Vehicle Spawner, then can respawn
  that exact vehicle later. The bare plugin above can't do this on its
  own — there's no native that turns a vehicle name or an
  already-spawned vehicle into the 64-bit model key spawning needs.
  VIceBench also ships a name→model-key catalog (from Kerosene's own
  vehicle list): every row's key is computed the way Kerosene verified
  against the game's whole vehicle table (the low half of MurmurHash3_x64_128
  of the lower-case name), and the computed keys are checked against every
  captured variant's own key — so every row resolves and spawns by name, not
  just the 25 with a captured key. Either way the respawn goes through the
  addon, so a scene with a vehicle needs the Kerosene addon folder
  configured; if it isn't, VIceBench tells you the vehicle was skipped
  rather than failing silently.

Prefer prebuilt files? **App settings → Companion plugins** auto-detects
the game folder, shows whether each plugin is already in place, and its
**Download & install** button installs either one straight from the latest
release — filling in the Paths fields below on the way. The same card
installs **Kerosene** itself in one click: the pinned release is verified
against its checksum and dropped beside the layer. To build
from source instead:

1. Build ViceBenchNatives (`vicehook-plugin/build.bat`) and drop the
   `.asi` into the layer's native mods folder (beside `vodka.exe` for
   VODKA, the game folder's `mods` otherwise); point App settings'
   **ViceBenchNatives plugin dir** (under Paths, Advanced paths) at it.
2. If you also want vehicle capture, build ViceBenchControl
   (`kerosene-addon/build.bat`) and drop it next to `Kerosene.asi`;
   point App settings' **Kerosene addon dir** at it. This one's
   optional — everything else works without it.
3. While recording a scene: walk or drive to the
   spot (the in-game menu shows your coordinates) — or use the in-game
   menu's
   **Travel** tab to teleport to a mapped place or be driven there instead
   of walking (see "The in-game menu" below); if the scene wants a
   vehicle, spawn it with Kerosene's own Vehicle Spawner first. Then, on
   the Scenes tab:
   - **Capture Position** — stand where the scene should start. Or the
     **"Browse locations…"** button next to it opens the bundled location
     catalog picker (1,899 named Leonida places, two-level Region →
     Category): picking a row teleports you there and makes it the scene's
     start — the plugin finds the ground and the scene records where you
     really landed (height and heading included), so the start is a spot
     somebody actually stood on. Without the plugin folder, or when the
     teleport fails, the row still stamps the scene's start from the
     catalog's `(x, y)` and the toast says which happened — "teleported"
     is never claimed for a form that was only filled in.
   - **Capture Weapon** — equip what the scene should start with
     (captures only the one currently-equipped weapon, not a full
     loadout or ammo count). Alternatively, the **Weapon name** field's
     **Browse…** button opens a searchable, category-filterable catalog
     picker over the same verified list (Kerosene's own, every weapon
     carrying its in-game ID) — search or filter to find it, then either
     **Use for this scene** (stamps the name into the field, same as typing
     it and clicking Resolve) or **Give now**, which arms it on your
     character immediately so you can confirm it's actually right before
     building the rest of the scene around it; the picker stays open, so
     trying a few in a row is one click each. All 130 weapons resolve this
     way. Unique variants aren't armable by a single give; the picker names
     the base weapon to arm instead of silently giving the wrong thing, and
     a non-resolvable row is greyed out with an inline note rather than a
     dead-end click.
   - **Capture Vehicle** — reads back whatever you just spawned
     with Kerosene's Vehicle Spawner. Alternatively, the **Vehicle name**
     field's **Browse…** button opens the same kind of catalog picker over
     the vehicle list, with **Use for this scene** / **Spawn now** in place
     of Give — every row resolves there now (each row's model key is
     computed, and the computed keys are checked against every captured
     variant's own key), so any vehicle can be spawned by name without a
     manual capture first. Either way, the respawn still uses the Kerosene
     addon, so Spawn now (and the eventual scene replay) need its folder
     configured too, same as a manual capture would.
   - **Capture Wanted Level** — reads back your current star rating.
   - **God mode** — a plain checkbox, not a capture button: there's no
     native or addon call that reads invincibility back from the game,
     so this one can only be set, never read, and you tick it
     yourself if the scene needs it.
   - **Capture All** bundles position, weapon, vehicle, and wanted level
     into the one button — each part warns on its own if its plugin
     folder isn't configured, same text as pressing that part's own
     Capture button, so a partial setup (say, no Kerosene addon dir) still
     captures everything else instead of refusing the whole bundle.
   - Optionally set a weather id and whether to clear your wanted
     level too.
   - If the scene's vehicle needs Kerosene to spawn and the **Requires**
     field doesn't already mention it, the card offers a one-click
     **"Add Kerosene"** suggestion — so the scene declares its dependency
     instead of silently failing on a machine without the addon folder.
4. Save the scene as usual. From then on, that scene's "in position?"
   gate auto-applies all of the captured state — teleport, weather,
   wanted level, weapon, god mode, then the vehicle (spawned at the
   same captured position) — and verifies the player actually landed where
   the scene was captured before telling you it worked, so you do the
   final visual check and click Start. The car is spawned beside the
   player, not with them seated in it — a driving scene starts with you
   standing next to it (see Known limitations).

A scene recorded the old way (no capture, or captured before either
plugin existed) still works exactly as before — this is additive, not
a requirement, and you can still stage a scene by hand via Kerosene's
own menu during recording instead (see "Using a trainer for
deterministic checkpoints" above) if you'd rather not build either
plugin. See `vicehook-plugin/README.md` and
`kerosene-addon/README.md` for what's confirmed
working in-game versus an educated guess worth testing once yourself.

## The in-game menu (optional): record, travel and set up without leaving the game

With ViceBenchNatives in place, **\\** (changeable in App settings) opens
VIceBench's own menu over the game, drawn by the plugin itself — so building
a scene never needs an alt-tab. Three tabs:

- **Record** — a camera route you fly yourself (WASD, the mouse, Q and E for down
  and up, Shift, the wheel for speed); also walkthroughs, drives, camera routes and orbits, each with
  preview, save-as-scene and discard. A camera route's timeline stays on
  screen while you build it.
- **Record**, **Plan a route** — the map, to click a drive, a walk or a drone flight
  on. Click adds a point (on the line: in between), drag moves one, right click
  takes one away, Backspace undoes. Without a mouse, Enter adds where you stand and
  `P` a mapped place. `T` tries it once in the game, `F` saves it as a scene.
- **Travel** — go to any mapped place, be driven there, or save a start
  point for the next camera route.
- **Setup** — vehicle, weapon, weather, wanted level and god mode. What you
  pick changes the game at once and goes onto the scenes you save.

Controls: arrows move, Enter chooses, `Q`/`E` change tab, Space opens a
searchable list of vehicles or weapons, and Esc goes back. A pad works with
the d-pad, A, B and the shoulder buttons once the menu is open. The mouse
works too: opening the menu frees the pointer, so click tabs and rows, scroll
the lists, and hold an arrow to run through values; on the map, scroll to zoom
at the pointer, drag to pan, and click a place - or any spot at all - to go
there. Closing the menu gives the mouse back.

**Travel** searches a bundled catalog of **1,899 named Leonida locations**
(imported from GTADB / Map GTA via `navanem/gta6-leonida-atlas`, CC BY 4.0 —
see `THIRD_PARTY_LICENSES.md` and the app's "Third-party data credits" card)
on a zoomable map, in a two-level Region → Category picker. Every row is
honestly labeled **Approximate** or **Confirmed**: a place is promoted to
Confirmed only once a run lands on it and passes the manual "in position?"
gate, so VIceBench earns its own confidence over time instead of claiming it
upfront. Unpositioned entries are muted and non-pickable — never an invented
coordinate.

Two ways to get there:

- **Teleport to a mapped place** — the plugin holds you over the spot until
  the ground loads, then puts you on top of it. The map data has no heights,
  so on water you land on the surface, and a place under a bridge or inside a
  building lands you on the bridge or roof. Your car comes along, and the
  scene's start becomes where you really landed.
- **Drive there** — next to Teleport on the map, the game's own AI driver takes
  the car you're in by road to the spot, in one of three styles: **Calm** (obeys
  the lights), **Fast** (weaves around traffic) or **Getaway** (no rules - it
  keeps going as long as the police are after you). The destination is snapped to
  the nearest road node, the car slows for the last 80 m, and any driving key
  gives you the wheel back at once. Adapted from Kerosene's Auto Drive under its
  MIT license.

While a benchmark runs the menu draws nothing and answers to nothing, so it
can't cost frames or show up in the picture; the menu key's press is
swallowed, so it never lands in a recording either — and pressing it
mid-recording stops the recording.

The menu needs a ViceHook with `createFont` and `drawImagePart` for its
typeface and zoomable map; older builds get Segoe UI and the whole map.
`tools/hud-assets/preview.py` makes pictures of it without the game. See
`vicehook-plugin/README.md` for the full picture.

## Creator settings: run a scene exactly as its creator did

Position, weapon, and vehicle capture (above) reproduce *where* the scene
starts. The creator-settings picture reproduces *how the game was configured*
when it was recorded — the full graphics settings, so a different runner can
reproduce the creator's run 1:1 instead of approximating it.

- **At save**, a scene captures your full settings — every value resolved to
  the file's literal value or the settings list's own default — along with the
  layer and where the settings came from. Machine-specific paths are left out.
  Capture is best-effort: a settings.ini that can't be read is announced but
  never blocks the save.
- **Your own scenes run under the settings you have now**, in the game that's
  already open. That's what makes changing a setting and running the scene
  again a comparison. What was captured is for other people.
- **A scene you import brings its maker's settings along** (the "Creator
  settings" pill). At Start, if yours are different, VIceBench asks you to
  close the game, applies them, relaunches the layer under them (VODKA through
  its own launcher; larp-more-better and LARPCity through their launch script —
  larp-more-better before 0.7 through a throwaway `-DataRoot` copy of your
  data folder, and since then through its own launcher and `lmb.toml`), waits for the game and starts
  the run. The game stays open afterwards, and more scenes with the same
  settings run in it. A scene that needs others waits for you to close it: a
  suite asks the game to close, or you if it doesn't, and carries on by itself.
- **On exit**, your own `settings.ini` goes back exactly as it was — the
  runner's settings are never permanently changed. A crash between apply and
  restore is recovered at startup; a relaunch whose game never comes back has
  a dedicated **Cancel** escape hatch that restores immediately.
- **Fairness guards**: a creator-settings run is refused during a test
  (the session pins the settings for a fair comparison — swapping pictures
  mid-session would be silently unfair), and a scene recorded on another layer
  warns and proceeds with the runner's own settings rather than handing over
  values that layer's registry doesn't share.
- **Every run records what it measured under**: the run's settings record
  reflects the creator's picture on creator runs (`ran_with_creator_settings`),
  and every run — creator or not — now pins its full settings plus where they
  came from, so two runs with identical snapshots can still be told apart by
  which settings list resolved them. The CSV export carries the same columns.

## Keeping the settings registry current

The settings lists ship built in (see [Vendored code](../README.md#vendored-code)),
but they can also update in-app — **Game settings → New settings from the layer**:

1. **Check** fetches the active runner's upstream `crates/larp-game/src/settings.rs`,
   parses it strictly (unexpected input is rejected safely, falling back to the
   built-in lists), and diffs it against what you have: added, removed, and
   changed settings, plus renamed-key pairs, each with before/after
   descriptions. For an added layer with no built-in baseline, the baseline is
   empty, so the first check lists every upstream setting as added.
2. **Review** the diff panel — nothing fetched has changed anything yet.
3. **Apply** persists the override (`registry-overrides.json` in VIceBench's folder,
   with its source URL and fetch time recorded); it fully replaces the built-in
   settings list for that runner. **Discard** throws the fetched copy away.

The built-in copies stay as the offline baseline, and every run records which
settings list resolved its settings (built-in vs override), so a run's
source is always visible.

Beyond the manual check, a **background freshness pass** re-checks every
registered layer's upstream settings list every 30 minutes and stores what it
finds. It reads the public `vicebench-feed` JSON first (one small fetch per
layer, republished by CI every 6 hours) and falls back to the layer's own
upstream file when the feed is missing, stale (older than 24h), malformed, or
mismatched — so a broken feed degrades to the manual behavior. The pass never
writes: it surfaces a per-layer badge on the settings card and a notification
when the active layer newly reports an update. The one exception is the opt-in
**auto-apply new settings** (App settings → Layer, `auto_apply_additive`,
default off): when on, a pass applies a built-in layer's upstream list without
review only when the change is purely additive — new settings only, zero
removals, zero changed values, zero renames. Anything else stays a manual
review-then-apply, added layers are never auto-applied, and nothing is written
while the toggle is off or a run is in flight.

### Raw settings.ini editor for layers with no registry

A layer with no settings list — an added layer from `layers.json` that ships
no built-in copy and has no applied override — has no typed options to render.
**Game settings** then falls back to a raw editor: the `settings.ini` text in
a monospace box, with the same path shown above it, saved back exactly as-is
(formatting and line endings preserved, no key validation). The search box,
restart banner, and typed save/reset controls are hidden in that mode;
**New settings from the layer** stays available, so applying an upstream
settings list switches the tab to the typed editor on the next refresh.

## Getting the reference scenes without recording them yourself

**Add scenes, The reference scenes** on the Scenes tab copies any community
reference scenes bundled with this build straight into your own scene
list — no recording required — and leaves your own custom scenes
exactly as they are; the two coexist. See `docs/scene-pack.md` and
`reference-scenes/README.md` for what's bundled and how that pack gets
built up over time (someone still has to record each one once, by
playing — this installs an existing recording, it doesn't create one).

## Running the whole reference suite at once

When the reference scenes are saved — either under their exact reference
names (Fast Highway Driving, Mayhem, Crowded City Walkthrough), or
marked as reference scenes by being recorded from a template or
installed from a pack — **How does my PC do?** on the
**Tests** tab runs them back to back as one tracked batch instead of three manual
Start/wait cycles. A scene flagged as reference runs even if it was
renamed afterwards, so the suite doesn't hinge on exact names.

Between scenes — and before the first one — if the scene declares a
starting checkpoint, the suite pauses on a confirmation ("in position?")
rather than replaying input from wherever the previous scene left you.
Get set up (teleport, riot mode, whatever that scene needs) and click
**Yes, start**; **Cancel them all** aborts the rest of the batch. A scene
with no checkpoint text starts immediately with no pause. With the
**auto-confirm checkpoints** toggle on (App settings), scenes whose starting
state was captured skip the pause entirely — the captured state is applied,
settles, and the run begins on its own, so a suite of captured scenes runs
unattended.

## Scout mode and route drive

A scene can carry more than its input stream. While a recording runs, the
companion plugin reports the player's position in the game world, and those
positions are buffered as **route waypoints** (scout mode). Waypoints are
pure extra info — replay uses the timed events, never these — so they never
change the scene's fingerprint, and a recording without them is still valid
(the sampler gives up after a few consecutive plugin failures rather than
spinning on a dead plugin). Scenes show their waypoint count on the Scenes tab, and a
scouted scene's waypoints render as a small **top-down path diagram** right on
the scene row — the same component the freecam waypoint editor uses — so you
can see the route's shape at a glance instead of just a count. Every point
carries its heading, so the path reads as a direction, not a scatter of dots.

**Drive route** — a scouted scene (one with waypoints) gets a **Drive route**
button on the Scenes tab. The game's own driver takes the car you're in along
the route, by road, at the speed it was recorded at. It needs the companion
plugin and you in the driver's seat of a car. Stop ends it. A scene with a
route and no recorded input, from a route pack or planned on the map, is driven the
same way in a benchmark. A drive you recorded yourself is replayed key by key
instead, because that repeats more exactly.

**Route sources** — **Add scenes, Ready-made routes** on the Scenes tab copies bundled route
files into your scene list alongside your own recordings (they carry no reference
stamp — they're yours to keep, and they never overwrite your scenes). See
`route-pack/README.md`.

**A flight planned on the map** needs no stops placed by hand. The camera goes along
it like a drone: through every stop without a corner, gently off at the start and to
rest at the end. It looks ahead, at a spot you pick (kept in the middle all the way),
from side to side or all around, and can climb or come down to another height. The
first flight visits the places along it once to measure the ground.

**Freecam flythroughs** are a different kind of waypoint — camera stops, not
route waypoints. **Start a camera route** on the Scenes tab lifts the camera
out of the player (the game-side calls are verified against the pinned
Kerosene SDK): WASD fly it, the mouse looks around, Q and E go down and up,
Shift is faster and the wheel sets the speed — a switch in the menu goes back
to walking or driving there. A stop is what's on your screen, tilt included;
it used to be where the player stood, always level. Mark it with **Add camera
waypoint** (default hotkey `.`). No timed input is recorded — just an ordered
list of places, in the order you add them. Added a stop in the wrong spot? The
**undo-waypoint hotkey** (default `End`) removes the most recently added one
without alt-tabbing out of the game; to edit the stop list in more detail,
open the pending scene's card, where every stop lists with:

- **A label field** (optional) — name a stop "Rooftop" or "Street level" so
  the list and the path diagram below it read as places, not just numbers,
  once there are more than a handful.
- **Its own leg duration** — the travel time from the *previous* stop to
  this one (so the first stop has none), editable per stop rather than one
  duration for the whole flythrough; each is clamped to the app's configured
  min/max leg length.
- **Jump** — snaps the Freecam camera straight to that stop without
  re-flying there, so checking whether stop 6 is framed right doesn't mean
  replaying stops 1–5 first. Needs the ViceBenchNatives plugin dir.
- **Move-up/move-down buttons**, a **checkbox** for multi-select, and
  **drag-and-drop reorder** — drag a stop's row to a new position (the
  up/down buttons stay as the keyboard/accessibility-friendly fallback,
  never removed in favor of drag). Checking several stops surfaces a
  **Remove selected (N)** action above the list, so clearing out a batch of
  stops recorded in the wrong spot is one confirmation instead of one
  per stop.

Both hotkeys are off only if cleared in
App settings — they ship on by default, in the same rarely-trainer-bound
cluster the recording hotkey's `/` default sits in. On playback the camera
flies the route like a drone — through every stop without a corner, gently
off at the start and to rest at the end, leaning into its turns — while the
game world keeps simulating; only your character is frozen/hidden, AI and
traffic are untouched. Scenes recorded before 0.19.0 keep the ease glide they
were recorded with, so their results still compare. A saved freecam scene gets
a **Try it in the game** action (behind the row's **"…"** menu) that plays the
flythrough (Stop ends it). **Generate Orbit Here** computes a geometric orbit
around your current position (12 stops by default, radius/height/point-count
overridable) entirely in-app.
On-screen messages confirm each action — including naming the add-waypoint
hotkey (or warning that none is set) the moment a flythrough starts — and an
F10 failsafe (a direct key check, independent of the app and not the
configurable recording hotkey above) restores the player if the app hangs
mid-session.
*The plugin's own behaviour is tested against a stand-in for the game, not in the
game itself.*

## CPU/GPU-bound bottleneck verdict

Every tick is classified **CPU-bound** or **GPU-bound** over a rolling window
(~1 s buckets, with readings taken about 20 times a second), so a single noisy
tick can't toggle the verdict — it takes a few consecutive matching windows
(~3 s) to flip. The result rides the Dashboard stat tiles as a live
**bottleneck badge** and every run's summary (`BottleneckSummary`), so you can
see what actually limited a run rather than inferring it from a low FPS
number. It's only meaningful when GPU utilization has real data (an NVIDIA
card with a correctly matched GPU); on AMD/Intel, or if GPU telemetry
degrades mid-run, a tick classifies as **Unknown** rather than guessing a
verdict from the CPU percentage alone. The live badge adds its own short
settle period (3 windows) so the display doesn't flicker tick-to-tick.

## Live HUD, trimming pauses, and distribution view

- **HUD** toggle on the Dashboard opens a small always-on-top window
  with live FPS/frame-time/CPU/VRAM/hitch count, so you don't have to
  alt-tab back here mid-run to check progress. Closing its window turns
  it off; re-opening it from the Dashboard is instant. On an NVIDIA card
  a **Gpu** tile adds live utilization, power, clocks and temperature.
- **Keyboard shortcuts** — a button at the bottom of the sidebar (or the
  `?` key, skipped while typing in a field) opens a panel listing every
  global hotkey, grouped by Scene recording, Freecam camera path, In the
  game, and HUD overlay. Bindings are read live from App settings,
  so a remap shows up immediately; an unset hotkey reads "Not set" rather
  than being left off the list.
- **Graphics pills** on the HUD show the configured graphics the game
  launches with — the upscaler + its mode (DLSS/FSR/XeSS + quality tier;
  DLSS at native reads DLAA) and frame generation + its generator — read
  from the cached `settings.ini` overrides. A "Graphics pills" checkbox
  (App settings → HUD overlay, `show_graphics`, default on) hides the row.
  These reflect configured state, not runtime-verified values.
- **Trim long mid-recording pauses** (App settings → Frame timing &
  hitches, "Mid-recording idle trim") collapses any single gap longer
  than a threshold you set down to a fixed short gap, so stepping away
  mid-recording (adjusting a trainer menu, waiting on a load) doesn't
  bake a long idle stretch into the replayed macro. Off by default (0 s).
  This is a real tradeoff, not a pure win — a long stretch where you're
  just holding a key down with no new input looks identical to having
  walked away, so set it comfortably above your longest *intentional*
  pause.
- History's detail view has a **Time series / Distribution** toggle —
  Distribution renders the same per-frame samples as a histogram, which
  often reads "how janky was this" more plainly than the raw trace: a
  tight single hump is smooth, a long tail or second hump is stutter.

## Verifying a comparison is actually fair

Every run carries a `scene_macro_hash` — a hash of the replayed input
events, independent of the scene's display name — plus a settings
snapshot, so two silent ways a comparison can go wrong can in principle
be checked:

- **Different recording, same scene name.** Two runs can both say
  `scene_name: "Mayhem"` while their macro hashes differ — they didn't
  actually replay the same input, so their numbers aren't comparable.
- **Different settings.** If two runs don't agree on resolution,
  upscaler, or ray tracing, an FPS delta between them is driven by a
  settings difference, not a hardware or build difference.

Both pieces of data are recorded in every run's `run.json`, and the
Compare panel now surfaces them: when the runs you've checked disagree on
the scene macro hash, settings snapshot, build, hardware, or driver
version, a warning banner appears above the comparison table so you don't
read a settings or hardware difference as a build or hardware win. The
table itself is still just clean numbers — the warning is the guard.

## Bulk import and export

- **Import folder of runs…** on History imports every subfolder
  containing a `run.json` in one go (for a shared batch of runs rather
  than one at a time), reporting how many imported vs. were skipped.
- **Export all as CSV…** writes every run in your history to one CSV
  file (one row per run, every stat column plus hardware/build/runner/
  settings identity) — for spreadsheet analysis or sharing a full dataset
  rather than one run at a time.

## Verifying a scene is byte-identical across contributors

Every saved scene has a fingerprint (of its recorded input events only —
name, category and notes don't affect it), and every run records the
fingerprint of the scene it actually replayed. Two contributors can confirm they're
running the literal same recording — not just a scene with the same name —
by comparing this hash before treating their results as comparable. The
fingerprint is carried in each run's `run.json` and shown on the History
tab's run-detail panel (open a run with **Graph**), so you can verify one
without digging through the run folders.

## When something goes wrong

Every warning and error the app hits is written to `vicebench-error-log.txt`
in VIceBench's folder:
in-app notification warnings and errors, crashes, and command-level errors
the UI reports. **Make a report**, in App settings under Troubleshooting, puts
the end of it together with the setup check, your versions and your settings. Your
Windows name and your PC's name are taken out, and nothing is sent by itself: you
see the text, and can copy it for a bug report or save it.
A log that can't write its own file still leaves a trace on stderr.

## Known limitations

- PresentMon's exact CLI flags are not pinned to a specific version in
  this guide — the editable command template exists because of that;
  check your installed PresentMon's own `--help` if it doesn't produce
  output.
- VRAM reporting covers the system's local video memory, not strictly
  per-process — on a machine running other GPU-heavy applications at the
  same time, treat it as an upper bound rather than an exact figure for the
  benchmarked process alone.
- The input macro is a literal input replay, not a deterministic
  simulation replay — see the scene-recording caveats above.
- The frame-time histogram and distribution view describe the frames
  that happened, not a rigorous statistical estimate — the bins are simple
  and fixed-count, fine for "does this run have a stutter problem" at a
  glance, not for publication-grade analysis.
- A scene's vehicle is spawned beside the player, not with the player
  seated in it. The respawn creates the car at the captured position, but
  nothing puts the player inside it: there's no confirmed enter-vehicle
  function to call yet, and the spawned car's ID isn't passed back to the
  plugin that would need it. A driving scene therefore starts with you
  standing next to the car rather than in the driver's seat.
