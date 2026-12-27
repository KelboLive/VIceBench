# Changelog

All notable changes to VIceBench are documented here, newest first. The
format loosely follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/);
every release is tagged `vX.Y.Z` and published on
[GitHub Releases](https://github.com/KelboLive/VIceBench/releases).

## [0.20.0] - 2026-12-26

The layers release. Darner is built in, VODKA Continued takes over from VODKA, and the new native builds are recognised for every layer. VIceBench finds more by itself, says when a layer needs its plugins again, and can check your whole setup and fix what's wrong. **Both plugins changed**: after updating, close the game and use **Install everything** in App settings.

### Added

- **Darner is built in.** VIceBench finds it by itself, checks its folder, and starts it for a run. Start the
  game with it once while VIceBench is open: it remembers how. Game settings has menus for the
  settings Darner describes in its own file.
- **VODKA Continued takes over from VODKA**, which was shut down. Its new program and launcher are recognised, and its
  settings list comes from the new project. A folder with the last VODKA in it still works, and your scenes and past
  runs carry on.
- **Native builds are recognised, whichever layer they're from.** Layers are starting to ship the game as a program of its own.
  VIceBench recognises one by its files, puts the plugins in the `mods` folder it reads, and leaves out Kerosene's
  loader, which can stop such a build from starting. The old plugins in `bin` are set aside, so the layer's launcher
  doesn't warn about two sets. Tried with larp-more-better 0.9.1.
- **Check my setup** (App settings, Troubleshooting) tries out what a benchmark needs: the layer, the game's settings,
  the plugins, saving, frame times and the graphics card. It says in plain words what's wrong, with a button that
  fixes it.
- **Every PC can record exact frame times.** Windows only lets some accounts do that. **Allow it** gives yours the
  right; it counts after signing out and in again.
- **Report a problem** puts versions, the check, logs and settings in one text, without your Windows name or your
  PC's. You see it first, and one click copies it and opens an issue on GitHub. Nothing is sent by itself.
- **VIceBench says when a layer needs its plugins again**, and installs them with one click: after a change of layer, when
  part of Kerosene is missing, when they're from another version, or when Darner would load two sets of them. It also says when the open game still
  runs the old ones and needs a restart.

### Improved

- **The in-game menu says what things do.** The Record tab is called **Create**, since every kind of scene is made there,
  and **Plan a route** is under Travel as well. **Save start point** is now **Set camera route start**: it never
  applied to other scenes, as it used to say. An orbit's pace, the vehicle, weapon and camera tilt have
  plainer names, and the menu says when it isn't connected to VIceBench. Its mouse pointer is about as large as Windows' own.
- **Better driving.** On a straight road the driver looks up to 400 m ahead instead of braking for the next point of the
  route, so the higher speeds make a difference. **Fast** steers around parked cars and people too, and stops for
  what it can't get around, where it drove into them. VIceBench also watches the road ahead and slows the car
  down for whoever is in front, except in a Getaway. After a drive the game shows the average and the highest speed.
  Scenes that drive Fast take another line than before: don't compare their runs with older ones.
- **Motorcycles finish their routes.** The rider holds on in a crash. If he's thrown off anyway, he's put back on and
  the drive carries on, where it used to end with him sitting there. Getting out yourself still ends it.
- **A new flight gets ready behind a screen.** The player is taken to every point first, to measure the ground, which
  looked like a glitch. The screen says what's going on and how far along it is.
- **Messages stay long enough to read.** How long depends on their length, warnings and errors stay longer, and one the
  pointer is on doesn't go away. The same in the game.
- **VIceBench does less during a run**: fewer looks at what's running, and nothing is sent again that didn't change.
- **A long history opens faster**, and a finished run no longer has all the others read again.
- **The guides are rewritten**: a short README, and one page for how everything works.

### Improved

- **The in-game menu says what things do.** The Record tab is called **Create**, since every kind of scene is made there,
  and **Plan a route** is under Travel as well. **Save start point** is now **Set camera route start**: it never
  applied to other scenes, as it used to say. An orbit's pace, the vehicle, weapon and camera tilt have
  plainer names, and the menu says when it isn't connected to VIceBench. Its mouse pointer is about as large as Windows' own.

### Fixed

- **Try it now drives the route when ViceHook runs copies of the plugins.** Opening the in-game menu made Windows load a
  second copy of the plugin, which ended the drive as the menu closed. Only one runs now, whoever loads it.
- **A flight ends with your feet on the ground.** The game drops the ground under the player while the camera is far away,
  so they fell when it ended. They're held until it's back.
- **Other tools no longer stop the frame timing.** VIceBench's PresentMon had the name that all of them use by default.
- **Settings, scenes and results are saved on every PC.** Installed in Program Files, VIceBench could save nothing with a
  normal Windows account. It uses your own app data folder then, and brings along what an older version left.
- **Both plugins work from a folder with any name**, also in other alphabets and with very long paths.
- **The in-game menu stays connected when ViceHook runs copies of the plugins**, and spawning a vehicle works then too.
  The folder of those copies no longer stays in your settings after the game closes.
- No more stripes in the dark background behind the in-game menu.
- The overlay graph compares runs from each one's own start, and the frame graph's times are right at any sampling rate.
- **Buttons that can't be used yet look like it.** They looked ready and did nothing. **Try it now** says that it needs the
  game running.
- **Look for new runs** in History reads the folder again.
- Picking a layer VIceBench hasn't found yet searches for it at once, instead of after up to two minutes, and goes with
  the Darner beside the game instead of one left in Downloads.
- App settings shows the plugins as installed right after they are.
- The installer no longer brings a maintainer's tool, `feed_publish.exe`.

### Known issue

- In a native build with frame generation on, the game can look choppy while the in-game menu is
  open. Close the menu before a benchmark.

## [0.19.0] - 2026-12-25

The scene release. Scenes are files you can send: **Share…** copies one as a `.vicescene` file you paste into Discord or an email, and whoever gets it sees where it goes on the map and what it needs before adding it. Planning a route on the map is the way most scenes are made now — in the app and inside the game, with Drive, Walk or Fly, tried once before saving. The camera flies like a drone: through every stop without a corner, gently off and to rest, leaning into its turns. Routes follow the real streets — 480 km traced from the full-size map — and drives keep moving instead of braking at every point.

### Added

- **Sharing a scene is copy and paste.** **Share…** in a scene's menu copies it as a file: Ctrl+V puts it in Discord
  or an email. It's offered right after saving a planned route too, in the app and in the in-game menu, and tells
  you when a flight should be flown once first.
- **Scenes open with a double-click.** They're `.vicescene` files now, which Windows opens in VIceBench. Dropping
  them on the window works as well, several at once. The older `.vmacro.json` files still open.
- **See a scene before you add it.** Where it goes on the map, how long it takes, the vehicle, driving and weather,
  what it needs with a link to install it, and what it will be called. A route or flight can be tried first.
- **Plan a route on the map, inside the game.** The in-game menu's Record tab opens with it: click where the
  route goes, drag a point to move it, click the line to add one in between, right click to take one away. Pick
  Drive, Walk or Fly and how, try it at once, and save it as a scene, all without leaving the game. It works
  from the keyboard and a controller too: add where you stand, or any of the mapped places.
- **The camera flies like a drone.** It passes every stop without a corner, sets off and comes to rest gently,
  and leans into its turns. It can look ahead, keep one spot in the middle all the way, sweep from side to
  side or turn all the way round, and climb or come down as it goes. Camera routes and orbits you make from
  now on fly this way as well. Older scenes keep the path they had, so their results still compare.
- **Try a route before you save it.** "Try it now" on the map runs it in the game and keeps nothing. The ground
  under a flight is only measured where it hasn't been yet.
- **On the map**: undo, going the other way round, and points added in the middle of a route.

### Improved: finding the way

- **Routes follow the real streets.** The roads on the map were a grid of 24 metre squares with gaps in the
  bridges. They're traced again from the full-size map: 480 km of road with its junctions, highways that go
  over a street without meeting it, and the way each side of a highway goes. A route takes the short way
  without pointless turns, and carries on through a point instead of turning round on it. It shows while you
  drag a point, too.
- **Drives keep moving.** The whole route goes to the game's driver at once, so the car no longer brakes at
  every point along it. Each point is in the middle of a street, never at a junction, and on the side of the
  road the car is going, so it no longer turns back to reach one on the oncoming lane.
- **A car that gets stuck gets out.** It tries the next point, then it's put back on the road where it is.
  A point it can only circle is left out.
- **The map says when no road leads to a point**, such as one on an island. Its picture has the newest streets.

### Changed

- **The keys VIceBench listens for do one thing per press.** Holding the record key no longer starts and stops over
  and over, and letting go of it isn't part of the recording any more. The two that make a camera leg longer or
  shorter still repeat while held.
- **Vehicles, weapons and places are picked in the same list.** Typing goes back to the best match, the row Enter
  picks is marked, vehicles that can be used come first, and the list fits a small window.

### Fixed

- **Picking another scene during the countdown** no longer starts it from where the last one was being set up.
- **A new output folder** is used for tests and watches at once. They went to the old one until the next start, and
  then seemed to be gone.
- **Saving the app's settings** keeps the scene you had picked.
- **The layer can't be changed while a game VIceBench started for a scene is open.** It lost track of that game and
  could put your settings back too early.
- **One message for one problem.** Every warning was followed by another that said a new error was logged.
- **Dialogs are above everything else.** The layer button showed through them.
- **Camera stops can be dragged into another order on Windows.** The window kept every drag to itself.
- **Adding a scene someone sent you never replaces one of yours.** With exactly the same name it did, without a
  word. It gets a number now ("Coast drive 2"), and adding the same file twice says you already have it.
- **Weather changes show.** Right after asking for a new weather, the plugin told the game to stop updating it, so
  the sky could stay as it was, for that change and for every one after it. Weather now changes at once and is put
  back if something else changes it. The in-game menu can give it back to the game, starts out saying that it's the
  game's own, and tells you when the game wouldn't take one.
- **VIceBench always finds its plugin in the game.** It asks Windows which copy the running game has loaded,
  and talks to that one, whatever folder is set. The in-game menu could open and spawn vehicles while nothing
  that needs VIceBench worked, because the two were looking in different folders.
  If the loaded one is from another version, it says so, with a link to update it.
- **VIceBench no longer freezes, and then closes, when you press Start and the game doesn't answer.** It
  waited for the plugin with the whole window, up to a minute. Setting a scene up, teleporting, capturing and
  recording now happen beside it, and Cancel works meanwhile. A plugin that isn't loaded is noticed after 10
  seconds instead of 45.
- **With two copies of a layer, VIceBench goes with the one you're playing.** It used to stay with the first
  one it knew, so the plugins went into a folder the running game never looks in, and scenes stopped with
  "the plugin never received the command". That message now says what to do, with a link to the plugins.
  Picking another folder by hand moves the plugins along with it too.
- **"All Set" means the game loads the plugins too**, not only that their files are there. A missing loader
  now shows, and Install everything puts it back.
- **The error log says "The game closed"** when it did, not that PresentMon exited unexpectedly.

### Changed

- **New scene starts with the map.** Planning a route there is the way most scenes are made, so it comes first.
  Recording yourself, placing camera stops and orbits are underneath, for making your own by hand.
- **A camera route is flown.** Building one lifts you out of the player: WASD fly, the mouse looks, Q and E go
  down and up, Shift is faster and the wheel sets the speed. A stop is what's on your screen, tilt included; it
  used to be where the player stood, always level. A switch in the menu goes back to walking or driving there.
- **The mouse works in the in-game menu, in every layer.** The menu takes the mouse for itself while it's
  open, so the camera keeps still behind it. It used to ask the layer to let go of the mouse, which newer ones
  don't.
- **The in-game menu says how to change a vehicle or a weapon**: the arrows go through them, Space shows all of
  them. WASD works as well.

## [0.18.0] - 2026-12-24

The plain-language release. **Tests** replaces A/B testing and the Dashboard's Automation panel: say what
you want to find out and VIceBench makes the runs and answers in a sentence. The Dashboard is rebuilt around
one big Start button and how it went last time, App settings grows five pages and a search over all of them,
and a finished run says how it went instead of where it was saved. Plain names replace the technical ones
throughout, and recording a scene is three short steps.

### Changed

- **Tests** replaces A/B testing and the Dashboard's Automation panel. Say what you want to find out
  (what a setting costs, whether an update changed anything, how much the weather matters, how
  steady your results are, how your PC does) and VIceBench makes the runs and answers in a sentence.
  A test that was cut short carries on where it stopped. Repeating several scenes now does each the
  same number of times.
- **The Dashboard** is what's next, one big Start button and how it went last time. While a benchmark
  runs, it's the frame rate, how long is left and what's holding the game back.
- **App settings** has five pages and a search over all of them. Build and driver are there now, under
  Benchmarks.
- **A finished run says how it went**: "Downtown Drive: 95 fps. 4% faster than last time.", with
  **See it** to open it. It used to say which folder it was saved to.
- **Comparing runs is where you look for it.** Tick two or more in History and **Compare 2 runs**
  appears; it used to be behind a tab further down.
- **History shows twice as many runs.** Watching and deleting one moved behind "…".
- **Plain names** for what used to be technical: Layer check, New settings from the layer, and every
  timing setting. The top bar says whether the game is running.
- **Recording a scene** is explained in three short steps, for the in-game menu.
- **Game settings** says what each setting does in a few words that fit. The info button is only
  there when there is more to read.
- Every remaining mention of a missing plugin has a link that installs it.

## [0.17.0] - 2026-12-24

The easier-to-use, self-updating release. VIceBench updates itself: the sidebar says when a new
version is out, one click shows what's new and one more installs it and starts it again — checked
against VIceBench's own signing key, and never during a running benchmark. The in-game menu works
with the mouse (click tabs and rows, scroll, and zoom, drag and click the map to go anywhere),
gains **Drive there** beside Teleport in three driving styles — Calm, Fast and Getaway — and the
Scenes tab grows a map **planner**: click a route and the game drives it, walks it or flies the
camera along it, with nothing to record and no open game. VIctory, foxhound, Ocean Drive and
darner can be picked as layers and measured, VIceBench finds the game by itself, **Install
everything** puts Kerosene and both plugins in place in one click, and the Dashboard settles into
a single calm status strip.

### Added

- **VIceBench updates itself.** When a new version is out, the sidebar says so. One click shows
  what's new; one more installs it and starts it again. Scenes, runs and settings stay. Every
  update is checked against VIceBench's own signing key first, and it waits for a running
  benchmark. App settings has "Check now", and a switch to stop looking at startup.
- **The in-game menu works with the mouse.** Opening it frees the pointer: click tabs and
  rows, scroll the lists, and hold an arrow to run through its values. On the map, scroll to zoom
  in on the pointer, drag to move, and click a place, or any spot at all, to go there. Closing
  the menu gives the mouse back.
- **The in-game menu moves.** It fades in and out, the highlight glides from row to row, and the
  map shows where you are and how far away the place you picked is.
- **Drive there** sits next to Teleport on the in-game map, with three driving styles. The car
  drives a getaway for as long as you're wanted.
- **Plan a scene on the map.** Click a route in the Scenes tab and the game drives it, walks it
  or flies the camera along it, in a preview and in a benchmark. Nothing to record, and the
  game doesn't have to be open. A flight measures the ground once, the first time, and then
  clears every hill and building on the way.
- **VIctory, foxhound, Ocean Drive and darner** can be picked in the Runner list as
  additional layers. VIceBench measures them and installs the plugins where they load mods. Start the game yourself: launching
  them and editing their settings isn't there yet.
- **VIceBench finds the game by itself.** Start it once, from wherever you unzipped it, and the
  folder, the program to watch and the settings file are set. It also looks where the launcher
  registered itself, and through Downloads, Desktop and your drives. A folder that moved is found again.
- **Install everything** puts Kerosene and both plugins in place with one click, in the right
  order. With the game open, it finishes when you close the game.
- **Recorded drives start at the wheel.** A drive remembers the vehicle it was recorded in.
  Every run puts you back in one like it, at the exact start, mended and standing still.
- **Camera routes, orbits and generated routes run as benchmarks.** They could be previewed,
  but a benchmark of one measured a camera standing still.
- **Looking around is recorded as mouse movement**, which is what the game reads. Recordings
  made before this only have cursor positions: record them again if they turn the camera.
- App settings says when the plugin in the game is from another version, and updates it.

### Changed

- **Scenes starts with your scenes.** Each has **Benchmark**, which picks it, starts it and shows it
  running. Renaming, sharing and deleting are behind "…", and making one is behind **New scene**.
- **Game settings fits a screen.** What moves your FPS most comes first, every setting is one line,
  and the details open from its info button. **Only what I changed** shows just that.
- **A/B testing asks what you want to compare:** a setting, a version, or something else.
- **Runs say how they went:** "4% faster than last time", in History and on the Dashboard. The
  buttons on a run have names, and importing and exporting is one menu.
- **App settings save by themselves**, with an undo. Drag the HUD's tiles into order.
- "Runner" is called layer everywhere, and hitches are called stutters.
- **A missing plugin is one click from installed.** Every tag, warning and message about one takes you
  to it in App settings, with Install everything ready.
- **A calmer Dashboard.** The frame rate and its lows, the runner, the scene and the run clock
  are shown once, at the top. One status strip replaces two.
- **Everything that runs unattended is under Automation:** the weather runs (Run Matrix before) and
  the reference scenes moved in, next to Repeat, Setting sweep and Weather × setting.
- **Where you are is in the in-game menu**, instead of a separate overlay to switch on.
- Getting started has four steps: the two about the game's folder are one.
- The plugin folders in App settings are under Advanced paths. Installing the plugins sets them.
- **Hotkeys have a card of their own** in App settings: click one and press a key. It tells you when a
  key does two things, and shows keys as they're printed on the keyboard.
- **Your own scenes run under your current settings, in the game that's open.** Every run of
  a scene you had saved used to ask you to close the game, and put its old settings back.
  Only imported scenes bring settings along now.
- **The game is ready before anything happens in it.** VIceBench launches it, waits for it
  to load, puts the scene in place, then measures. A suite can start from a closed game,
  waits when a scene needs other settings, and survives a crash.
- **Orbits and camera routes glide** at an even speed that doesn't depend on the frame rate,
  and orbits look at what they circle.
- **Drive route** hands the car to the game's own driver.
- The lead-in before a run is no longer measured, so averages can be slightly lower than in
  earlier versions.
- VODKA's settings list is read from its new address. Its controller options are left out.

### Removed

- The scripted route generator (`generate_route_scene`). **Plan a scene on the map** does it better.

### Fixed

- The layer you pick is remembered right away. It used to be forgotten unless App settings were
  saved afterwards.
- Starting another scene while one was waiting on "In position?" left that question up during the
  run.
- Links to a setting in a closed part of App settings go to it. They used to only open the part.
- **Settings no longer reset over one unknown layer.** A settings file, run or scene that named a
  layer VIceBench doesn't know couldn't be read at all. Damaged settings are kept in a copy.
- **PresentMon's readings no longer fill the disk.** Every frame went to a temporary file for as long
  as the game was open.
- **The frame source stays the way you set it**, and going back to PresentMon works.
- Long runs no longer use more and more CPU for the live 1% low.
- Opening VIceBench twice shows the one that's already open. Two copies overwrote each other's
  settings and both answered every hotkey.
- Two saves at the same moment can't damage a file or undo each other.
- Vehicles spawned from the in-game menu are cleared away by the game once you've left them.
- **Current VODKA releases work again.** VIceBench looked for the program, launcher and config file
  of older ones, so it couldn't find VODKA, start it or see it running.
- **Plugins only go to the layer in effect.** A custom layer could get them in VODKA's folder, and
  after switching layers VIceBench kept talking to the last one's.
- **Opening the in-game menu no longer switches noclip on.** F11 is Kerosene's Noclip key too.
  The menu opens with **\\** now. Recording moved from Insert (ViceHook's key for reloading
  plugins) to **/**, and adding a camera stop from Home (Kerosene's Spooner) to **.** Keys you
  chose yourself stay as they are.
- **Live stats and benchmarks work with PresentMon installed.** PresentMon keeps the file it
  writes locked until the game closes, so no frames arrived. VIceBench reads them another way
  now, and falls back to the game's window title if PresentMon reports nothing.
- **Kerosene and the plugins install on larp-more-better and LARPCity while the game is
  closed.** It said the game folder wasn't found. With VISE installed they go where VISE loads
  them from, and VISE's own files are left alone.
- PresentMon no longer opens an empty console window during a run.
- **Updating the in-game plugin works.** VIceBench downloaded the plugin of the latest release,
  which could be another version's, and then went on saying it needs updating. It carries its
  own now, and doesn't need the internet to install it.
- **larp-more-better 0.7 and newer works again.** It has its own launcher and keeps its
  settings in `lmb.toml` now, and runs a different program on AMD Zen 5 processors. VIceBench
  finds it, reads and changes those settings, launches it and sees it running. Everything
  else in `lmb.toml` stays as it is. Older versions keep working.
- A captured start was only applied when the scene also had a starting checkpoint written
  down.
- A game launched by VIceBench had to be closed before every further run, and stopped a
  suite after its first scene.
- A run whose game crashed was saved as a finished one.
- **Settings sweeps measured the same setting every time.** They changed settings.ini with
  the game open, and the layers only read it when they start. Every value now gets its own
  launch, which also means any setting can be swept. Sweep and weather × setting results
  from earlier versions don't show what they say: run them again.
- Settings saved with the game open were recorded as the ones a run was measured under. The
  app now says the game has to be restarted, and leaves them out of the record until it is.
- Settings changed in the game's own menu weren't noticed: Game Settings showed the old
  ones, saving there undid the change, and runs and A/B sessions were stamped with them.
- "None (Free Drive)" was offered as a scene, but wouldn't start.
- Stopping a replay left the keys it was holding down.
- A flight that couldn't start left the app thinking one was still under way.
- The end of a run could hang on a late batch from PresentMon.
- Route drawings were stretched, and their direction marks mirrored. The activity bars on
  scenes were made up, and are gone.

## [0.16.0] - 2026-12-23

The stay-in-the-game release. VIceBench's own menu opens inside the game — press **F11** —
so building a scene never needs an alt-tab: record a walkthrough, drive, camera route or
orbit, travel to any of 1,899 mapped Leonida places (teleport to the ground there, or have
the game's own AI driver take you), and set up vehicle, weapon, weather, wanted level and
invincibility, all without leaving the game. The whole app UI is restyled to match the
in-game HUD — Manrope type, one teal action colour, switch controls, soft-fill cards — the
game auto-launches on Start, and a bundled location catalog with honest Approximate→Confirmed
promotion lands alongside the travel features.

### Added

- **In-game menu** — `F11` (changeable in App settings) opens VIceBench's own menu over the
  game, drawn by the `ViceBenchNatives` plugin, so building a scene never needs an alt-tab.
  **Record** walkthroughs, drives, camera routes and orbits, each with preview, save-as-scene
  and discard; a camera route's timeline stays on screen while you build it. **Travel**
  searches 1,899 mapped places on a zoomable map and lands on the ground there, has your car
  drive you, or saves a start point for the next camera route. **Setup** sets vehicle, weapon,
  weather, wanted level and invincibility — applied at once and carried onto the scenes you
  save. During a benchmark the menu draws nothing and ignores its key, so it can't cost frames
  or show up in the picture, and a recording can't pick up menu keys.
- **Bundled location catalog** — 1,899 named Leonida locations (imported from GTADB / Map GTA
  via `navanem/gta6-leonida-atlas`, CC BY 4.0) a scene's starting position can be picked from,
  in a two-level Region → Category picker. Every row is honestly labeled **Approximate** or
  **Confirmed**: a place is promoted to Confirmed only once a run lands on it and passes the
  manual "in position?" gate, so ViceBench earns its own confidence over time instead of
  claiming it upfront. Unpositioned entries are muted and non-pickable, never an invented
  coordinate. Attribution lives in a new "Third-party data credits" card and a new
  `THIRD_PARTY_LICENSES.md` at the repo root.
- **Teleport to a mapped place** — teleport to any mapped place from the location picker and
  land on the ground there. The map data has no heights, so the plugin holds you over the spot
  until the ground loads, then puts you on top of it — on water you land on the surface, and a
  place under a bridge or inside a building lands you on the bridge or roof. Your car comes
  along, and the scene's start becomes where you really landed.
- **Drive to a coordinate** — the game's own AI driver takes the car you're in, by road, and
  stops there: the destination is snapped to the nearest road node, the car slows for the last
  80 m, and any driving key gives you the wheel back at once. Adapted from Kerosene's Auto
  Drive under its MIT license.
- **Auto-launch on Start** — hitting Start when nothing is running, on a scene whose layer
  matches the one in effect, now launches the game itself (the same relaunch machinery the
  layer-mismatch path already used) instead of stopping with "launch the game first."
- **Contaminated-run attribution** — Compare and every shareable report now surface when a
  checked run was contaminated (measured under background load): a Background fairness item and
  a per-run Contaminated pill, so a skewed comparison is explained rather than silently trusted.
  The numbers aren't dropped — Compare and exports are "whatever you checked" — the unreliable
  data is just made visible.

### Changed

- **UI redesign** — every tab, dialog and the external HUD overlay are restyled to match the
  in-game HUD: soft-fill cards with no outlines or nested boxes, Manrope replacing Rajdhani and
  Segoe UI (monospace only for paths, hashes and config keys), one filled teal action colour
  (the pink run/record button is gone), on/off settings rendered as switches, sparklines default
  to Flow, and the setup strip collapsing to "You're all set up" once every step is done.
- **A/B new-session form** — collapsed behind its "New session" trigger by default, matching the
  other disclosures in the app, instead of rendering permanently open.
- **Settings registries re-synced** — VODKA, larp-more-better and LARPCity's vendored settings
  registries are re-synced from upstream (overlay keybindings and new settings).

### Fixed

- **Weather now actually changes** — the plugin previously called the game's weather function
  with every flag off, which does nothing; weather sweeps and scene weather recorded so far may
  all have run in whatever weather the game happened to have.
- **Capture wanted level** asked the game with the wrong kind of ID, so it probably always read
  zero; it now reads the real star rating.
- **Every vehicle can be spawned by name** — previously only the 25 rows with a captured model
  key resolved; now every row's model key is computed, and the computed keys are verified against
  all 25 captured ones.
- **The HUD overlay no longer cuts off its last rows** — it was rendering 389px of content in a
  343px box; everything now fits.
- Hitch labels no longer print over each other when the worst hitch sits next to another, and
  long route diagrams label every fifth stop instead of overprinting every number.

## [0.15.0] - 2026-12-23

The automation-and-tiers release. The Dashboard's three separate run-builders fold into one
"Automation" panel — a shared scene picker with Repeat / Setting sweep / Weather × setting
modes and a live run-count preview — and the Dashboard, History, and App settings tabs are
tiered so the thing a glance should land on stays on screen. Scenes gain a searchable
vehicle/weapon catalog picker with give/spawn-now, a CPU- or GPU-bound verdict, and a VRAM
budget gauge; shared reports carry the settings a run measured under and an interactive
frame-time chart in the exported HTML.

### Added

- **Automation panel** — the Dashboard's run queue, settings sweep, and weather × setting
  matrix builders consolidate into one collapsed "Automation" panel: one shared scene picker,
  a mode switch (Repeat / Setting sweep / Weather × setting), a live run-count preview, and
  one Start button. The oversized-run confirm dialog now applies to all three modes.
- **Settings sweep** — pick one scene and one live setting, choose a set of its values, and
  VIceBench runs the scene under each value automatically, applying each before the run
  starts. Results land in History as a shareable sweep report sorted by value.
- **Weather × setting matrix** — cross one setting's values with a set of weather conditions
  (and a run count per combination) as one tracked suite; each pass sets its weather and the
  suite runs every pass unattended. Results read as a weather × value grid, each cell tinted
  by its share of the grid's max.
- **CPU- or GPU-bound verdict** — each run is classified GPU-bound / CPU-bound / Balanced
  from CPU and GPU utilization over ~1s windows (majority vote, so one noisy tick can't flip
  it). A live badge sits next to the GPU tile; every run's summary shows the three
  percentages. "—" whenever there's no real GPU telemetry, never a guess from CPU alone.
- **Vehicle/weapon catalog picker** — the Scenes tab's Vehicle/Weapon name fields open a
  searchable, category-filterable browse list over the verified catalog instead of typing a
  name blind. Each resolvable row stamps the item onto the scene, or **Give now**/**Spawn
  now** fires it in-game straight away; a capture-only row shows muted with an inline note.
- **VRAM budget gauge** — the VRAM tile shows used / budget (e.g. "6.2 / 8.0 GB") with a
  warn/bad color cue as usage nears budget (90% / 98%).
- **Wanted-level scene capture** — a "Capture Wanted Level" button reads the player's actual
  star rating; a captured level wins at checkpoint-apply time, falling back to the old
  clear-wanted toggle for old scenes. Capture All bundles it too.
- **Settings used in shared reports** — every report card carries a collapsible "Settings
  used" section: the settings the run actually measured under, so a shared result says what
  it was run with, not just the headline numbers.
- **Interactive exported-HTML charts** — the shareable report's frame-time chart stays
  interactive in the exported standalone HTML: a Flow/Bars/Dots view toggle and a hover
  tooltip, driven by a small vanilla-JS snippet with no React runtime.
- **Repeatability panel** — History's run-to-run noise measurement engine (median CV per
  scene, mixed-hardware flag) is exposed as a real panel with a sortable table.
