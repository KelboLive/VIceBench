# ViceBench Natives (ViceHook plugin)

A standalone [ViceHook](https://github.com/ACDevkit/Kerosene) plugin —
works with or without Kerosene installed alongside it. This is **not**
the memory-offset reverse-engineering path originally discussed: it
turns out ViceHook calls the game's own script natives by 64-bit hash id
(the same mechanism Script Hook V uses for GTA V), with a community
native database already bundled in `natives.h`. No memory scanner, no
offset hunting, nothing here reads or writes the game's memory
directly.

## What it does

Polls `vicebench-command.json` next to its own `.asi` file, runs the
command, writes `vicebench-result.json`, deletes the command file.
These are the actions today:

```json
{"action": "teleport", "x": 123.4, "y": -987.6, "z": 12.0, "heading": 1.5708}
{"action": "teleport", "x": 123.4, "y": -987.6, "ground": true}
{"action": "set_weather", "name": "am_clear", "frozen": true}
{"action": "clear_wanted_level"}
{"action": "set_wanted_level", "level": 3}
{"action": "get_wanted_level"}
{"action": "get_position"}
{"action": "get_weapon"}
{"action": "give_weapon", "weapon_hash": 1664383979}
{"action": "set_invincible", "on": true}
{"action": "freecam_start"}
{"action": "freecam_set", "x": 123.4, "y": -987.6, "z": 12.0, "pitch": 0.0, "yaw": 90.0, "ms": 3000}
{"action": "freecam_stop"}
{"action": "show_toast", "text": "Waypoint 3 added"}
{"action": "seat_in_vehicle", "model": "10880000000000000001", "x": 123.4, "y": -987.6, "z": 12.0, "heading": 1.57}
{"action": "drive_to_coord", "x": 123.4, "y": -987.6, "z": 12.0, "speed": 15.0}
{"action": "drive_stop"}
{"action": "drive_route", "path": "0,0,0 300,0,0 300,300,0", "speed": 15.0, "driving_style": 786603, "loop": false}
{"action": "get_drive"}
{"action": "walk_to_coord", "x": 123.4, "y": -987.6, "speed": 1.5}
{"action": "get_walk"}
{"action": "walk_stop"}
{"action": "survey_ground", "x": 123.4, "y": -987.6, "dx": 1, "dy": 0, "reach": 50}
```

`heading` is optional on teleport (radians). `"ground": true` means the
height isn't known: the plugin holds the player over the spot until the
ground there has loaded and lands them, and their vehicle, on top of it. If
no ground ever loads they go back where they were and the answer is
`ok: false`. Both kinds of teleport answer with the `x`, `y`, `z` and
`heading` the player ended up with, and can take several seconds. The landing
itself is in `landing.h`. Weather `name` is one of
the ids in Kerosene's `src/weather_types.inc` (e.g. `am_clear`,
`am_sunny`, `am_overcast`, `am_rain`) — real id strings from the game's
own `weather.xml`, not guesses. It's kept until another is asked for: with `frozen`
true it's also put back when something else changes it (`weather.h`). The answer's
`message` says when the game kept its own. `get_weapon` returns whichever single
weapon is currently equipped (not a full loadout or ammo count) as
`weapon_hash` in its result; `give_weapon` re-equips that same hash
later via ViceHook's own `giveWeapon` helper, not a raw native call.
`get_wanted_level` returns the player's current stars (0-5) as
`wanted_level` in its result — the read side of `set_wanted_level`,
letting vicebench capture a specific starting level instead of only an
on/off "clear wanted level" toggle.

`freecam_start` hands the picture to a scripted camera: from an explicit
`x`/`y`/`z`/`pitch`/`yaw`, or from where the player is when there's none. The
optional `ease` (0.02-0.6, default 0.18) is how closely the camera follows its
path, and so how much it rounds off the corners between stops.
`freecam_set` sends it on: `ms` is how long to take getting there, at an even
speed, and `"cut": true` puts it there at once. Angles are degrees, `roll` leans
to the right, and turning always goes the short way round. `"smooth": true` flies
there like a drone: given the pose after it (`next_x`, `next_y`, ... and `next_ms`)
it passes this one without a corner, and without one it comes to rest. `look_x`,
`look_y` and `look_z` are a spot to keep in the middle whatever the angles say. Movement goes by the clock,
so a flight is the same at 30 fps as at 144. The world loads around the camera
as it goes. Nothing is paused: every other ped, vehicle and driver carries on,
and only the player's own ped is frozen, hidden and non-collidable. There's no
native here to switch the player's input off, so a weapon or action key could
still reach the ped. `freecam_stop` puts everything back, god mode included.
The camera is in `freecam.h`; its type, units and world loading follow
Kerosene's Detached Freecam (MIT), which was checked in game.
Also recoverable in-game with **F10**, independent of vicebench's own
process — the one safety net that still works if vicebench hangs or
crashes mid-session, since everything else here depends on vicebench
sending `freecam_stop` itself.

