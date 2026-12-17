# ViceBench Control (Kerosene addon)

A small, standalone [Kerosene](https://github.com/ACDevkit/Kerosene) addon.
It is **not** part of the VIceBench Rust build — it's a separate C++
`.asi` that loads into Kerosene itself, built against Kerosene's own
public, documented addon API (`include/kerosene_addon.h`, ABI 1.2) and
nothing else. It reads no game memory directly, and writes to no game
memory directly either — spawning a vehicle goes through the addon
API's own `spawn_vehicle`, the same call Kerosene's own Vehicle and Ped
Spawners use.

## What it does

Two things, both things only Kerosene's own addon API can do (the
separate, standalone `vicehook-plugin` can't do either — see its own
README):

**1. Reports live position.** Writes the player's position and heading
to `position.json` in its own Kerosene data folder
(`mods\Kerosene\addons\io.github.vicebench.control\`), about 4 times
a second, while its "Write position file" toggle (Kerosene's Addons
page) is on:

```json
{"valid":true,"x":123.456,"y":-987.654,"z":12.000,"heading":1.57080,"write_count":42}
```

`valid:false` means there's no player ped right now (a loading screen,
or between sessions) — `x`/`y`/`z`/`heading` are omitted rather than
left stale in that case. VIceBench doesn't read this file yet — see
`../docs/kerosene-integration-proposal.md` for the open proposal to
use it to verify a scene is actually in position before a run starts.

**2. Captures and respawns a chosen vehicle.** Subscribes to Kerosene's
own `KEROSENE_EVENT_ENTITY_SPAWNED` and remembers the 64-bit model key
of the last vehicle spawned through Kerosene's Vehicle Spawner, writing
it to `last_spawn.json`:

```json
{"vehicle_model_key":1234567890123456789}
```

VIceBench's "Capture vehicle" button just reads this file — no
round trip needed. Respawning the same vehicle later is a command,
same file protocol the bare `vicehook-plugin` uses for its own
actions, but rooted in this addon's own data folder:

```json
{"model_key": 1234567890123456789, "x": 123.4, "y": -987.6, "z": 12.0, "heading": 1.5708}
```

answered with `vicebench-result.json`
(`{"ok":true}` or `{"ok":false,"message":"..."}`). This runs the
addon API's `spawn_vehicle` inside a `post_job`, per its own
documented requirement (`KEROSENE_NOT_IN_JOB` otherwise, since
creating an entity waits frames on Kerosene's worker fiber).

The moment the addon consumes a command it also stamps
`vicebench-ack.json` (a bare `{"consumed_at":<unix seconds>}` timestamp,
no result ever expected back) — purely diagnostic. When a spawn command
times out, VIceBench can tell the two cases apart: no ack means the addon
never received the command (not built/loaded next to `Kerosene.asi`, or
the game isn't running); an ack means it was loaded and saw the command
but never answered (the game is paused, or Kerosene's worker fiber is
stuck).

There's deliberately no way to capture or set god mode or a weapon
loadout here: Kerosene's addon API has no invincibility or weapon
calls at all (nothing in `KeroseneApiV1`, no relevant event either), so
those live in the bare `vicehook-plugin` instead, which calls the
game's natives directly.

## What it still doesn't do

No teleport, no weather — those also live in the bare
`vicehook-plugin`, which can do them with no Kerosene dependency at
all. The bigger ask of extending Kerosene's own addon API itself (so
an addon could do these natively, without a second plugin) is the
separate proposal in `../docs/kerosene-integration-proposal.md` (an
additive ABI 1.3), which this addon doesn't need and isn't blocked
on.

## Building

Don't want to build it yourself? Every [release](https://github.com/KelboLive/VIceBench/releases)
has a ready-built `ViceBenchControl.asi` attached — download that and skip to
"copy it next to `Kerosene.asi`" below.

To build it yourself: open `build.bat`. It needs `kerosene_addon.h` from a Kerosene checkout;
either run it from next to one at the default relative guess the script
makes, or point it at yours:

```
set KEROSENE_INCLUDE=C:\path\to\Kerosene\include
build.bat
```

Then copy the resulting `ViceBenchControl.asi` next to `Kerosene.asi`
in the game's `mods` folder, same as any other Kerosene addon.