- **Error-log toasts** — a new warning or error toasts in the moment with a jump-to-the-log
  action, so nothing waits to be discovered by exporting.
- **Global `?` hotkey** — opens the keyboard-shortcuts panel from anywhere (guarded so `?`
  still types normally in a text field); the panel lists its own shortcut.
- **Kerosene suggestion** — a pending scene whose captured vehicle needs the Kerosene addon
  offers a one-click "Add Kerosene" in its Requires field instead of failing silently.
- **Camera path diagram polish** — hover/focus highlight on stop rows, a direction tick per
  dot, and a subtle z-height cue; the same diagram now renders a scouted scene's route
  waypoints on the Scenes tab.

### Changed

- **Tiered layouts** — the Dashboard is tiered (hero → strips/stat tiles → graph/hitches →
  collapsed Automation panel); History's four analyses share one panel below the pinned runs
  table instead of stacking at full height; App settings groups into Day to day (open) /
  Set up once / Advanced (collapsed), with a jump from another tab expanding the right tier.
- **GPU telemetry device reconciliation** — NVML's device is now matched to the
  DXGI-selected VRAM adapter by PCI identity, so multi-GPU machines no longer risk reading
  utilization/power from a different card than the one VRAM monitoring reports.
- **PresentMon mid-run recovery** — a PresentMon process that dies mid-run is supervised and
  restarted, then falls back to the caption source, instead of silently losing all
  frame-time data for the rest of the run.
