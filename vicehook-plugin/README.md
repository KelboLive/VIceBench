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
Fifteen actions today:

```json
{"action": "teleport", "x": 123.4, "y": -987.6, "z": 12.0, "heading": 1.5708}
{"action": "set_weather", "name": "am_clear", "frozen": true}
{"action": "clear_wanted_level"}
{"action": "set_wanted_level", "level": 3}
{"action": "get_wanted_level"}
{"action": "get_position"}
{"action": "set_overlay", "on": true}
{"action": "get_weapon"}
{"action": "give_weapon", "weapon_hash": 1664383979}
{"action": "set_invincible", "on": true}
{"action": "freecam_start"}
{"action": "freecam_set", "x": 123.4, "y": -987.6, "z": 12.0, "pitch": 0.0, "yaw": 90.0}
{"action": "freecam_stop"}
{"action": "show_toast", "text": "Waypoint 3 added"}
{"action": "drive_to_coord", "x": 123.4, "y": -987.6, "z": 12.0, "speed": 15.0, "driving_style": 0, "stop_range": 5.0}
```

`heading` is optional on teleport (radians). Weather `name` is one of
the ids in Kerosene's `src/weather_types.inc` (e.g. `am_clear`,
`am_sunny`, `am_overcast`, `am_rain`) — real id strings from the game's
own `weather.xml`, not guesses. `get_weapon` returns whichever single
weapon is currently equipped (not a full loadout or ammo count) as
`weapon_hash` in its result; `give_weapon` re-equips that same hash
later via ViceHook's own `giveWeapon` helper, not a raw native call.
`get_wanted_level` returns the player's current stars (0-5) as
`wanted_level` in its result — the read side of `set_wanted_level`,
letting vicebench capture a specific starting level instead of only an
on/off "clear wanted level" toggle.

`freecam_start` detaches the rendered camera into a scripted one, with no
fields needed (it starts from wherever the player currently is) or an
explicit `x`/`y`/`z`/`pitch`/`yaw` start pose for an authored flythrough, plus
an optional `ease` (0.02-0.6, default 0.18 when omitted) setting how much of
the remaining distance the camera eases per frame for this one flythrough —
vicebench's own global or per-scene setting, not something to tune here.
`freecam_set` moves it — degrees for `pitch`/`yaw`, no roll (freecam never
tilts the horizon), heading always taking the short way around the 0/360
seam. Sent at any cadence; the plugin eases toward each new target every
rendered frame on its own, so sparse setpoints (vicebench's command polling
is ~4/second) still look smooth. None of this pauses the
world — every other ped, vehicle, and the AI driving them keeps simulating
exactly as in normal play; only the player's own ped is frozen, hidden, and
made non-collidable for the duration. There's no native in this SDK to
disable player input outright (confirmed against the pinned header), so
input itself isn't blocked — a weapon-fire or action key bound to the ped
could still fire while freecam is active, which is worth knowing before
recording a flythrough near anything that reacts to being shot at.
`freecam_stop` restores it and hands the camera back.
Also recoverable in-game with **F10**, independent of vicebench's own
process — the one safety net that still works if vicebench hangs or
crashes mid-session, since everything else here depends on vicebench
sending `freecam_stop` itself.

`show_toast` draws `text` as a short-lived on-screen line (top-left,
stacked below the position overlay, a few seconds each, oldest drops off
first past four queued at once) — not tied to `set_overlay`, so it shows
whether or not the position readout is on. It's how vicebench confirms
things like a camera waypoint being added without the player needing to
alt-tab to the app window to check. `text` is plain, pre-formatted status
text from vicebench itself, never raw player input, and must not contain
a literal `"` (this plugin's command parser does no escaping).

`drive_to_coord` hands the player's *current* vehicle off to
`TASK_VEHICLE_DRIVE_TO_COORD` -- the game's own AI driver takes over
road-following and obstacle avoidance entirely on its own, the same task
ambient traffic runs, no waypoint list or closed-loop steering on
vicebench's side at all. Fails clearly (`ok: false`) if the player isn't
in a vehicle, rather than silently doing nothing -- there's no vehicle to
spawn or place here (see "Vehicle spawning isn't here" below). `speed`
(default 15.0), `driving_style` (an int bitmask, default 0 -- GTA VI's
actual flag values aren't confirmed yet) and `stop_range` (default 5.0)
are real task parameters, not just a bare destination; see the native's
own confidence-table entry and the comment at its call site in
`vice_bench_natives.cpp` for exactly which of the native's 9 unlabeled
parameters these map to and which are left at an unexposed default.
`TASK_VEHICLE_DRIVE_TO_DESTINATION` is a documented fallback to try if
this doesn't behave as expected in-game -- not built here, since nothing
in this sandbox can tell which one actually needs it.

Vehicle spawning isn't here — a bare ViceHook plugin has no way to turn
a vehicle name (or an already-spawned vehicle's model) into a model key
spawning needs. That lives in the separate `kerosene-addon/`, which can
do it because it's built against Kerosene's own addon API instead.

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
`SET_ENTITY_VISIBLE`, `SET_ENTITY_COLLISION`, `CREATE_CAMERA_WITH_PARAMS`,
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

`TASK_VEHICLE_DRIVE_TO_COORD` inherits **corroborated** from the native
database itself (same tier, same pinned header, as every other native in
this section tagged that way) — but that tag is about the native's
*name and signature* being corroborated by more than one source, not
about this plugin's *use* of it. This specific action (`drive_to_coord`)
has not been tested in-game at all: untested here, distinct from the
header-level confidence above. Everything past the native's first three
parameters (driver ped, vehicle, destination coord) — which parameter is
speed, which is the driving-style bitmask, which is stop range, and what
the three parameters this plugin doesn't expose actually do — is this
plugin's own best-guess inference, not verified behavior; see the
comment at its call site in `vice_bench_natives.cpp` for the full
reasoning. `IS_PED_IN_ANY_VEHICLE` and `GET_VEHICLE_PED_IS_USING` are
corroborated by the same header-level tier and likewise untested by this
plugin specifically; the trailing `BOOL` params on both (left `FALSE`)
aren't confirmed either. `TASK_VEHICLE_DRIVE_TO_DESTINATION` is noted as
the fallback to try if `TASK_VEHICLE_DRIVE_TO_COORD` doesn't behave as
expected once tested — not built or called anywhere in this plugin yet.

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
