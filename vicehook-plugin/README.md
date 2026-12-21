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
Nine actions today:

```json
{"action": "teleport", "x": 123.4, "y": -987.6, "z": 12.0, "heading": 1.5708}
{"action": "set_weather", "name": "am_clear", "frozen": true}
{"action": "clear_wanted_level"}
{"action": "set_wanted_level", "level": 3}
{"action": "get_position"}
{"action": "set_overlay", "on": true}
{"action": "get_weapon"}
{"action": "give_weapon", "weapon_hash": 1664383979}
{"action": "set_invincible", "on": true}
```

`heading` is optional on teleport (radians). Weather `name` is one of
the ids in Kerosene's `src/weather_types.inc` (e.g. `am_clear`,
`am_sunny`, `am_overcast`, `am_rain`) — real id strings from the game's
own `weather.xml`, not guesses. `get_weapon` returns whichever single
weapon is currently equipped (not a full loadout or ammo count) as
`weapon_hash` in its result; `give_weapon` re-equips that same hash
later via ViceHook's own `giveWeapon` helper, not a raw native call.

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
`SET_ENTITY_INVINCIBLE` are **verified-medium**; `GET_HASH_KEY` and
`VI_RAISE_PLAYER_WANTED_LEVEL` are **inferred-medium**;
`GET_ENTITY_HEADING`, `SET_ENTITY_CAN_BE_DAMAGED`,
`GET_CURRENT_PED_WEAPON` are **corroborated**;
`_SET_ENTITY_COORDS_AND_HEADING` and `_SET_WEATHER_TYPE_FROZEN` are
**guide** (an unchecked third-party name). The extra bool/float
parameters on `SET_ENTITY_COORDS`, and the extra untyped `int` param on
`GET_CURRENT_PED_WEAPON`, aren't confirmed either — GTA V's equivalent
natives take fewer arguments, so the game's versions have at least one
new, unexplained parameter each. Try each action once somewhere safe
before putting it in a recorded scene.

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