- **Suite-kind labels** — the status strip's suite kind is computed from an exhaustive match,
  so a future suite kind is a compile error rather than a silent wrong default (Matrix and
  Sweep no longer collapse into "Reference suite").
- **Scenes list virtualization** — the saved-scenes list is virtualized, so a large scene
  folder stays fast.
- **Shared Tooltip component** — native `title=` tooltips are replaced by a themed floating
  card shown on hover or focus, clamped to the viewport, with reduced-motion support.
- **Modal focus trap consolidated** — the catalog picker's Tab-trap pattern is folded into
  the shared Modal component.
- Docs and screenshots refreshed for the tiered Dashboard/History/App-settings UI and the
  new automation panel; the repo description updated to match.

### Fixed

- Waypoint-row drag handle: a camera-waypoint stop row's whole-row drag is moved onto a
  dedicated grip handle, so clicking the label, duration field, or buttons no longer
  accidentally starts a drag.
- Capture All now includes the wanted level (it previously captured position/weapon/vehicle
  only).
- The oversized-run confirm dialog's threshold now applies consistently across all three
  automation modes.
- The command surface grew from 95 to 107; the generated API, demo mirrors, and parity tests
  were regenerated for every new command and field.

## [0.14.0] - 2026-12-22

The measure-and-share release. The app now watches the GPU itself — utilization, power draw,
clocks, and temperature ride along with every sample on NVIDIA cards — and every run's raw
numbers leave the app as CSV or JSON for a spreadsheet or script. Scenes you record export as
shareable files, a run queue sweeps an ordered list of scenes unattended, and the A/B verdict
grows statistical teeth: a p-value and 95% confidence interval on every delta.
History gains a filter bar, a list that stays fast, an overlay graph that plots several runs'
frame-time curves together, and a shareable branded report for hand-picked comparisons.

