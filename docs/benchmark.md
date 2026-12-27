# The VIceBench guide

Everything VIceBench can do, in the order you'd come across it. If you only want your first result, the
[quick start](quickstart.md) is shorter.

- [Setting up](#setting-up)
- [Making scenes](#making-scenes)
- [The in-game menu](#the-in-game-menu)
- [Running a benchmark](#running-a-benchmark)
- [Reading your results](#reading-your-results)
- [Tests: finding something out](#tests-finding-something-out)
- [Keeping a comparison fair](#keeping-a-comparison-fair)
- [Game settings](#game-settings)
- [Scenes with somebody else's settings](#scenes-with-somebody-elses-settings)
- [Describing another layer in `layers.json`](#describing-another-layer-in-layersjson)
- [When something goes wrong](#when-something-goes-wrong)
- [Known limitations](#known-limitations)

VIceBench stays outside the game, the way a screen recorder does. Two small plugins add the parts that
have to happen inside it. It never changes a layer's program or the game's own files.

## Setting up

The first start shows a short checklist: find your layer, install the plugins, make a scene, run a
benchmark. Every step has a button that takes you there, and you can close it at any time.
**App settings → Troubleshooting** brings it back.

**Check my setup**, on the same page, tries out everything a benchmark needs and has a button for what
doesn't work. Do it once with the game running too: then it also checks that the game answers and that
its frames arrive.

One of its answers needs explaining. Windows only lets administrators, and one group called Performance
Log Users, record every frame, so on most PCs that's refused at first. **Allow it** puts your account in
that group. Windows asks before it does, and it counts once you've signed out and in again. Until then,
frame times come from the game's window title.

### Which layer

VIceBench goes with the layer the game last ran under. To choose one yourself, use the list at the top of
the window; it remembers your pick. VODKA Continued, larp-more-better, LARPCity and Darner are built in.
VIctory, foxhound and Ocean Drive are recognized as well, but VIceBench can't start them or edit their
settings. An additional layer is used when you pick it, or when none of the built-in ones is there.

If yours isn't found, choose its folder under **App settings → Game and plugins → Paths**.

- **VODKA Continued** carries on VODKA, which was shut down. It goes over the same folder with names of
  its own, and VIceBench takes either. The folder, scenes and runs you had under VODKA carry on.
- **Native builds.** Some layers now convert the game into a program of their own, in the install folder, where
  they used to run it from `bin`. larp-more-better does since 0.9. VIceBench finds both kinds, for any layer. After
  an update to a native build the plugins have to be installed again, because it doesn't read the old folder;
  VIceBench asks you to. Give the two different names under **Build**: they aren't the same thing to measure.
  A native build loads what's in its `mods` folder by itself. It can't start with Kerosene's `xinput1_4.dll`
  beside its program, so VIceBench leaves that out there and renames one it finds to `xinput1_4.dll.off`.
  The old plugins in `bin` get `.off` too, or the layer's launcher warns about them. Nothing is deleted.
- **Darner** goes in the game's own folder, the one with `shaders.rpf` in it. It has no launcher, so
  VIceBench starts it as a double-click would. If you start it some other way, do that once while VIceBench
  is open: it remembers how. Things you set for one window only, like `DARNER_UPSCALER`, aren't remembered,
  so put them in Darner's own settings. Its frame times need PresentMon.

### The plugins

**App settings → Game and plugins → Companion plugins → Install everything** puts it all in the right
folder. When a layer needs them again, because it's new, was updated or lost a file, VIceBench says so and
installs them with one click.

| | What it adds |
| --- | --- |
| **ViceBenchNatives** | The in-game menu, teleporting, driving, camera flights, weather, weapons and wanted level |
| **ViceBenchControl** | Bringing back a vehicle you spawned with Kerosene |
| **Kerosene** | The mod menu whose loader makes the game load every plugin here |
| **PresentMon** | The time of every single frame. It runs beside VIceBench, not in the game |

Everything else works without them. A scene without a saved start asks "In position?" before it runs. To
build the plugins yourself, see [their](../vicehook-plugin/README.md)
[pages](../kerosene-addon/README.md).

### Where things are kept

Settings, scenes and results are together in **VIceBench's folder**: the one the program is in or, where
Windows doesn't let it write there, `%LOCALAPPDATA%\VIceBench`.

## Making scenes

A scene is what every benchmark plays: the same drive, walk, fight or camera flight each time. Press
**New scene** on the **Scenes** tab.

### Plan a route on the map

The way most scenes are made, and the game doesn't have to be open. Click where the route goes. Drag a
point to move it, or click the line to add one in between. The line follows the real streets.

- **Drive:** a vehicle, a speed and a style, from calm to no rules.
- **Walk:** a pace, along the streets or the shortest way.
- **Fly the camera:** like a drone, through every stop without a corner. It looks ahead, at a spot you
  pick, from side to side or all around, and can climb or come down on the way. The first flight visits the
  places along it once to measure the ground.

**Try it now** plays it in the game without saving anything. The same map is in the game, too: press
<kbd>&#92;</kbd>, then **Plan a route** under **Create** or **Travel**.

### Record yourself

Drive, walk or fight, and every benchmark repeats exactly the keys and mouse you used.

1. Go to where the scene should start.
2. Press **Record yourself**, or <kbd>/</kbd> in the game, and play.
3. Press it again to stop. **Preview** plays it back once, so you catch a bad take before you save it.

The wait before your first key is cut off. To cut long pauses in the middle as well, set **Shorten pauses
to** under **App settings → Troubleshooting → Frame timing and stutters**. It's off to begin with:
holding one key for a long time looks the same as walking away, so set it longer than your longest
deliberate pause.

A recording repeats your input, not the physics. The work the game has to do is the same every time,
but a car can still end up a little to the left. A planned route doesn't have that problem.

With ViceBenchNatives, a recording also remembers where you went. Its … menu then has **Drive the route**
(or **Walk the route**), which lets the game's own driver follow it.

### Place camera stops, or orbit a spot

**Place camera stops** lifts the camera out of the player. Fly with WASD and the mouse, <kbd>Q</kbd> and
<kbd>E</kbd> go down and up, <kbd>Shift</kbd> is faster, and the wheel sets the speed. <kbd>.</kbd> keeps
what you see as a stop, and <kbd>End</kbd> takes the last one away. <kbd>PgUp</kbd> and <kbd>PgDn</kbd>
make the last leg slower or faster.

In the list of stops you can name them, drag them into another order, set how long each leg takes, and
jump the camera to one to check it. **Orbit a spot** circles the camera around where you stand.

The world carries on during a flight; only your character is frozen and hidden. If VIceBench ever stops
answering in the middle of one, <kbd>F10</kbd> gives you your character back. Flights from before 0.19.0
keep the movement they were made with, so their results still compare.

### How a scene starts

A scene can put everything in place by itself: where you stand, the vehicle, the weapon, the weather, the
wanted level and invincibility. A planned route does this on its own. For a recording, set it on the scene's
card before you save:

- **Capture All** takes what the game has right now.
- **Browse locations…** picks one of 1,899 mapped places and takes you there.
- **Browse…** beside the vehicle and the weapon picks from the whole list, and **Spawn now** or **Give now**
  shows you it's the right one.

A drive planned on the map starts with you at the wheel. A vehicle you captured yourself is spawned through
Kerosene and put beside you, so that scene needs Kerosene; VIceBench tells you before the run if it's missing.

With **Start without asking "In position?"** on, a scene with a saved start begins by itself, so a whole
list of them runs while you're away.

A place is **Approximate** until a run has landed there and you've confirmed it, then it's **Confirmed**.
The map has no heights, so under a bridge or inside a building you land on top of it.

### Send a scene to somebody

**Share…** in the scene's … menu copies it as a `.vicescene` file: paste it into Discord or an email.
Whoever gets it double-clicks it, or drops it on the window, and sees where it goes and what it needs
before adding it. It arrives as an identical scene. Older `.vmacro.json` files open too.

**Add scenes** also has **The reference scenes** and **Ready-made routes**, for scenes that come with
VIceBench. They never replace yours. Both packs are empty for now; see
[the reference scenes](scene-pack.md).

### Using a trainer in a recording

A recording repeats *any* key you press, and that includes a trainer's menu. Teleport with it at the start
of every leg while you record, and a long drive can't drift off its road. Write what the scene counts on
under **Starting checkpoint** and **Requires**, so others know. If several people use the same Kerosene
`bookmarks.txt`, a bookmark means the same place for all of them.

What you do with the trainer *before* you start recording isn't part of the scene.

## The in-game menu

With ViceBenchNatives in place, <kbd>&#92;</kbd> opens VIceBench's menu over the game. The key can be
changed under **App settings → Keys**.

- **Create:** plan a route on the map, or make a walkthrough, a drive, a camera route or an orbit. Each can
  be previewed, saved or thrown away.
- **Travel:** search the mapped places or point at the map. **Teleport** puts you on the ground there, car
  included. **Drive there** has the game's own driver take you: calm, fast, or getaway. Any driving key
  gives you the wheel back. **Plan a route** is here too, and **Set camera route start** marks where the
  camera route you save next starts.
- **Setup:** vehicle, weapon, weather, wanted level and invincibility. A change counts at once, and goes
  onto the scenes you save.

| | Keyboard | Controller | Mouse |
| --- | --- | --- | --- |
| Move and choose | Arrows, <kbd>Enter</kbd> | D-pad, A | Click |
| Change tab | <kbd>Q</kbd> <kbd>E</kbd> | Shoulder buttons | Click |
| Back | <kbd>Esc</kbd> | B | |
| Search a list | <kbd>Space</kbd> | | |
| On the map | <kbd>Enter</kbd> adds where you stand, <kbd>P</kbd> a place, <kbd>Backspace</kbd> undoes, <kbd>T</kbd> tries it, <kbd>F</kbd> saves it | | Scroll to zoom, drag to move, right click to take a point away |

During a benchmark the menu draws nothing and answers to nothing, so it can't cost frames.

## Running a benchmark

Pick a scene and a length on the **Dashboard**, and press **Start benchmark**. If the game is closed,
VIceBench starts it, waits for it to load, puts the scene in place and only then measures. A short scene
repeats until the time is up. If you stop early, what was measured is kept. If the game closes, the run
isn't.

A game that was only just started gets 20 seconds to settle first, and a scene that was just put in place
gets 5. Both are under **App settings → Troubleshooting → Frame timing and stutters**.

**App settings → Benchmarks** has a field for the **Build**. It's worth filling in: which version of a
layer you ran matters as much as your graphics card. VIceBench works out the driver and the exact program
by itself.

### Where frame times come from

- **PresentMon** times every single frame. Install it from **Companion plugins**, and let **Check my
  setup** allow it.
- **The window title** needs nothing installed, but only gives an average about once a second. Not every
  layer shows one.

If PresentMon stops reporting, VIceBench goes back to the window title and says so.

### What counts as a stutter

A frame that takes longer than 33 ms *and* at least twice as long as the frames around it. That way a scene
that's heavy all the way through isn't one long stutter. Both numbers can be changed.

### The HUD

A small window on top of the game with the frame rate, 1% low, stutters and whatever else you pick under
**App settings → HUD**. There you also choose its corner, size and order, and under **Keys** a hotkey for it.
The upscaler and frame generation it shows are what the game was started with, not something it measures.

### Programs in the background

VIceBench also watches how busy the rest of your PC is. If something else worked hard enough to get in the
way, the run is marked **Contaminated**. Tests, repeatability and watches leave it out. Compare still shows
it, with a warning, because there you picked the runs yourself.

## Reading your results

**History** has every run, newest first. Search it by scene, layer, build, driver or graphics card.

- **Graph** opens a run: its frame times, how they're spread, the lows as they went, and each quarter of
  the run by itself. In the spread, one narrow hump is smooth, and a long tail is stutter.
- **Tick two or more** to compare them, as a table or as lines drawn over each other. The oldest is the
  baseline; green is better and red is worse.
- **Watch for slowdowns from here**, in a run's … menu, makes it the one that later runs of that scene are
  held against.
- **Repeated runs** and **Repeatability** show how much a scene varies when nothing changed. Know that
  before you believe a small difference.

### What held the game back

Each run says whether the **processor** or the **graphics card** was the limit. That needs the graphics
card's load, which VIceBench can read on NVIDIA cards. On AMD and Intel it says it doesn't know, rather than
guess.

### Sharing results

- **Share**, on an open run, makes a picture, or a page whose graph you can still move over. Either one says which
  settings the run used. **Share this comparison** does the same for the runs you ticked.
- **Import and export**, at the top of History, brings in runs from other people, one or a whole folder,
  and writes all of yours to one table. A single run can be exported too, as CSV or JSON.
- **Look for new runs** finds the ones you copied into the folder by hand.

A run is a folder of its own under `benchmark-runs`: `run.json` with the summary, and the samples and
stutters as CSV. It holds your hardware, the build and the settings, and nothing else about your PC. One
exception: the launch summary can include the path of the settings file, and with it your Windows name. Take
that line out before you post a run folder.

## Tests: finding something out

Say what you want to know, and VIceBench makes sure the runs can answer it.

**It does these by itself:**

- **What does a setting cost?** Pick a setting, two or more values and a scene. The game only reads its
  settings when it starts, so VIceBench restarts it for each run, and puts your own settings back at the
  end. It goes through all the values before repeating any, so a PC that warms up treats them alike.
- **How much does the weather matter?** One scene in two or more kinds of weather. This needs
  ViceBenchNatives and a scene with a saved start.
- **How steady are my results?** Any of your scenes, 3, 5 or 10 times each.
- **How does my PC do?** Every reference scene, one after another.

**For these you make the change:** **Did an update change anything?** and **Something I change myself**.
**Run 3×**, or however many you chose, makes all the runs one side needs. Then make your change, restart the
game, and press it again. VIceBench keeps count and won't start a run that would spoil the comparison, such as another scene.

A test you cancel, or that's cut short, keeps what it has; **Continue** makes only the runs that are missing.

The answer is a sentence, and **See it** has the rest. A difference only counts when it's larger than the
runs vary by themselves, and that takes at least three runs of each side. Beside it there's a p-value and a
95% confidence interval for those who want them.

## Keeping a comparison fair

VIceBench checks the scene, settings, build, hardware and driver of the runs you compare, and warns when
they don't match. A few things it can't see:

- **Use the same scene file.** Recording "the same route" again is a different scene. Send the file with
  **Share…**. A run's graph shows the scene's fingerprint, so two people can check they ran the same one.
- **Start from the same place.** A recording that starts somewhere else drives into a wall. A saved start
  takes care of it.
- **Don't change mouse sensitivity or field of view** between runs of a recording that looks around.
- **Don't compare different kinds of scenes.** A drive mostly works the processor, a camera flight the
  graphics card.

If a graph suddenly goes flat, or a run is much shorter than the others, something went off script. Don't
trust its numbers.

## Game settings

Every option your layer understands, in plain words, with only the values it takes. The ones that matter
most for the frame rate come first. The game reads them when it starts, so restart it after a change.

For Darner, these are the settings it describes in its own file, which it makes the first time the game
starts. Its F1 menu in the game has more, and what you set there stays as it is.

A layer without a list of settings gets its settings file as text, saved exactly as you type it.

### When a layer adds settings

VIceBench looks for new settings every 30 minutes and says so when there are any. **New settings from the
layer** shows what was added, changed, renamed or removed. Nothing changes until you press **Apply**.

**Add new game settings by itself**, under **App settings → Game and plugins → Layer**, skips that step
when a layer only *added* settings. It's off to begin with, and never does anything during a run.

## Scenes with somebody else's settings

A scene keeps the settings and the layer it was made with. For your own scenes that changes nothing: they
run with whatever you have now, which is what makes trying a setting possible.

A scene from somebody else brings their settings along, so that you can repeat what they measured. If yours
are different, VIceBench asks you to close the game, starts it with theirs, and puts yours back exactly as
they were when the game closes. That holds after a crash, too. The run records which settings it used.

It won't do this in the middle of a test. If the scene was made on another layer, it runs with your settings
and tells you, because the two layers' settings don't mean the same.

## Describing another layer in `layers.json`

Put a `layers.json` next to `vicebench.exe`, or change the bundled `src-tauri/layers.json` when you build.
It's a list with one entry for each layer:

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

Only `id`, `display_name` and `target_exe` have to be there.

| Field | What it's for |
| --- | --- |
| `id` | A name of its own, not one of a built-in layer |
| `target_exe` | The program that runs the game |
| `caption_marker` | What comes before the frame rate in the window title. Empty: it doesn't show one |
| `install_folders`, `local_appdata_folders` | Where to look for it |
| `marker` | The files that tell it's this layer. Its program can be in `bin` here and in the folder itself in a native build |
| `launch` | How to start it |
| `registry_repo`, `registry_ref`, `registry_host` | Where its list of settings is published, if it has one |
| `settings_layout` | Where `settings.ini` is: `generic` (in the layer's folder), `launcher_config_json`, `title_id_scan` or `bundled_or_local_appdata` |
| `mods_folder` | For a layer that loads plugins itself from a fixed folder, such as `%LOCALAPPDATA%\\my-layer\\mods` |
| `mods_switch` | The settings file, and the `KEY=value` line it needs before it loads any |

Your file replaces the bundled list; it isn't added to it. If there's a mistake in it, VIceBench uses the
bundled one and tells you when it starts.

## When something goes wrong

1. **App settings → Troubleshooting → Check my setup** says what's wrong, and usually fixes it.
2. **Make a report**, right below, puts what happened, your versions and the check in one text. Your Windows
   name and your PC's name are taken out. You see it first, and nothing is sent by itself.
3. Paste it into [a new issue](https://github.com/KelboLive/VIceBench/issues/new/choose).

Every warning and error is also in `vicebench-error-log.txt`, in VIceBench's folder.

## Known limitations

- A vehicle you captured yourself is put beside you, not around you. Drives planned on the map do start at the
  wheel.
- Video memory is that of the whole graphics card. With other heavy programs open, the game's own share is
  smaller.
- Load, power, clocks and temperature are read on NVIDIA cards only.
- A weapon that's a special variant can't be given directly. The list names the one it's based on.
- The plugins are tested against a stand-in for the game. Which calls have been confirmed in the game itself
  is in [their documentation](../vicehook-plugin/README.md#confidence--test-before-you-trust-it).