`show_toast` draws `text` as a short-lived on-screen line (a few
seconds each, oldest drops off first past four queued at once). It's how vicebench confirms
things like a camera waypoint being added without the player needing to
alt-tab to the app window to check. `text` is plain, pre-formatted status
text from vicebench itself, never raw player input, and must not contain
a literal `"` (this plugin's command parser does no escaping).

`walk_to_coord` is the same on foot, by the game's own path-finding, on the pavement when
there's one beside the point. `survey_ground` takes the player to a spot and answers how high
the ground is (`z`) and the highest thing within `reach` metres along the line `dx`, `dy`
(`top`). `seat_in_vehicle` takes `"road": true` in place of `z` to start on the nearest road.

`drive_route` drives through every point of `path` without stopping at any but
the last, and goes round again when `loop` is true. Each point is taken on the
lane that goes the route's way. A car that's stuck is sent to the next point,
then put back on the road. `get_drive` counts the metres left on all of it.

`drive_to_coord` hands the player's *current* car to the game's own AI
driver, which follows the roads there and stops. It fails clearly
(`ok: false`) when the player isn't in the driver's seat of a road
vehicle. The answer means "on its way": `get_drive` reports
`active`, `remaining` (metres) and `status` (how it's going, or how the
last drive ended). It ends on arrival, on `drive_stop`, when the player
leaves the seat or dies, and as soon as the player touches a driving key,
the left stick or a trigger. `z` is optional: the destination is moved to
the nearest road node anyway. `speed` is metres a second (default 15),
`driving_style` the game's own bitmask (default 786603, which stops at
lights) and `stop_range` how close counts as there (default 15 m). The
driving itself is in `auto_drive.h`.

`seat_in_vehicle` puts the player at the wheel of a vehicle at an exact spot,
which is where a recorded drive has to start: its keys mean nothing on foot.
`model` is the vehicle's 64-bit key as a string, the one `get_position` answers
as `vehicle` while the player is driving. If they're already driving that
model it's used again, mended and stopped, so runs in a row start from the same
car. Otherwise one is made there, and the last scene's is cleared away.

Turning a vehicle's *name* into its key isn't here: the app's own catalog does
that, or the separate `kerosene-addon/` reads it from Kerosene's spawner.

## The in-game menu