### Added

- **NVIDIA GPU telemetry** — utilization %, power draw (W), core/memory clock speeds (MHz), and
  temperature (°C) are captured alongside VRAM on every sample, read straight from the driver
  (shipped with every NVIDIA driver — no extra download). Dashboard tiles and a HUD Gpu tile show
  them live; each field degrades independently to "—" when unavailable, so a card that doesn't
  expose power draw still reports the rest, and no plausible-looking zero is ever saved. The
  format is vendor-agnostic, so AMD/Intel backends can fill the same slots later.
- **Raw CSV/JSON export per run** — the History detail panel grows Export CSV and Export JSON:
  CSV writes a samples file (one row per sample) and a summary file (run identity, hardware,
  every stat); JSON writes the complete run detail (record, samples, hitches, segments, probes).
  Fields are CSV-quoted, and GPU stats ride through every CSV export.
- **Run queue** — queue an ordered list of (scene, repetitions) pairs and they run back-to-back
  unattended, auto-advancing after each save until the queue empties or you cancel. The
  Dashboard's QueueBuilder picks scenes, orders them, and sets per-scene counts; the suite strip
  shows position and elapsed. Cancelling discards the in-progress run instead of saving it.
- **Scene export** — the mirror of scene import: an Export button beside each saved scene writes
  its full Macro (timed events, scouted waypoints, camera waypoints, metadata) to exactly the
  format import reads, so a recorded scene can be shared as a file. Tested: export →
  import into a fresh folder yields an identical scene, matching checksum.
- **A/B verdict significance** — every arm's avg-FPS delta now carries a p-value and a 95%
  confidence interval, computed from the arms' raw samples. The verdict card shows the CI as
  a shaded band on each delta bar plus a fine-print range; the existing noise-band pass/fail and
  the ≥3-reps floor are untouched.
- **Keyboard shortcuts reference panel** — a "Keyboard shortcuts" button at the bottom of the
  sidebar opens one panel listing all seven global hotkeys, grouped into Scene recording, Freecam
  camera path, and HUD overlay. Bindings are read live from app state, so a remap in App settings
  shows up immediately; an unset hotkey reads "Not set" rather than vanishing.
- **Frame-time overlay graph** — History's Compare view grows a Table/Overlay toggle: checking
  runs and switching to Overlay plots their frame-time curves together (up to 4, distinct colors,
  legend by scene and date) on a shared elapsed-time axis, so equal-length runs line up
  tick-for-tick and a run that ended early just stops — itself useful signal.
- **Shareable multi-run comparison report** — "Share this comparison" beside the Compare table
  exports a branded PNG/standalone HTML report for the checked runs: scene, runner, build, avg
  FPS, 1%/0.1% low, hitches, duration, and date side by side, plus an avg-FPS bar list scaled to
  the set. Handles any number of runs.
- **History filter bar + fast list** — free-text search (scene or runner), a scene
  dropdown, and date-range presets (All time / Last 7 days / Last 30 days) filter the runs list
  client-side; the list stays fast as history grows into the thousands. Stats keep reading the
  full history — the strip shows "N of M" while a filter is active, and Compare selections
  survive filtering and scrolling.
- **One-click PresentMon install** — the Companion plugins card grows a PresentMon row: download
  the pinned PresentMon v2.6.0 console build, verify it against a pinned checksum before writing
  anything, install it portable beside the app, and fill in the exe path automatically — no more
  hand-installing the most fragile startup dependency.

### Changed

