# Proposal: deterministic Kerosene control for VIceBench

**Status:** design/RFC, not implemented. Written after reading Kerosene's actual source
(`ACDevkit/Kerosene`, commit `04aca3f`), not just its README, to replace an earlier,
too-pessimistic conclusion ("Kerosene has no scripting API of any kind") with what's
actually there.

**Update:** a second, independent path has since turned out better for most of what this
document is about. The game, through ViceHook (the SDK underneath Kerosene itself), calls
its own script natives directly by hash id — teleport, weather, wanted-level,
god mode and weapon-giving natives all exist and are already documented, with no memory
offsets involved at all. See `../vicehook-plugin/`: a small, working, standalone plugin
built on that, independent of whether Kerosene is even installed.

It still doesn't replace everything below. Vehicle spawning is the one piece that
genuinely needs Kerosene's own addon API rather than a bare native call: there's no native
that turns a vehicle name, or an already-spawned vehicle, into the 64-bit model key
`spawn_vehicle` needs, but Kerosene's addon API already has exactly that (`model_key`,
`spawn_vehicle`, and the `KEROSENE_EVENT_ENTITY_SPAWNED` event, which lets an addon learn
the model key of whatever the player just spawned with Kerosene's own Vehicle Spawner,
with no reverse-lookup table of our own needed). `../kerosene-addon/` is a small, working
addon built on exactly that, so the "spawning through its own spawner/limits system" case
below is also done now, narrowly, for vehicles — not because this proposal's ABI 1.3 was
built, but because the existing, documented ABI 1.2 already had what it took.

## What this replaces

Today, VIceBench "drives" Kerosene by recording whatever keyboard/mouse input a person
uses to open Kerosene's menu and click teleport/riot-mode/etc., then blindly replaying
those same clicks later. That only works if the replaying person's Kerosene menu happens
to be in the same state the clicks were recorded against — fragile by construction.

## What Kerosene already has