`\` (changeable in App settings) opens VIceBench's own menu over the game:

- **Create**: a camera route is flown (`fly_camera.h`): WASD, the mouse, Q and E
  for down and up, Shift, and the wheel for speed. F10 gives the player back.
  `get_position` answers with the camera too meanwhile (`cam_x` to `cam_yaw`).
  Not run in game yet. Also walkthroughs, drives, camera routes and orbits, each with
  preview, save as a scene and discard. A camera route's timeline stays on
  screen while it's being built.
- **Travel**: go to any mapped place and land on the ground, be driven there,
  plan a route on the map, or mark where the next camera route starts.
- **Setup**: vehicle, weapon, weather, wanted level and god mode. What you
  pick changes the game at once and goes onto the scenes you save.

Arrows or WASD move and change, Enter chooses, Q and E change tab, Space opens a searchable list
of vehicles or weapons, and Esc goes back. A pad works with the d-pad, A, B
and the shoulder buttons once the menu is open. While a benchmark runs it
draws nothing and answers to nothing.

While the menu is open the mouse is the menu's (`hud_mouse.h`): it's taken before the game
sees it, so the camera keeps still, in every layer. This hasn't been run in game yet; the way
of doing it is ViceHook's, which was.
On the map: scroll to zoom, drag to move, click a place or any spot.

`hud_plan.h` is the route planner and `route.h` the roads and the way along them, the
same as the app's. `hud.h` is the menu, `hud_draw.h` the drawing and `hud_link.h` the link to
the app, which does the recording and saving
(`src-tauri/src/hud_bridge.rs`). The app puts the pictures, typeface and
lists in a `vicebench-hud` folder beside the plugin the first time it runs
with the plugin folder set. The typeface and the zoomable map need a ViceHook
with `createFont` and `drawImagePart`; older ones get Segoe UI and the whole
map. `tools/hud-assets/preview.py` makes pictures of it without the game.

The moment it consumes a command file it also stamps `vicebench-ack.json`
(a bare `{"consumed_at":<unix seconds>}` timestamp — no result is ever
expected back). That's purely diagnostic: when a command times out,
VIceBench can now tell the two cases apart. No ack means the plugin never
received the command (not built/loaded, or the game isn't running); an ack
means it was loaded and saw the command but never answered (the game is
paused, or its script fiber is stuck or crashed).

## Confidence — test before you trust it

The game's native database grades each native's confidence (see the
comment next to each call in `vice_bench_natives.cpp`):
`SET_WEATHER_TYPE` is **verified-high**; `PLAYER_PED_ID`,
`SET_ENTITY_COORDS`, `CLEAR_PLAYER_WANTED_LEVEL`, `GET_ENTITY_COORDS`,
`SET_ENTITY_INVINCIBLE`, `SET_CAM_ACTIVE`, `RENDER_SCRIPT_CAMS`,
`DESTROY_CAM`, `FREEZE_ENTITY_POSITION` are **verified-medium**;
`GET_HASH_KEY`, `VI_RAISE_PLAYER_WANTED_LEVEL`, `GET_PLAYER_WANTED_LEVEL`
are **inferred-medium**;
`GET_ENTITY_HEADING`, `SET_ENTITY_CAN_BE_DAMAGED`, `GET_CURRENT_PED_WEAPON`,
`SET_ENTITY_VISIBLE`, `SET_ENTITY_COLLISION`, `CREATE_CAMERA`,
`IS_PED_IN_ANY_VEHICLE`, `GET_VEHICLE_PED_IS_USING`,
`TASK_VEHICLE_DRIVE_TO_COORD`
are **corroborated**; `_SET_ENTITY_COORDS_AND_HEADING` and
`_SET_WEATHER_TYPE_FROZEN` are **guide** (an unchecked third-party name).
The extra bool/float parameters on `SET_ENTITY_COORDS`, the extra untyped
`int` param on `GET_CURRENT_PED_WEAPON`, `RENDER_SCRIPT_CAMS`'s trailing
int, `SET_CAM_COORD`'s trailing bool, `SET_CAM_ROT`'s trailing bool and
rotation-order int, and `SET_ENTITY_COLLISION`'s second and third bool,
aren't confirmed either — those are untested guesses, not verified
behavior, even where the native itself is.

`drive_to_coord` passes `TASK_VEHICLE_DRIVE_TO_COORD` and the natives
around it the same arguments as Kerosene's Auto Drive (MIT), whose car
driving its author checked in game. This plugin's copy has been run in game
too: it drives to the destination by itself. The driving styles added since,
the evasive one among them, haven't been checked there yet.

The landing after a teleport is adapted from Kerosene's (MIT) and has not
been run in game by this project yet either.

`test/run.sh` runs the plugin's own logic against a stand-in for the game:
a small world with hills, water and a clock. It catches mistakes in the
plugin, not differences in how the real game treats a native.

There is no `SET_PLAYER_CONTROL` (or equivalent) in this SDK — freecam
relies on freezing, hiding and decollision alone to keep the player ped
out of the way; see the comment at its call site in
`vice_bench_natives.cpp` for what that does and doesn't cover.

Every native signature above was last verified against the Kerosene SDK
pinned in `.github/workflows/build-plugins.yml` (`sdk/vicehook/inc/natives.h`
at that ref) — not against an earlier or newer SDK revision, and not by
running the plugin in-game. Freecam is the newest and least-tested path
here — try it somewhere empty and safe (and know where F10 is) before
trusting it in a recorded scene.

## Building

Don't want to build it yourself? Every [release](https://github.com/KelboLive/VIceBench/releases)
has a ready-built `ViceBenchNatives.asi` attached — download that and skip to
"copy it into `mods`" below.

To build it yourself: see `build.bat` — set `VICEHOOK_SDK` to a ViceHook SDK
checkout (the same one Kerosene's own `build.bat` needs) and run it. Copy the
resulting `ViceBenchNatives.asi` into the game's `mods` folder (for VODKA,
the `mods` folder beside `vodka.exe`).

## Why this and not raw memory offsets

The original plan for "Path A" (direct, Kerosene-independent control)
assumed finding memory offsets with a tool like Cheat Engine — the
usual way this kind of thing gets done when a game has no native-call
layer available. The game, via ViceHook, already has one, with hundreds
of natives pre-documented (by `ScriptHook VI`/modpapi, bundled right in
Kerosene's own SDK). That's strictly better: native hashes survive game
patches far better than raw struct offsets do, so there was no reason
to go hunting for the harder, more fragile thing when the easier,
sturdier one was already sitting in a header file anyone could just
read.