- The command surface grew from 90 to 95; the generated API, demo mirrors, and parity tests
  were regenerated for every new command and field.
- CI: the frontend coverage gate now enforces a real threshold floor, and the informational Rust
  coverage moved to a scheduled nightly run; main-push builds dropped from ~19 minutes to ~9
  (prebuilt tauri-cli, one vitest run instead of two).
- Docs and screenshots refreshed for the redesigned History/Compare UI.

### Fixed

- `samples.csv` serialization of the nested GPU telemetry field (fixtures and wire vectors
  updated to match).
- The `driver_version` doc comment claimed manual entry — driver version was already auto-detected
  from the picked GPU; the comment now says so.
- Capture scripts fixed against the Vite dev server.

## [0.13.0] - 2026-12-22

The freecam-authoring and redesign release. The free camera grows a full waypoint editor —
every stop lists with its own leg duration, so you can reorder them, nudge the last leg, and
undo a stop without alt-tabbing out — plus a configurable ease that shapes how the camera
glides between stops. The recording hotkey moves off F10 (a common trainer-overlay default)
to Insert, and the freecam-authoring hotkeys cluster on Insert/Home/End/PageUp/PageDown/Delete.
The dashboard, scene-creation flow, and HUD get a visual redesign: a left icon rail, a hero
band leading with live avg FPS and 1%/0.1% low, three equal-weight scene-creation cards, and
a flatter HUD with a Freecam status tile. Native confirm() dialogs become a styled in-app
ConfirmDialog, and unloading the companion plugin mid-freecam restores the player and camera.

### Added

- **Freecam waypoint editor** — the pending freecam scene's card lists every camera stop, so
  you can remove or reorder them, type an exact travel time for the last leg or nudge it with
  PageUp/PageDown, and undo the most recently added stop with End — all without alt-tabbing
  out of the game. The HUD grows a Freecam tile (Delete expands it) showing the stop count,
  the last leg's duration, the current ease, and the full hotkey legend.
- **Freecam easing** — the playback camera glides between stops with a configurable ease
  (App settings, default 0.18, clamped 0.02–0.6): lower is smoother but laggier, higher is
  snappier. A per-scene ease override rides along with the saved scene, and each leg carries
  its own authored duration (additive, so existing scene files replay identically). A
  yaw/roll wraparound fix keeps the camera from easing the long way around at the 0°/360° seam.
- **Live 1%/0.1% low FPS on the HUD** — the end-of-run percentile-low formula is recomputed
  every ~100 ms from the active run's samples so far (the same formula as the saved report,
  not an approximation), so the HUD's two new tiles show live lows mid-run.
- **Styled ConfirmDialog** — the native `window.confirm()` popups across four tabs (Scenes,
  History, A/B testing, Game settings) are replaced by an in-app styled dialog, so a
  destructive action confirms in the app's own visual language instead of the OS chrome.

### Changed

- **Recording-hotkey default moves to Insert** — the shipped default moves off F10 (a common
  mod-menu/trainer-overlay default, the same conflict the freecam hotkeys already avoided) to
  Insert, which trainers rarely bind. The freecam-authoring hotkeys cluster on
  Insert/Home/End/PageUp/PageDown/Delete — one low-conflict, easy-to-remember block.
- **Dashboard redesign** — a left icon nav rail replaces the text-tab top bar, and a new hero
  band leads with live avg FPS over 1%/0.1% low, frame time and hitches. The existing cards
  (run controls, stat tiles, hardware/detection bars, hitches, frame graph) are kept and
  re-weighted rather than collapsed, with quieter card shadows app-wide.
- **Scene-creation redesign** — the single hero button and buried ghost buttons become three
  equal-weight picker cards (Drive or walk it / Walk the camera through it / Auto-generate a
  walkthrough); selecting one reveals only that mode's steps and its real action button. The
  underlying commands (startRecording / startFreecamScene / generateFreecamOrbit) are
  unchanged, just relocated.
- **HUD redesign** — the overlay window grows to 232×346; the animated shimmer border and
  glowing graphics pills become a single static accent edge and flat chips, the stat grid
  gains hairline row dividers and the two live 1%/0.1% low rows, and the Freecam status is
  promoted from a bare strip into its own bordered mini-card with a header.
- The command surface grew to 90 commands; the generated API, demo IPC mirrors, and
  wire/demo-parity tests were regenerated for every new field and command.

### Fixed

- **Plugin-unload camera restore** — unloading the companion plugin while a freecam session
  is active restores the player and camera state instead of leaving the camera detached.
- Post-release review: five Medium findings fixed, plus a pinless-install fail-open — a
  plugin install with no pinned SHA-256 now fails safe instead of proceeding.
- Companion-plugin downloads re-pinned to the latest reproducible build.

## [0.12.0] - 2026-12-21

The free-camera and feed-first release. A scripted camera lets you fly to spots
in-game, capture them as ordered waypoints, and play them back as smooth
flythroughs while the world keeps simulating; a public registry feed keeps every
layer's upstream settings fresh with one small JSON fetch instead of a full
upstream pull, with an opt-in additive-only auto-apply on top. The HUD grows
graphics pills, onboarding steps deep-link to their settings cards, and a
52-finding pre-release sweep hardens the app before it ships.

### Added

- **Freecam camera scenes** — a scripted free camera: start a scene, fly or walk
  to spots and capture them as ordered camera waypoints (no timed input is
  recorded), then play them back as a smooth open-loop flythrough while the game
  world keeps simulating (only the player ped is frozen/hidden; AI and traffic are
  untouched). New commands `start_freecam_scene`, `add_cam_waypoint`, and
  `fly_scene`; the native side drives `CREATE_CAMERA_WITH_PARAMS` /
  `SET_CAM_COORD` / `SET_CAM_ROT` with per-frame easing, signatures verified
  against the pinned Kerosene SDK. An F10 in-game failsafe (plain
  `GetAsyncKeyState`, independent of the app) restores the player if the app hangs
  mid-session. Saved scenes with waypoints get a **Fly** button, and the Scenes tab
  gains a bordered "Camera scene — no timed input" group.
- **Camera-waypoint generators** — `generate_freecam_orbit` computes a geometric
  orbit around the player's current position (12 stops by default, radius/height/
  point-count overridable) entirely in-app; `generate_route_scene` lands a
  caller-supplied waypoint list straight into the pending macro, bypassing the
  recorder and capture loop — the "generate, don't drive" entry point for scripts
  and agents.
- **In-game toasts** — the plugin's `show_toast` action confirms scene actions
  (start/stop recording, capture, freecam start, add waypoint, save) in-game, so
  they no longer require alt-tabbing to the dashboard.
- **Camera-waypoint hotkey** — a third global hotkey (alongside recording and HUD)
  adds a camera waypoint without leaving the game; the press is swallowed and never
  recorded into a scene. Existing scenes keep hashing identically, since waypoints
  only affect the content hash when non-empty.
- **Layer freshness** — a background thread re-checks every registered layer's
  upstream registry every 30 minutes (fetch + strict parse + diff) and stores the
  result; it never writes, so review-then-apply stays the only mutating path. The
  Game settings registry card shows a per-layer badge, and a toast fires once when
  the active runner newly reports an update. New `layer_freshness` command.
- **Additive-only auto-apply** — an opt-in setting (`auto_apply_additive`, default
  off) lets the freshness pass apply a built-in layer's upstream registry without
  review only when the diff is purely additive (new settings only). Anything else
  stays manual, runtime layers are never auto-applied, and it never writes while
  off or mid-run.
- **Registry feed** — a scheduled CI job (every 6h + manual dispatch) publishes each
  built-in layer's upstream registry as normalized JSON to the public
  `KelboLive/vicebench-feed` repo. The freshness pass reads the feed first — one
  small JSON fetch per layer instead of a full upstream pull — falling back to a
  direct fetch when the feed is missing, stale (older than 24h), off-shape, or
  mismatched. A broken feed degrades to the previous behavior.
- **HUD graphics pills** — the overlay shows two pills read from the cached
  settings.ini overrides: upscaler + mode (DLSS/FSR/XeSS + quality tier; DLSS at
  native reads DLAA) and frame-gen multiplier + generator. A "Graphics pills"
  checkbox (`show_graphics`, default on) hides them. These reflect configured
  state, not runtime-verified values.
- **Onboarding deep-links** — each getting-started step deep-links to its settings
  card (new `StepFocus { card, row }`), the first-run SetupHint hands off to the
  banner once the game folder is detected, a "Show the checklist" button re-opens
  the dismissed banner (new `reopen_onboarding` command), and the Scenes empty
  state is actionable.

### Changed

- The command surface grew to 84 commands / 67 wire types; the generated API, demo
  IPC mirrors, and wire/demo-parity tests were regenerated.
- Run Matrix surfaces a weather picker (Clear/Sunny/Overcast/Rain) and a
  repetitions input (1–10) instead of a hardcoded clear-vs-rain × 2; the button
  shows the exact queue it will build.
- Scene wording drops "scout mode" jargon: the pending pill reads "Drivable route"
  vs "Walkthrough only", Stop & Save auto-stamps the starting position, and the
  starting-state capture row stays visible outside the collapsed Advanced group.