Kerosene ships a real, documented, versioned addon ABI (`include/kerosene_addon.h`,
currently 1.2, introduced in pull request #30, "spawning" added in #102). An addon is a
separate `.asi` next to `Kerosene.asi`, loaded the same way, with its own menu page under
**Addons**. Relevant to us, the API already exposes:

- `register_tick` — a callback that runs every frame, independent of whether the menu is open.
- `get_player_position` — reads the controlled ped's x/y/z/heading, right now.
- `add_location` — registers a named spot in Kerosene's **own** Teleport menu (same format
  as a user's `locations.txt`), but doesn't trigger a teleport by itself.
- `subscribe` to events, including `KEROSENE_EVENT_TELEPORTED` (fired after Kerosene's own
  teleport lands) and `KEROSENE_EVENT_EFFECTS_OFF`.
- `spawn_vehicle` / `spawn_ped` / `spawn_object` / `delete_spawned` — already a precedent
  for an addon asking Kerosene to *do* something to the game, not just read state, via a
  `post_job`-posted job on the worker fiber (teleporting, like spawning, can't resolve in
  one frame — see below).

What it **doesn't** expose today: a way to actually command a teleport, set weather, or
set wanted level. Those stay internal to Kerosene's own menu-click handlers.

I also confirmed, at the source level this time (not just the README): Kerosene's own
`heat.cpp` only has `clearHeat()` / `clearNow()` — **there is still no "set wanted level to
N" anywhere in Kerosene itself**, so the Mayhem scene's existing "riot mode + explosive
rounds instead of real wanted-level escalation" decision stays correct regardless of
anything below.

## Why not just turn on Kerosene's existing `lab.run`?

Kerosene already has a file-watched command system — `src/lab.cpp` — including a `tpg X Y
Z` teleport command and a `state` dump of player position. It would seem like the obvious
hook. It is deliberately **compiled out of every release build** (`KEROSENE_LAB`, built
only by `build_lab.cmd`), and the source comment is explicit about why:

> A plugin that takes commands from a file, captures the screen (`GetDC`, `StretchBlt`,
> `PrintWindow`) and presses keys (`SendInput`) is what antivirus engines flag as
> remote-control malware, and every player's game checked for `lab.run` every 3 s.
> `release.bat` refuses a `Kerosene.asi` that still imports `SendInput`, `PrintWindow` or
> `StretchBlt`.

That's a considered, correct call by Kerosene's maintainers for their own widely
distributed core binary, and proposing to just flip that flag on would be asking them to
reverse a security decision they've already made and documented. **This proposal doesn't
touch `lab.run` or ask Kerosene to ship it.**

A small, separate, opt-in addon is a different shape of risk: it's not bundled into the
one binary millions of players download, it's something a benchmarker explicitly adds to
their own `mods` folder, and — unlike `lab.run` — it needs neither screen capture nor
`SendInput` (an addon calls game functions directly; it doesn't need to simulate input
into its own host process). It doesn't trip the same heuristic pattern because it doesn't
have the same shape.

## Proposed addition: four small, additive addon-API functions (ABI 1.3)

Modeled directly on the existing `spawn_vehicle` precedent — same job/worker-fiber
pattern, same style, same place in the header — because the underlying Kerosene features
these would forward to already exist and are already debugged:

```c
/* ABI 1.3. Forwards to teleport::go() — the same landing logic Locations, Teleport to
 * Waypoint and bookmarks already use (ground-seeking with a watched landing), so a
 * scripted teleport lands exactly like a manual one, never underground or mid-air.
 * Only from inside a job (post_job): teleport.cpp's own landing logic takes multiple
 * frames (ground streaming), the same reason spawn_vehicle requires a job today. */
int32_t (KEROSENE_CALL* teleport_to)(void* ctx, float x, float y, float z, int32_t has_heading,
                                     float heading_rad, const char* label);

/* Forwards to weather::applyName(name) — the same names already in the Weather list. */
int32_t (KEROSENE_CALL* set_weather)(void* ctx, const char* name);

/* Forwards to weather::setFrozen(on) — stops weather/time transitions from drifting
 * mid-recording and mid-replay. */
int32_t (KEROSENE_CALL* set_weather_frozen)(void* ctx, int32_t on);

/* No set_wanted_level: Kerosene has no setter to forward to (see above) — intentionally
 * left out rather than reimplemented from scratch outside Kerosene's own, presumably
 * harder, reverse-engineered heat-record logic. */
```

Each would need `KEROSENE_API_HAS(api, teleport_to)`-style guards so older addons and
older Kerosenes keep working, exactly like every other 1.1/1.2 addition already does.

**This part is only a proposal** — it changes Kerosene's own source and ABI, which
VIceBench only reads. It would need to go to ACDevkit as an actual pull request (the
project clearly already takes outside PRs — #30, #102, #15, #106 are all credited to
other contributors), or you'd need to fork and maintain it yourselves.

## The VIceBench side: a small companion addon

**Slice 1 of this now actually exists**, built against today's API — no ABI 1.3 needed:
`../kerosene-addon/vice_bench_control.cpp` (plus its `build.bat` and `README.md`). It
writes the player's live position/heading to `position.json` in its own Kerosene data
folder a few times a second, read-only, no `SendInput`/`GetDC`/`StretchBlt`/`PrintWindow`
anywhere in it — just the same addon API calls the example and chaos addons already use.
VIceBench doesn't read that file — landing verification ships through the bare
ViceBenchNatives plugin instead: after the teleport, `get_position` reads the player
back and compares against the scene's captured x/y/z/heading within tolerance
(`verify_scene_landed` in `../src-tauri/src/checkpoint.rs`). So both halves are done —
"can VIceBench see where the player actually is" and "did the scene actually land"
— just via the plugin, not via `position.json`.

Once (if) the ABI 1.3 teleport/weather proposal above lands, that same addon would grow
the other half:

1. Each tick, also check for a `command.json` file VIceBench writes to that same data
   folder (the scenes folder is already where `.vmacro.json` and `bookmarks.txt` live, so
   this fits the existing "plain files, no server" design). If one exists: read it,
   `post_job` the matching `teleport_to` / `set_weather` / `set_weather_frozen` call,
   write a `result.json` (`{"ok": true}` or an error string) when the job completes,
   delete `command.json`.
2. Nothing this adds needs `SendInput`, `GetDC`, `StretchBlt` or `PrintWindow` either — it
   only calls the addon API, same as the example and chaos addons already do.

VIceBench's side of that half would be a new, small `kerosene_ipc.rs` module: write
`command.json`, poll for `result.json` with a timeout, surface a clear error if Kerosene/
the addon isn't running rather than hanging. This slots into the existing
checkpoint-confirm flow: instead of (or in addition to) the "in position?" manual gate, a
scene whose `starting_checkpoint` names a bookmark could trigger the actual teleport
automatically, then still show the confirmation so the person can visually double check
before Start.

## What this would and wouldn't give you

**Would:** scripted, verified teleport to a named spot and frozen/forced weather — the two
most common manual steps in setting up a scene today — done the same way a human
teleport already lands (no re-implemented, possibly-buggier landing logic), with a
result you can check instead of hoping a blind click landed.

**Still wouldn't:** true save-state reproducibility. Entity positions, traffic/pedestrian
state, mission/story flags, RNG state — none of that is touched by any of the above. Two
runs set up this way start from the same place, same weather, same time, with everything
else still naturally varying run to run, same as it does for a human doing manual setup.
That's a real, permanent gap between this and an emulator-style save state, not something
either this proposal or a "yes, read/write memory" decision closes outright — closing it
fully would mean VIceBench or its companion addon reimplementing a meaningful slice of
what a emulator savestate does (full guest-memory snapshot/restore), which is an order of
magnitude bigger than scripting a few of Kerosene's own already-built features.

## Suggested next step

Pick one, independently of the others:

1. **Open the ABI 1.3 proposal as a PR/discussion against `ACDevkit/Kerosene`.** The repo
   is read-only from VIceBench's side, so opening a PR needs someone with push access to
   a fork.
2. **Build the companion addon against today's API only**, deferring teleport/weather
   automation — done: see `../kerosene-addon/`. The scene-format half has since been
   resolved: scenes now record actual x/y/z/heading (the `SceneState` struct in
   `../src-tauri/src/input_macro.rs`, captured via the Scenes tab's **Capture
   Position** and auto-reapplied via teleport through the bare ViceBenchNatives
   plugin). Verification has since shipped too: `verify_scene_landed` reads the
   player's position back through the same plugin and fails the apply if the scene
   didn't land within tolerance. Still open: using `add_location` to register
   bookmarks into Kerosene's own Teleport menu.
3. **Do nothing yet** and keep the current manual-checkpoint-confirmation design — it's
   weaker automation but zero new moving parts, and already ships.