- The "coming soon" copy scrub is reverted — vendored registries, the frozen
  registry-snapshot vector, demo data, and hand-written copy read "the game" again,
  and the scrub tooling and its parity test are removed.
- The plugin's game/mods folders resolve from the layer descriptor instead of
  hardcoding VODKA, and App Settings layer rows, copy, and deep-links are driven
  from `runner.options`. The `ViceBenchNatives.asi` SHA-256 pin is re-pinned to the
  latest reproducible build (freecam changed the natives plugin).
- `baseline_registry` is override-aware, so the freshness badge goes quiet after an
  apply instead of re-reporting the same drift.

### Fixed

- **Pre-release sweep — 52 audit findings** across correctness, UX, performance,
  and UI: a shared `useCommandRunner` busy-guard hook, `Disclosure` and `WarnBanner`
  components, confirm dialogs on Watch delete and Reset-to-defaults, consolidated
  color/spacing tokens, FrameGraph downsampling, and the rehearsal harness
  restored.
- **Collector staging leak** closed, and the stale `REGISTRY_CACHE` race fixed by
  re-verifying under the cache write lock before inserting.
- **The rehearsal harness compiles again** — `poll_monitor` and `AbTestStore::load`
  were wrongly `#[cfg(test)]`-gated, which hid them from the integration test; the
  gates are removed.
- **The registry-cache regression test is deterministic** — its hit-count
  assertions now retry from a cold slot instead of flaking when a concurrent test
  repopulates the shared cache.

## [0.11.0] - 2026-12-21

The data-driven layers release. Compatibility layers no longer have to be
compiled in: a `layers.json` entry describes one (id, display name, target
process, install markers, launch shape, settings layout), and the three built-ins
stay compiled in and behave exactly as before. A layer with no settings registry
gets a raw `settings.ini` editor in Game settings instead of an empty typed view,
and its upstream registry check works without a vendored baseline.

### Added

- **Runtime layer registry** — `runtime_registry` loads the bundled
  `src-tauri/layers.json` (empty by default) plus an optional `layers.json` next
  to the exe, which replaces the bundled list when present and parseable. Entries
  become `'static` `LayerDescriptor`s; `LayerId::descriptor` and `Deserialize`
  check the built-ins first (the lock-free fast path), then the runtime registry.
  `LayerId::all()` lists built-ins then runtime layers, and the runner picker,
  config auto-detect/target-exe sync, game scan, and snapshot `runner_options`
  all iterate it. A corrupt or invalid list falls back to the bundled list and
  surfaces a startup warning.
- **Generic settings layout** — `SettingsLayout::Generic` resolves a runtime
  layer's `settings.ini` at the install root (`<root>\settings.ini`), and is the
  default when a `layers.json` entry doesn't name one of the three known layouts.
- **Raw settings.ini editor** — a layer with no settings registry
  (`SettingsState.has_registry` is false) gets a raw editor card in Game
  settings. Reading preserves the file byte-for-byte (BOM included) and saving
  writes atomically (tmp + rename) without re-forming CRLF line endings. New
  `read_settings_raw` / `write_settings_raw` commands back it.
- **Baseline-free registry checks** — `baseline_registry` uses an empty baseline
  when a runtime layer has no vendored registry source, so its first upstream
  check lists every upstream setting as added instead of failing on the missing
  baseline. Built-ins still use their vendored registry.

### Changed

- The command surface grew to 77 commands (64 wire types); the generated API,
  demo IPC mirrors, tests, and appstate wire vectors were regenerated.
- `SettingsState` carries `has_registry`, and the Game settings tab falls back
  from the typed editor to the raw editor when it is false — keeping the
  registry-update card, so applying an upstream registry switches to typed mode.
- `SettingsLayout` derives `Default` and `Deserialize` (`snake_case`) for
  `layers.json` entries.

## [0.10.0] - 2026-12-20

The reproducibility and collector release. Runs are now comparable on more than
their scene hash: a dedicated scene fingerprint covers input, route, and start
state; background load is sampled during a run and a contaminated run is dropped
from A/B, drift, and repeatability comparisons; and the sample series is split
into per-pass measurement windows. A third-party probe can now feed a
`metrics/*.jsonl` side-channel that is validated, merged at save, and surfaced
per metric in the run detail.

### Added

- **Scene fingerprint** — `Macro::scene_fingerprint` (blake3 over input, route,
  and start state) is the comparability gate for A/B, drift, and repeatability,
  kept separate from `content_hash`; legacy records without one fall back to the
  content hash.
- **Contamination detection** — background load is sampled during a run by a
  self-throttling sampler that excludes ViceBench and the game itself; a run is
  flagged `contaminated` above threshold and dropped from A/B, drift, and
  repeatability comparisons, with the exclusion count surfaced.
- **Per-pass measurement windows** — the sample series is split into four
  timestamp-quartile segments with per-segment stats, computed on demand in the
  run detail.
- **Collector contract** — a probe writes `metrics/*.jsonl` (one `{metric, value,
  qpc_ns}` object per line) into a staging dir created at run start; malformed
  lines are skipped and counted, files are merged into the run folder at save,
  and the run detail shows a per-metric table.

### Changed

- The command surface grew to 75 commands / 64 wire types; the generated API,
  demo IPC mirrors, and wire/demo-parity tests were regenerated.
- `RunDetail` carries segments and collected metrics; `RunRecord`, `AbTest`, and
  `Watch` carry the scene fingerprint and contamination flag with serde defaults
  so legacy records deserialize unchanged.

## [0.9.0] - 2026-12-20

The port-agnostic release. The layer set is open: a `LayerId` registry replaces
the closed `Runner` enum, so a new port is described by its descriptor instead
of patched into code. Scenes gain a trainer-free route path — scout mode marks
world-space waypoints, routes compile into replayable drives, and a closed-loop
controller steers a scene along them with no trainer. Runs queue as a matrix
across weather and repetitions, and the one scene-setup dependency the app
enforces — a vehicle needs the Kerosene addon folder — is flagged on the scene
row before a run.

### Added

- **Open layer registry** — the closed `Runner` enum is replaced by a `LayerId`
  registry with per-layer descriptors (install-folder detection, settings
  registry, caption marker, contract-probe rules). The three built-ins behave
  exactly as before; a new layer is a descriptor, not a code change.
- **Scout mode** — recordings can sample world-space waypoints as route
  metadata; the Scenes tab badges scouted scenes and the pending card shows the
  count. Waypoints never change a scene's content hash.
- **Route compiler + closed-loop drive** — raw recordings clean into replayable
  routes, and Drive route steers a scene along its waypoints via the plugin's
  position feedback — no trainer, so it works on any port.
- **Route sources** — a bundled route pack installs into the scenes folder
  beside the reference pack, and a waypoint generator turns a known map path
  into a route scene.
- **Run matrix** — queue one scene across weather presets and repetitions as a
  single tracked suite.
- **Vehicle dependency flag** — a scene carrying a vehicle with no Kerosene
  addon folder configured is flagged in the Scenes tab before a run, instead of
  failing at checkpoint-apply time.

### Fixed

- **The Sparkline heavy test gets per-render budgets** — each heavy render has
  its own timeout, so the test no longer flakes under load.
- **The attach-release CI gate runs** — `gh` is passed `--repo` explicitly, so
  the installer attach and the release-failed marker work regardless of the
  working directory.
- **Four component tests type-check** — `tsc` was silently skipping them; they
  are now covered by the build.

### Changed

- The command surface grew to 74 commands / 61 wire types; the generated API,
  demo IPC mirrors, and wire/demo-parity tests were regenerated.
- Layer roots are an id-keyed map with a legacy migration, so existing configs
  carry over untouched, and the frontend's `Runner` widened from a closed union
  to an open id to match the registry.
- Layer descriptors carry per-layer settings behavior: Resolution stays a file
  setting for larp-more-better/LARPCity and a launch-time setting for VODKA,
  reproducing the pre-registry behavior exactly.

## [0.8.0] - 2026-12-20

A features-and-hardening release. Scenes gain a verified weapon catalog with a
picker, Kerosene installs in one click beside the layer, every run pins a baseline
and verdicts later runs for drift, and any run or A-B report exports as a shareable
PNG or standalone HTML. Underneath, the sweep findings across the app, frontend,
and C++ plugins are hardened, the god-struct `App` and the six big tab files are
decomposed, and the daily-use settings are split so Start is one click.

### Added

- **Weapon catalog + picker** — a verified weapon catalog backend resolves
  authored weapon names to their in-game hashes, the checkpoint applies the
  resolved weapon, and the Scenes tab gains a weapon picker.
- **One-click Kerosene install** — App settings downloads the pinned Kerosene
  release, verifies its SHA-256, and installs it beside the layer; the companion
  plugins are repointed to the layer's native mods folder so they actually load.
- **Regression watch** — each scene pins a baseline run and later runs are
  verdicted against it for drift, with a per-run pin and a History-tab watch card,
  so regressions read against a pinned reference instead of being judged by feel.
- **Shareable reports** — any run or A-B session exports as a PNG or a standalone
  HTML report.
- **Contract-drift probe** — the install folder is probed against the pinned layer
  contracts, so layer drift surfaces as visible rows instead of silent misbehaviour.
- **Onboarding game-folder scan** — a bounded disk scan finds the game exe and a
  "Find the game folder" step confirms the title is installed without manual
  browsing.
- **A/B tagging advances automatically** — new option ids auto-fill and the tag
  advances to the next arm that is short of runs; the reference suite runs flagged
  scenes, not just exact names.
- **History "Compare" shortcut** — the Repeated runs card gains a per-scene
  Compare shortcut.

### Fixed

- **The release installer attach now runs** — the `attach-release` gate read
  `'success()'` (a status-check function name) instead of the plain `'success'`
  result string, so it never fired and v0.6.0/v0.7.0's installers had to be
  attached by hand; the gate now reads the result value.
- **Sweep findings hardened** — passes across the app, frontend, and the C++
  plugins: hotkey, selection, VRAM stats, lock recovery, and the suite preview
  gate; run attribution, caption freshness, the plugin-status probe, and the
  reference-pack install; scene rename identity, the demo save guard, and the demo
  sim; and the C++ spawn toggle, command parsing, and file writes each hold.
- Malformed caption numbers are rejected, so a bad frame reading can't be
  persisted.
- The Dashboard sparkline's ball is welded to the newest bar and the bars stay on
  the baseline.
- The game-folder-missing error names the layer and the check.
- The save subbar shows only once something is changed and docks at the bottom of
  the scrollport; the game-settings search is split from the pinned save/reset bar.
- The vehicle-name Resolve path is honest — catalog names, backend errors as-is.
- The demo-parity coverage guard hard-fails, so a drifted demo can't ship.

### Changed

- The command surface grew to 71 commands / 61 wire types; the generated API,
  demo IPC mirrors, and wire/demo-parity tests were regenerated.
- App settings is split into daily-use cards with the frame-timing tuning collapsed
  under Advanced; the run card's build tag and driver fields collapse into an
  Advanced disclosure so Start is one click.
- Game settings collapses the developer surfaces (ini preview, Experimental group)
  and the registry-update flow under an "Advanced — runtime registry" disclosure.
- The god-struct `App` is split into per-concern submodules, the six big tab files
  are decomposed into card components, and store I/O runs off the shared lock.
- `main.rs` denies `unwrap_used`, so the no-panic policy covers the binary too.
- UI polish: tab-switch fade, a shared Modal, inline-style cleanup.
- The quickstart is trimmed and the Scenes tab carries fair-comparison fine print;
  onboarding reads its steps in encounter order; a Privacy section states user data
  stays local.

## [0.7.0] - 2026-12-19

A feature release: scenes now carry their creator's settings and pin the layer
they were recorded on, the settings registries update from upstream in-app with
review-then-apply, and the whole setup is automated — auto-detections, an
onboarding wizard, checkpoint auto-confirm, and per-arm N× A/B runs that
notify their own verdict. An exportable error log closes the audit's
silent-failure gaps.

### Added

- **Creator settings and scene-dictated runs** — every scene records the
  layer it was created on and captures the creator's whole graphical-settings
  picture at save (best-effort; never blocks the save). Starting such a scene
  drives the whole run: close the game, apply the creator's picture, relaunch
  the layer under it (VODKA via its own launcher, the other two via their
  launch script — larp-more-better through a throwaway `-DataRoot` copy, so
  the install is never touched), wait for the game to attach, and restore the
  runner's own `settings.ini` the moment the game exits. Startup crash
  recovery restores a pending swap; a dedicated cancel escape hatch unwedges
  a relaunch whose game never comes back. Creator-settings runs are refused
  during an A/B session (the session pins the settings for fairness).
- **Effective settings on every run** — each run records every registry value
  resolved to the file's literal value or the registry's default (launch-only
  settings marked "(layer default)"), plus the settings.ini path, runner root,
  and registry provenance (vendored vs runtime override, with source URL and
  fetch time). Additive `run.json` field; six new CSV columns.
- **Runtime registry updates** — Game settings gains a registry-update card:
  check the layer's upstream `settings.rs`, review the full diff (added /
  removed / changed settings, renamed keys, before/after about text), and
  Apply only what you reviewed. The fetched content is parsed strictly and
  fails safe to the vendored registries; the persisted override
  (`registry-overrides.json`) fully replaces the vendored registry per runner.
  Three new commands; the vendored sync tooling stays the offline baseline.
- **Exportable error log** — `vicebench-error-log.txt` next to the exe captures
  every Warn/Error notification, panics (via a `std::panic` hook), and
  command-level errors the UI reports through a single generated-invoke
  chokepoint. The Error log card in App settings exports a copy with a
  version/time header.
- **Onboarding wizard** — the getting-started strip grows from 3 to 4
  deep-linked steps (point at the game layer, install both companion plugins,
  record or install the first scene, run the first benchmark) and shows an
  "N of M done" progress readout; it's data-driven and never blocks the app.
- **Auto-detections** — the largest-VRAM adapter is auto-picked when the
  toggle is on and no explicit choice exists (runtime-only until the next
  settings save); the driver version auto-reads through WMI
  (`Win32_VideoController`, matched against the probed GPU name, best-effort);
  PresentMon auto-locates when no path is configured.
- **Auto-confirm checkpoints** — a global App Settings toggle skips the manual
  "in position?" gate once a scene's starting state is captured, so the run
  begins on its own after the captured state settles.
- **Per-arm N× A/B runs** — a "Run N×" button on the active-tagging card
  queues the session's repetitions as a tracked suite (`run_ab_session`); the
  suite's completion notifies the session's verdict — or which arms are short
  of runs — instead of the reference-suite line. The Dashboard heading names
  the queued option ("A/B suite — option ⟨arm⟩"), and the tagging card shows
  live suite progress with a Cancel Suite button.
- **Verdict headline banner** — the verdict card leads with a call derived
  from the per-arm deltas: LikelyReal outranks "needs more runs", which
  outranks all-within-noise; control-only sessions skip it.
- **Deep-links everywhere** — every plain-text "in App settings" reference
  jumps to the tab, scrolls to the card, flashes it once, and focuses the row;
  card/row ids are string-literal unions, so a typo is a tsc error. The suite
  button names the unrecorded reference scenes with a "Record them" jump;
  capture buttons show visible prompts + deep-links; the error toast's Details
  link jumps to the error-log card.
- **Bundled one-click commands** — `save_scene` carries the card's drafts in
  one call (replacing four pending-setter commands), `capture_scene_state`
  captures position/weapon/vehicle/weather/wanted/god-mode in one go, and
  `install_all_companion_plugins` installs both plugins in one click; the
  individual buttons stay as the fine-grained path. The reference suite
  auto-installs the bundled pack when a template scene is missing.
- **HUD v2 — hero FPS headline + frametime bar graph** — the overlay now leads
  with a big FPS number over a rolling frametime bar graph (60 samples); bars
  past a mean+2σ stutter threshold render warn-orange, and the scale anchors on
  the window median so a single spike can't squash the rest. The shimmer border
  is a seamless traveling glow, and the card stays opaque (no backdrop-filter,
  so the live overlay stays cheap to repaint every frame). The Fps tile becomes
  the hero headline, so the grid shows the remaining tiles. Purely frontend +
  CSS — no wire change.

### Fixed

- **CRITICAL: cross-layer creator picture** — `apply_creator_picture` now
  prefers the config override over the scene layer's own settings path, so a
  cross-layer picture lands in the scene layer's own `settings.ini` instead of
  the active layer's (pinned by a hermetic regression test).
- A fresh install's first settings swap no longer fails — `begin_swap` creates
  the marker's parent directory.
- Sixteen silent-failure findings swept: per-tick VRAM and PresentMon failures
  latch (log once, not every tick), telemetry flush/emit failures are logged,
  the telemetry thread spawn failure is logged instead of panicking through
  Tauri setup, DXGI enumeration failures are logged, failed settings-swap
  undos are logged, HUD/window command failures are logged, corrupt A/B
  sessions are reported as corrupt (not deleted), scene-collision guards
  surface the underlying load error, and `Macro::save` refuses to clobber an
  existing file it can't parse.
- Clipboard failures surface: History, AbTest, and GameSettings toast
  "Couldn't copy to the clipboard." instead of swallowing the rejection.
- The GameSettings Save button explains itself while disabled (no layer
  picked, settings.ini not found, a command in flight, or nothing changed yet).
- The Dashboard mirrors the Scenes tab's persistent `listener_error` /
  `playback_error` banners, so a replay failure stays visible during
  benchmarks.

### Changed

- The command surface grew to 63 commands / 55 wire types; the generated API
  file, demo IPC mirrors, and wire/demo-parity tests were regenerated and
  updated throughout.
- The starting-checkpoint field moved out of the collapsed Advanced group on
  scene cards; blur-commits flash "✓ saved" and App settings shows an
  "Unsaved changes" chip.
- HitchTimeline's empty state uses the shared EmptyNote component.

## [0.6.0] - 2026-12-18

A hardening-and-security release — no new headline features. Companion plugins
are now signed with ed25519 and verified at install, the plugin SHA-256 pin
auto-syncs to each reproducible build, and the shared-state lock is released
across the last two file-I/O sites so telemetry keeps streaming during them.

### Added

- **Signed companion plugins** — every release now ships each `.asi` with a
  matching `.sig` (ed25519, signed in CI by the `PLUGIN_SIGNING_KEY` secret).
  The app verifies the signature at install — the stronger anchor — and falls
  back to the SHA-256 pin only for releases published before signing landed. A
  signature that is present but doesn't verify is a hard failure, so nothing is
  installed.
- **Plugin pin auto-sync** — `build-plugins` re-pins `PINNED_SHA256` to the
  hashes of each reproducible build on `main` automatically, and skips the sync
  when a build fails so a failed build never pins a bad hash.

### Fixed

- The shared-state lock is released across the two remaining file-I/O sites —
  `delete_run`'s history rescan and `capture_vehicle`'s `last_spawn.json` read —
  so telemetry keeps streaming during them instead of stalling.
- A/B sessions are cached on `App` (read once at startup, refreshed on create
  and delete) instead of re-reading every session's `ab.json` from disk on every
  snapshot, so the unbounded rescan no longer taxes most commands.
- The vehicle model key's `BigInt()` is guarded against malformed strings.
- A/B duplicate option ids are rejected client-side, mirroring the backend.
- Playback surfaces its unmappable-event skips instead of dropping them silently.
- The demo fake backend mirrors the five previously-unmirrored commands as inert
  passthroughs, and mirrors the settings pending seed and wholesale save.
- `ed25519-dalek` 2 → 3 clears RUSTSEC-2026-0620.

### Changed

- The companion-plugin SHA-256 pin is re-pinned to the latest reproducible build.
- The Sparkline 150k-sample render test gets a 20s timeout, and
  `clear_stale_file`'s removal-failure path is exercised on Windows too.

## [0.5.0] - 2026-12-18

A tooling-and-robustness release — no new headline features. Vendor registry
sync is automated end-to-end (drift check, sync tool, snapshot guard), CI is
hardened with a smoke-test gate on installer upload, production panic sites are
gone, the backend is split into domain modules with the riskiest external
contracts pinned as testable data, and the command surface is generated from
Rust with a CI drift gate.

### Added

- **Vendor sync tooling** — `tools/sync-vendor.mjs` pulls the upstream
  registries into the vendored copy, and a scheduled PR workflow opens the
  drift-check PRs so a layer's registry can be refreshed through review
  instead of a hand copy.
- **Weekly vendor registry drift check** — CI checks the vendored registries
  against upstream on a schedule, so drift is caught between releases.
- **Permanent registry snapshot** — a snapshot writer plus a guard test pins
  the vendored registry contents, so an unreviewed registry edit fails a test.
- **One-command version bump** — `tools/bump-version.mjs` bumps the version
  across every file that carries it, so a release can't ship with mismatched
  versions.
- **Dependency-free app smoke-test harness** — `tools/smoke-app.mjs` launches
  the built exe, confirms it stays alive and opens its window, then kills the
  tree. CI gates installer upload on this check, so a crashing startup fails
  the build instead of shipping a broken installer.
- **TypeScript command surface generated from Rust** — `tools/gen-api.mjs`
  generates `frontend/src/lib/api.generated.ts` (56 command wrappers + 44 wire
  types) from the Rust command surface, and CI checks for drift so the frontend
  API can't silently diverge from the backend.

### Fixed

- Production code has no panic sites left: the remaining ones are removed, and
  telemetry poison recovery is observable instead of silent.
- The registry snapshot guard normalizes CRLF, so it behaves the same on
  Windows checkouts.

### Changed

- The riskiest strings in the codebase — every process name, window caption
  marker, and file-path shape the layers are expected to expose — live in one
  `contracts` module and are pinned by tests: an accidental edit fails a test
  instead of shipping a silently broken detection.
- The vendor sync re-injects the clippy allow as a documented, known sync
  deviation, so the sync tool and the vendored copy stay in agreement.
- Frontend coverage is reported as an informational signal in CI.
- `.gitattributes` pins line endings repo-wide.
- CI cancels superseded runs and caches Cargo builds, so repeat pushes are
  faster and cheaper.
- CI runs the vendor sync on Windows alongside the frontend build.
- CI regenerates the registry snapshot during vendor sync, so the snapshot
  never goes stale after a sync.
- The vendored registries' provenance notes document the automated sync.
- The FFI code documents its unsafe invariants, and GPU-safe tests cover it.
- Docs cover the vendor sync and version bump tooling.
- `commands.rs` and `app.rs` are split into domain modules, so each Tauri
  command group and app concern lives in its own file.
- Frontend tests cover DonateLink, Dashboard, AppSettings, and App.
- The demo fake backend is split into domain modules, mirroring the real
  backend's layout.
- Multithreaded lifecycle tests cover the app state machine's race conditions
  (checkpoint gate under finish/confirm/cancel storms, double-start guards,
  suite progression, and concurrent mutations under the lock).
- `process_util` and `build_identity` logic are covered by tests (25 tests
  total).
- `input_macro.rs` is split into domain submodules (scene, codec, timeline,
  playback), with the Engine intact and all 18 tests preserved.
- The command surface is refactored so each Tauri command has an `_inner`
  function (taking `&SharedApp`) plus a thin wrapper, making the commands
  testable without the Tauri runtime; commands-layer tests cover the inner
  functions.
- The plugin IPC protocol round-trips are covered by tests, including the
  timeout and failure paths for both companion plugins.
- Telemetry wire payloads and poison recovery are covered by tests, pinning
  the field names the frontend reads.
- The crate is split into a library and a binary, so the unit tests run
  without building the Tauri host (`cargo test --lib`) and the command wiring
  stays in the binary where it belongs.

## [0.4.0] - 2026-12-18

The VIceBench rebrand, plus two headline features — **A/B testing** and
**HUD overlay customization** — alongside a security/robustness hardening
pass and a quality pass that grew the test harness and put CI gates behind it.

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
- **Buy Me a Coffee** — a "support the project" button in the Dashboard and
  App settings footers opens the donation page in the system browser (via
  `tauri-plugin-opener`, so the app's own webview is never navigated away).
- **Vendor registry sync-check** — `tools/check-vendor-sync.mjs` fetches an
  upstream settings registry at a repo/ref you supply and diffs it against the
  vendored copy, so you can tell whether a layer's registry has drifted without
  re-copying by hand (an on-demand check, not a CI gate).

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
- Game-setting edits are validated against the active runner's registry: a key
  or value the layer doesn't ship is refused at the boundary instead of being
  staged and written into `settings.ini`.
- A scene file with no name is rejected on import instead of saving as a
  nameless ghost; run ids are validated harder (no `:`, trailing `.`/space, or
  Windows reserved device names); and PresentMon's temp CSV path carries a
  nonce with a single-pass template fill, closing predictable-name and
  placeholder-cascade holes.
- Startup problems are reported, not swallowed: a bad hand-edited hotkey name
  or an unreadable `settings.ini` surfaces as a warning instead of silently
  resetting to defaults.
- Toggling the HUD twice in quick succession can't interleave into a
  duplicate-window error that leaves the overlay state wrong; switching the
  runner mid-run now returns an error so the picker knows the change didn't
  apply.
- Kerosene spawn round-trips are locked, so concurrent spawns can't interleave
  their command/result files.
- Each companion `.asi` is downloaded against a pinned SHA-256 and verified
  before it's written into the game.
- A scene-playback injection failure is surfaced instead of silently dropping
  every event.
- Settings checkboxes stay compact instead of stretching to the full value
  column.
- The scene-rename field gets an accessible label, and the onboarding banner
  can navigate to the A/B tab.
- `npm ci` works on CI again (the `@typescript/native` alias peer range).
- The dashboard's stat tiles hold still while a run is live and at every window
  size: each sparkline stacks below its value at a measured, stable width, so a
  value that changes width on every batch can't squeeze or slide the chart, and
  the tile grid's rows stretch to fill instead of leaving an orphaned tile with
  dead space beside it.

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
- A performance pass: the frame graph and sparklines are memoized so the
  dashboard doesn't redraw them on every live batch, playback uses absolute
  deadlines, the rolling median updates incrementally, and the detached-process
  poll backs off when idle.
- The newest sparkline bar pops into place on each live update, so the chart
  reads as live.
- The HUD recording blink honors `prefers-reduced-motion` (the dot and REC text
  still carry the recording state).
- Public scene copy no longer leaks game names — demo scenes and the vehicle
  placeholder use generic names.
- The frontend is lint-gated: ESLint runs in CI, with a TypeScript alias so
  `typescript-eslint` parses.
- Releases are version-synced: CI checks that Cargo.toml, package.json, and
  tauri.conf.json agree before building, and a published release attaches the
  installers automatically; the Kerosene commit is pinned for reproducible
  plugin builds.
- The vendored registries carry provenance headers, and LARPCity's registry is
  sourced via its Gitea mirror.
- The demo/backend contract is documented and the parity tests grew to cover
  the opener no-op, the HUD hotkey, and the telemetry stream; a shared AppState
  fixture replaces duplicated literals across the frontend tests.
- VRAM and RAM are separate stat tiles — each with its own value, sparkline,
  and tooltip — so system RAM gets its own card and telemetry instead of
  sharing a combined one.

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
